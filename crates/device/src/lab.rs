//! Loopback-only protocol fixture. No account, ASR, LLM or third-party traffic.
use super::frame::*;
use anyhow::{ensure, Context, Result};
use bytes::BytesMut;
use futures_util::{SinkExt, StreamExt};
use rumqttc::{Packet, Publish, QoS};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream, UdpSocket},
};
use tokio_tungstenite::tungstenite::Message;

pub async fn start(port: u16, activation: bool) -> Result<String> {
    let http = TcpListener::bind(("127.0.0.1", port)).await?;
    let ws = TcpListener::bind("127.0.0.1:0").await?;
    let mq = TcpListener::bind("127.0.0.1:0").await?;
    let base = format!("http://{}/", http.local_addr()?);
    let cfg = json!({"wake":{"name":"你好回聆","name_py":"ni hao hui ling","sensitivity":50},"dialogue":{"listen_mode":"auto"},"websocket":{"url":format!("ws://{}/",ws.local_addr()?),"version":2,"token":"test-credential"},
 "mqtt":{"endpoint":format!("mqtt://{}",mq.local_addr()?),"client_id":"fixture","publish_topic":"up","subscribe_topic":"down"}});
    tokio::spawn(async move {
        let count = Arc::new(AtomicUsize::new(if activation { 0 } else { 2 }));
        while let Ok((mut s, _)) = http.accept().await {
            let mut data = cfg.clone();
            let state = count.clone();
            tokio::spawn(async move {
                let mut buf = [0; 8192];
                let mut len = 0;
                loop {
                    let n = s.read(&mut buf[len..]).await?;
                    if n == 0 {
                        return Ok::<_, anyhow::Error>(());
                    }
                    len += n;
                    let req = String::from_utf8_lossy(&buf[..len]).to_lowercase();
                    if let Some((head, body)) = req.split_once("\r\n\r\n") {
                        let size: usize = head
                            .lines()
                            .find_map(|l| l.strip_prefix("content-length: "))
                            .context("body")?
                            .parse()?;
                        if body.len() < size {
                            continue;
                        }
                        ensure!(
                            head.contains("device-id: 02:")
                                && head.contains("client-id: ")
                                && head.contains("activation-version: 1"),
                            "headers"
                        );
                        let mut status = "200 OK";
                        if head.starts_with("post /activate ") {
                            if state.fetch_add(1, Ordering::SeqCst) == 0 {
                                status = "202 Accepted"
                            }
                            data = json!({});
                        } else if state.load(Ordering::SeqCst) < 2 {
                            data["activation"] = json!({"code":"012345","challenge":"local-demo"});
                        }
                        let body = data.to_string();
                        s.write_all(format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).as_bytes()).await?;
                        break;
                    }
                }
                Ok(())
            });
        }
    });
    tokio::spawn(async move {
        while let Ok((s, _)) = ws.accept().await {
            tokio::spawn(websocket(s));
        }
    });
    tokio::spawn(async move {
        while let Ok((s, _)) = mq.accept().await {
            tokio::spawn(mqtt(s));
        }
    });
    Ok(base)
}

fn hello(mode: &str) -> Value {
    json!({"type":"hello","transport":mode,"session_id":"local","audio_params":{"format":"opus","channels":1,"sample_rate":16000,"frame_duration":60}})
}
fn notify(state: &str) -> Value {
    json!({"type":"tts","state":state})
}
// Deliberately simple endpointing for the loopback fixture only. A real
// platform decides the turn boundary itself, without device-side thresholds.
#[derive(Default)]
struct Endpointing {
    decoder: Option<opus::Decoder>,
    started: bool,
    quiet: usize,
    length: usize,
}
impl Endpointing {
    fn configure(&mut self, v: &Value) -> Result<()> {
        *self = Self::default();
        if v["state"] == "start" && (v["mode"] == "auto" || v["mode"] == "realtime") {
            self.decoder = Some(opus::Decoder::new(16000, opus::Channels::Mono)?);
        }
        Ok(())
    }
    fn record(&mut self, packet: &[u8]) -> Result<(bool, bool)> {
        let Some(dec) = self.decoder.as_mut() else {
            return Ok((true, false));
        };
        let mut samples = [0; 960];
        let n = dec.decode(packet, &mut samples, false)?;
        let loud = samples[..n].iter().any(|s| s.unsigned_abs() > 900);
        self.started |= loud;
        if !self.started {
            return Ok((false, false));
        }
        self.length += 1;
        self.quiet = if loud { 0 } else { self.quiet + 1 };
        if self.quiet >= 7 || self.length >= 80 {
            self.started = false;
            self.quiet = 0;
            self.length = 0;
            return Ok((true, true));
        }
        Ok((true, false))
    }
}
async fn websocket(s: TcpStream) -> Result<()> {
    use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
    #[allow(clippy::result_large_err)]
    let verify = |r: &Request, res: Response| {
        let h = r.headers();
        if h.get("authorization")
            .is_some_and(|v| v == "Bearer test-credential")
            && h.contains_key("device-id")
            && h.contains_key("client-id")
            && h.get("protocol-version").is_some_and(|v| v == "2")
        {
            Ok(res)
        } else {
            Err(Response::builder().status(401).body(None).unwrap())
        }
    };
    let mut ws = tokio_tungstenite::accept_hdr_async(s, verify).await?;
    let mut frames = vec![];
    let mut endpoint = Endpointing::default();
    while let Some(msg) = ws.next().await {
        let play = match msg? {
            Message::Text(t) => {
                let v: Value = serde_json::from_str(&t)?;
                if v["type"] == "hello" {
                    ws.send(Message::text(hello("websocket").to_string()))
                        .await?;
                }
                if v["state"] == "start" || v["type"] == "abort" {
                    frames.clear();
                    endpoint.configure(&v)?;
                }
                v["state"] == "stop"
            }
            Message::Binary(b) => {
                let (record, play) = endpoint.record(&ws_decode(2, &b)?)?;
                if record && frames.len() < 1000 {
                    frames.push(b);
                }
                play
            }
            _ => false,
        };
        if play && !frames.is_empty() {
            ws.send(Message::text(notify("start").to_string())).await?;
            for f in frames.drain(..) {
                ws.send(Message::Binary(f)).await?;
                tokio::time::sleep(std::time::Duration::from_millis(58)).await;
            }
            ws.send(Message::text(notify("stop").to_string())).await?;
        }
    }
    Ok(())
}

async fn publish(s: &mut TcpStream, v: Value) -> Result<()> {
    let mut buf = BytesMut::new();
    Publish::new("down", QoS::AtMostOnce, v.to_string()).write(&mut buf)?;
    s.write_all(&buf).await?;
    Ok(())
}
async fn replay(
    s: &mut TcpStream,
    udp: &UdpSocket,
    codec: &mut UdpCodec,
    frames: &mut Vec<(std::net::SocketAddr, Vec<u8>)>,
) -> Result<()> {
    if frames.is_empty() {
        return Ok(());
    }
    publish(s, notify("start")).await?;
    for (i, (addr, body)) in frames.drain(..).enumerate() {
        udp.send_to(&codec.seal(1000 + i as u32 * 60, &body)?, addr)
            .await?;
        tokio::time::sleep(std::time::Duration::from_millis(58)).await;
    }
    publish(s, notify("stop")).await
}
async fn mqtt(mut s: TcpStream) -> Result<()> {
    let udp = UdpSocket::bind("127.0.0.1:0").await?;
    let mut h = hello("udp");
    h["udp"] = json!({"server":"127.0.0.1","port":udp.local_addr()?.port(),
 "key":"000102030405060708090a0b0c0d0e0f","nonce":"01000000000000010000000000000000"});
    let mut codec = UdpCodec::new(&h["udp"])?;
    let mut buf = BytesMut::new();
    let mut raw = [0; 2048];
    let mut endpoint = Endpointing::default();
    let mut frames: Vec<(std::net::SocketAddr, Vec<u8>)> = Vec::new();
    loop {
        if let Ok(pkt) = Packet::read(&mut buf, 65536) {
            match pkt {
                Packet::Connect(_) => s.write_all(&[32, 2, 0, 0]).await?,
                Packet::Subscribe(t) => {
                    let [a, b] = t.pkid.to_be_bytes();
                    s.write_all(&[144, 3, a, b, 0]).await?;
                }
                Packet::PingReq => s.write_all(&[208, 0]).await?,
                Packet::Publish(p) => {
                    let v: Value = serde_json::from_slice(&p.payload)?;
                    if v["type"] == "hello" {
                        publish(&mut s, h.clone()).await?
                    }
                    if v["state"] == "start" || v["type"] == "abort" {
                        frames.clear();
                        endpoint.configure(&v)?;
                    }
                    if v["state"] == "stop" {
                        replay(&mut s, &udp, &mut codec, &mut frames).await?;
                    }
                }
                Packet::Disconnect => break,
                _ => {}
            }
            continue;
        }
        ensure!(buf.len() <= 65536, "packet too large");
        tokio::select! {
            n = s.read_buf(&mut buf) => if n? == 0 { break },
            packet = udp.recv_from(&mut raw) => {
                let (n,peer) = packet?;
                if let Some((body,_)) = codec.open(&raw[..n])? {
                    let (record,play)=endpoint.record(&body)?;
                    if record && frames.len() < 1000 { frames.push((peer,body)); }
                    if play {replay(&mut s,&udp,&mut codec,&mut frames).await?;}
                }
            }
        }
    }
    Ok(())
}

/// Run on a dedicated runtime so dropping the runtime closes all fixture sockets.
pub async fn check(log: crate::Trace) -> Result<()> {
    use crate::{audio, pending, Profile, Session};
    let p = Profile::new(&start(0, true).await?, false)?;
    log.emit("LOCAL", "本机自检 · 使用合成测试音，无麦克风或外部平台");
    ensure!(pending(&p.query(false, &log).await?), "模拟绑定未开始");
    ensure!(p.query(true, &log).await? == false, "缺少等待状态");
    ensure!(p.query(true, &log).await? == true, "模拟激活失败");
    let cfg = p.query(false, &log).await?;
    for mode in ["ws", "mqtt"] {
        let mut s = Session::open(&p, &cfg, mode, log.clone()).await?;
        tokio::time::timeout(std::time::Duration::from_secs(8), s.test(&audio::tone())).await??;
        let st = &s.stats;
        ensure!(
            st.tx_frames == 20
                && st.rx_frames == 20
                && st.decoded_samples == 19200
                && st.peak > 1000,
            "{mode} 音频不完整"
        );
        log.emit("PASS", format!("{mode} · 发送 20 帧，解码 20 帧"));
        s.close().await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::*;
    #[tokio::test]
    async fn local_activation_then_both_transports() -> Result<()> {
        let p = Profile::new(&start(0, true).await?, false)?;
        let log = Trace::new(|e| {
            assert!(!e.detail.contains("test-credential") && !e.detail.contains("012345"));
        });
        assert!(pending(&p.query(false, &log).await?));
        assert_eq!(p.query(true, &log).await?, false);
        assert_eq!(p.query(true, &log).await?, true);
        let v = p.query(false, &log).await?;
        assert!(!pending(&v));
        for mode in ["ws", "mqtt"] {
            let mut s = Session::open(&p, &v, mode, log.clone()).await?;
            tokio::time::timeout(std::time::Duration::from_secs(6), s.test(&audio::tone()))
                .await??;
            assert_eq!(s.stats.tx_frames, 20);
            assert_eq!(s.stats.rx_frames, 20);
            assert_eq!(s.stats.decoded_samples, 19200);
            assert!(s.stats.peak > 1000);
            s.close().await;
        }
        Ok(())
    }
}
