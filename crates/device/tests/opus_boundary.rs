//! A new server-side Opus encoder starts a reply with no prediction history.
//! Test a deliberately audible previous tail and an independently encoded
//! quiet first packet. No microphone or remote service involved.
use anyhow::{ensure, Context, Result};
use futures_util::{SinkExt, StreamExt};
use hvd_device::{Profile, Session, Signal, Trace};
use opus::{Application, Channels, Decoder, Encoder};
use serde_json::json;
use tokio_tungstenite::tungstenite::Message;

#[tokio::test]
async fn fresh_reply_preserves_the_same_onset_as_a_fresh_decoder() -> Result<()> {
    let mut enc = Encoder::new(24000, Channels::Mono, Application::Voip)?;
    let mut previous = vec![];
    for block in 0..12 {
        let pcm: Vec<i16> = (0..1440)
            .map(|i| {
                let t = (i + block * 1440) as f32 / 24000.;
                (12000. * (std::f32::consts::TAU * (370. + 50. * t) * t).sin()) as i16
            })
            .collect();
        previous.push(enc.encode_vec(&pcm, 1500)?);
    }
    let first =
        Encoder::new(24000, Channels::Mono, Application::Voip)?.encode_vec(&[0; 1440], 1500)?;
    let mut old = Decoder::new(24000, Channels::Mono)?;
    let mut leaked = [0; 1440];
    for pkt in &previous {
        old.decode(pkt, &mut leaked, false)?;
    }
    old.decode(&first, &mut leaked, false)?;
    let mut expected = [0; 1440];
    Decoder::new(24000, Channels::Mono)?.decode(&first, &mut expected, false)?;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
    let cfg = json!({"websocket":{"url":format!("ws://{}/",listener.local_addr()?)}});
    let peer = tokio::spawn(async move {
        let (stream, _) = listener.accept().await?;
        let mut ws = tokio_tungstenite::accept_async(stream).await?;
        ws.next().await.context("hello")??;
        ws.send(Message::text(
            r#"{"type":"hello","transport":"websocket","audio_params":{"sample_rate":24000}}"#,
        ))
        .await?;
        for reply in [previous, vec![first]] {
            ws.send(Message::text(r#"{"type":"tts","state":"start"}"#))
                .await?;
            for packet in reply {
                ws.send(Message::binary(packet)).await?;
            }
            ws.send(Message::text(r#"{"type":"tts","state":"stop"}"#))
                .await?;
        }
        Ok::<_, anyhow::Error>(())
    });
    let p = Profile::new("http://127.0.0.1/", false)?;
    let mut s = Session::open(&p, &cfg, "ws", Trace::new(|_| {})).await?;
    let mut last = vec![];
    for _ in 0..2 {
        ensure!(matches!(s.next().await?, Signal::Playing));
        while let Signal::Audio(pcm) = s.next().await? {
            last = pcm;
        }
    }
    peer.await??;
    let peak = |x: &[i16]| x.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0);
    eprintln!(
        "first-packet peak | reused {} | fresh {} | session {}",
        peak(&leaked),
        peak(&expected),
        peak(&last)
    );
    assert!(
        last == expected,
        "previous response leaked into the new reply"
    );
    Ok(())
}
