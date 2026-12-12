use anyhow::{ensure, Context, Result};
use futures_util::{SinkExt, StreamExt};
use hvd_device::{
    audio::{tone, FRAME},
    lab, ListenMode, Profile, Session, Signal, Trace,
};
use serde_json::{json, Value};
use tokio::time::{timeout, Duration};
use tokio_tungstenite::tungstenite::Message;

#[tokio::test]
async fn two_rounds_without_listen_stop_in_both_transports() -> Result<()> {
    let p = Profile::new(&lab::start(0, false).await?, false)?;
    let log = Trace::new(|_| {});
    let cfg = p.query(false, &log).await?;
    assert_eq!(ListenMode::advertised(&cfg), Some(ListenMode::Auto));
    for transport in ["ws", "mqtt"] {
        let mut s = Session::open(&p, &cfg, transport, log.clone()).await?;
        s.wake(Some("你好回聆"), ListenMode::Auto).await?;
        for turn in 0..2 {
            if turn > 0 {
                s.listen(ListenMode::Auto).await?;
            }
            let start = s.stats.rx_frames;
            let mut pcm = tone()[FRAME..FRAME * 6].to_vec();
            pcm.resize(FRAME * 16, 0);
            timeout(Duration::from_secs(5),async{
                let mut frames=pcm.as_chunks::<FRAME>().0.iter();
                let mut tick=tokio::time::interval(Duration::from_millis(60));
                tick.tick().await;
                let mut playing=false;
                loop{
                    tokio::select!{
                        _=tick.tick(),if !playing=>if let Some(frame)=frames.next(){s.transmit(frame).await?;},
                        v=s.next()=>match v?{
                            Signal::Playing=>playing=true,
                            Signal::End=>break,
                            _=>{}
                        }
                    }
                }
                ensure!(playing && s.stats.rx_frames-start>=5,"{transport} round {turn}");
                Ok::<_,anyhow::Error>(())
            }).await??;
        }
        s.abort().await?;
        s.close().await;
    }
    Ok(())
}

#[tokio::test]
async fn button_and_voice_wake_report_distinct_events() -> Result<()> {
    for word in [None, Some("你好回聆")] {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let cfg = json!({"websocket":{"url":format!("ws://{}/",listener.local_addr()?)}});
        let peer = tokio::spawn(async move {
            let (stream, _) = listener.accept().await?;
            let mut ws = tokio_tungstenite::accept_async(stream).await?;
            ws.next().await.context("hello")??;
            ws.send(Message::text(json!({"type":"hello","transport":"websocket","session_id":"voice","dialogue":{"listen_mode":"realtime"}}).to_string())).await?;
            if let Some(w) = word {
                let v: Value = serde_json::from_str(ws.next().await.context("wake")??.to_text()?)?;
                assert_eq!(
                    v,
                    json!({"type":"listen","state":"detect","session_id":"voice","text":w})
                );
            }
            let v: Value = serde_json::from_str(ws.next().await.context("start")??.to_text()?)?;
            assert_eq!(
                v,
                json!({"type":"listen","state":"start","session_id":"voice","mode":"realtime"})
            );
            ws.send(Message::text(r#"{"type":"tts","state":"start"}"#))
                .await?;
            ensure!(ws.next().await.context("duplex capture")??.is_binary());
            let abort: Value = serde_json::from_str(ws.next().await.context("abort")??.to_text()?)?;
            assert_eq!(abort["type"], "abort");
            Ok::<_, anyhow::Error>(())
        });
        let p = Profile::new("http://127.0.0.1/", false)?;
        let mut s = Session::open(&p, &cfg, "ws", Trace::new(|_| {})).await?;
        assert_eq!(s.dialogue, Some(ListenMode::Realtime));
        s.wake(word, s.dialogue.unwrap()).await?;
        ensure!(matches!(s.next().await?, Signal::Playing));
        s.transmit(&tone()[..FRAME]).await?;
        s.abort().await?;
        timeout(Duration::from_secs(3), peer).await???;
    }
    Ok(())
}
