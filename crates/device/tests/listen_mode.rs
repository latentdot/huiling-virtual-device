//! Reproduce a realtime-only service using a local WS v1 peer, no OTA or microphone.
use anyhow::{ensure, Context, Result};
use futures_util::{SinkExt, StreamExt};
use hvd_device::{audio, ListenMode, Profile, Session, Signal, Trace, HUILING};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::time::{timeout, Duration};
use tokio_tungstenite::tungstenite::{
    protocol::{frame::coding::CloseCode, CloseFrame},
    Message,
};

async fn exchange(legacy: bool, requested: Option<ListenMode>) -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let cfg = json!({"websocket":{"url":format!("ws://{}/",listener.local_addr()?), "version":1}});
    let peer = tokio::spawn(async move {
        let (stream, _) = listener.accept().await?;
        let mut ws = tokio_tungstenite::accept_async(stream).await?;
        let hello: Value = serde_json::from_str(ws.next().await.context("hello")??.to_text()?)?;
        ensure!(hello["type"] == "hello");
        ws.send(Message::text(json!({
            "type":"hello","session_id":"local","transport":"websocket",
            "audio_params":{"sample_rate":24000,"channels":1,"format":"opus","frame_duration":60}
        }).to_string())).await?;
        let start: Value = serde_json::from_str(ws.next().await.context("listen")??.to_text()?)?;
        ensure!(
            start["type"] == "listen"
                && start["state"] == "start"
                && start["session_id"] == "local"
        );
        if start["mode"] == "manual" {
            ws.send(Message::text(r#"{"type":"tts","state":"stop"}"#))
                .await?;
            ws.close(Some(CloseFrame {
                code: CloseCode::Normal,
                reason: "private session details".into(),
            }))
            .await?;
        } else {
            ensure!(start["mode"] == "realtime");
            let packet = ws.next().await.context("audio")??;
            ensure!(packet.is_binary());
            let end: Value = serde_json::from_str(ws.next().await.context("stop")??.to_text()?)?;
            ensure!(end["state"] == "stop" && end["type"] == "listen");
            ws.send(Message::text(r#"{"type":"tts","state":"start"}"#))
                .await?;
            ws.send(packet).await?;
            ws.send(Message::text(r#"{"type":"tts","state":"stop"}"#))
                .await?;
        }
        Ok::<_, anyhow::Error>(())
    });

    let p = Profile::new(HUILING, legacy)?;
    let mut client = Session::open(&p, &cfg, "ws", Trace::new(|_| {})).await?;
    client
        .listen(ListenMode::resolve(&p.endpoint, requested))
        .await?;
    if requested == Some(ListenMode::Manual) {
        assert!(matches!(client.next().await?, Signal::End));
        let err = client
            .next()
            .await
            .err()
            .context("expected peer close")?
            .to_string();
        assert!(err.contains("1000") && !err.contains("private"));
        assert_eq!(client.stats.tx_frames, 0);
    } else {
        client.transmit(&audio::tone()[..audio::FRAME]).await?;
        client.stop().await?;
        assert!(matches!(client.next().await?, Signal::Playing));
        assert!(matches!(client.next().await?, Signal::Audio(data) if data.len()==1440));
        assert!(matches!(client.next().await?, Signal::End));
    }
    peer.await??;
    Ok(())
}

#[tokio::test]
async fn realtime_only_ws_v1() -> Result<()> {
    timeout(Duration::from_secs(5), async {
        exchange(true, Some(ListenMode::Manual)).await?;
        exchange(true, None).await?;
        exchange(false, None).await
    })
    .await?
}

/// The realtime server waits for a pause, and an early listen.stop would
/// cancel the request. The sender must still notice playback during padding.
#[tokio::test]
async fn vad_tail_is_bounded_and_cancelled_on_reply() -> Result<()> {
    for interrupt in [true, false] {
        timeout(Duration::from_secs(6), async {
            let listener = TcpListener::bind("127.0.0.1:0").await?;
            let cfg = json!({"websocket":{"url":format!("ws://{}/",listener.local_addr()?)}});
            let peer = tokio::spawn(async move {
                let (stream, _) = listener.accept().await?;
                let mut ws = tokio_tungstenite::accept_async(stream).await?;
                ws.next().await.context("hello")??;
                ws.send(Message::text(r#"{"type":"hello","transport":"websocket"}"#))
                    .await?;
                ws.next().await.context("listen")??;
                let mut dec = opus::Decoder::new(16000, opus::Channels::Mono)?;
                let mut pcm = [0; audio::FRAME];
                let tail_frames = if interrupt { 8 } else { 34 };
                for n in 0..=tail_frames {
                    let frame = ws.next().await.context("expected Opus")??;
                    ensure!(frame.is_binary(), "premature stop");
                    dec.decode(&frame.into_data(), &mut pcm, false)?;
                    if n == tail_frames {
                        ensure!(pcm.iter().all(|v| v.unsigned_abs() < 100));
                    }
                }
                if !interrupt {
                    let stop = ws.next().await.context("stop")??;
                    ensure!(serde_json::from_str::<Value>(stop.to_text()?)?["state"] == "stop");
                }
                ws.send(Message::text(r#"{"type":"tts","state":"start"}"#))
                    .await?;
                tokio::time::sleep(Duration::from_millis(150)).await;
                ws.send(Message::text(r#"{"type":"tts","state":"stop"}"#))
                    .await?;
                Ok::<_, anyhow::Error>(())
            });
            let p = Profile::new(HUILING, true)?;
            let mut s = Session::open(&p, &cfg, "ws", Trace::new(|_| {})).await?;
            s.listen(ListenMode::Realtime).await?;
            s.transmit(&audio::tone()[..audio::FRAME]).await?;
            s.release(ListenMode::Realtime).await?;
            while !matches!(s.next().await?, Signal::Playing) {}
            let count = s.stats.tx_frames;
            assert!(matches!(s.next().await?, Signal::End));
            assert_eq!(s.stats.tx_frames, count);
            if interrupt {
                assert!((9..=11).contains(&count));
            } else {
                assert_eq!(count, 35);
            }
            peer.await??;
            Ok::<_, anyhow::Error>(())
        })
        .await??;
    }
    Ok(())
}
