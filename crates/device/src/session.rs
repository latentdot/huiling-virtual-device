use super::{
    audio::*,
    wire::{Packet, Wire},
    *,
};
use anyhow::{bail, ensure, Context, Result};
use opus::{Application, Channels, Decoder, Encoder};
use serde_json::{json, Value};
use tokio::time::{timeout, Duration};

pub enum Signal {
    Other,
    Spoke(String),
    Text(String),
    Partial(String),
    Playing,
    End,
    Audio(Pcm),
    Bye,
    Volume(u8),
}
pub struct Session {
    wire: Wire,
    id: String,
    enc: Encoder,
    dec: Decoder,
    pub hz: u32,
    pub dialogue: Option<ListenMode>,
    log: Trace,
    pub stats: Stats,
    started: Instant,
    vol: u8,
    pad_realtime: bool,
    tail: Option<(u8, tokio::time::Instant)>,
}
#[derive(Serialize, Default)]
pub struct Stats {
    pub tx_frames: u32,
    pub rx_frames: u32,
    pub decoded_samples: u64,
    pub peak: u16,
    pub first_audio_ms: Option<u128>,
}
impl Session {
    pub async fn open(p: &Profile, c: &Value, choice: &str, log: Trace) -> Result<Self> {
        ensure!(!pending(c), "设备尚待绑定");
        let mode = route(c, p.legacy, choice)?;
        log.emit("ROUTE", format!("{} · {} → {mode}", p.version(), choice));
        timeout(Duration::from_secs(12), async {
            let mut volume = 75;
            let mut wire = Wire::connect(p, c, mode, log.clone()).await?;
            let hello = loop {
                if let Packet::Control(v) = wire.next().await? {
                    if v["type"] == "hello" {
                        break v;
                    }
                    if v["type"] == "mcp" {
                        mcp(&mut wire, &v, &mut volume).await?;
                    }
                }
            };
            wire.configure(&hello).await?;
            let params = &hello["audio_params"];
            ensure!(
                params["format"].as_str().unwrap_or("opus") == "opus"
                    && params["channels"].as_u64().unwrap_or(1) == 1,
                "仅支持单声道 Opus"
            );
            let hz = u32::try_from(params["sample_rate"].as_u64().unwrap_or(24000))?;
            let dec = Decoder::new(hz, Channels::Mono)?;
            let enc = Encoder::new(16000, Channels::Mono, Application::Voip)?;
            log.emit("AUDIO", format!("Opus ↑ 16000 Hz / 60 ms ↓ {hz} Hz"));
            Ok(Self {
                wire,
                enc,
                dec,
                hz,
                dialogue: ListenMode::advertised(&hello),
                log,
                id: hello["session_id"].as_str().unwrap_or("").into(),
                stats: Stats::default(),
                started: Instant::now(),
                vol: volume,
                pad_realtime: ListenMode::resolve(&p.endpoint, None) == ListenMode::Realtime,
                tail: None,
            })
        })
        .await
        .context("连接或服务端 hello 等待超时")?
    }
    /// A physical button just opens listening. Only a detected word is
    /// reported as text, without uploading the standby audio buffer.
    pub async fn wake(&mut self, word: Option<&str>, mode: ListenMode) -> Result<()> {
        if let Some(word) = word {
            ensure!(
                !word.is_empty()
                    && word.chars().count() <= 50
                    && !word.chars().any(char::is_control),
                "唤醒词格式无效"
            );
            self.log.emit("WAKE", "本地唤醒词命中 · 上报 detect");
            self.wire
                .send(json!({"session_id":self.id,"type":"listen","state":"detect","text":word}))
                .await?;
        }
        self.listen(mode).await
    }
    pub async fn listen(&mut self, mode: ListenMode) -> Result<()> {
        self.tail = None;
        self.log.emit("LISTEN", format!("mode={}", mode.as_str()));
        self.enc.reset_state()?;
        self.wire
            .send(json!({"session_id":self.id,"type":"listen","state":"start","mode":mode}))
            .await
    }
    /// Realtime VAD needs actual silent Opus frames after a press. Stop the mic
    /// before calling this. Keep receiving replies while sending *only* zero PCM.
    pub async fn release(&mut self, mode: ListenMode) -> Result<()> {
        if mode == ListenMode::Realtime && self.pad_realtime {
            self.log.emit("VAD", "麦克风已关闭 · 补充句尾静音");
            self.tail = Some((34, tokio::time::Instant::now() + Duration::from_millis(60)));
            Ok(())
        } else {
            self.stop().await
        }
    }
    pub async fn stop(&mut self) -> Result<()> {
        self.tail = None;
        self.wire
            .send(json!({"session_id":self.id,"type":"listen","state":"stop"}))
            .await
    }
    pub async fn abort(&mut self) -> Result<()> {
        self.abort_playback(false).await
    }
    async fn abort_playback(&mut self, keyword: bool) -> Result<()> {
        self.tail = None;
        self.dec.reset_state()?;
        let mut msg = json!({"session_id":self.id,"type":"abort"});
        if keyword {
            msg["reason"] = json!("wake_word_detected");
        }
        self.wire.send(msg).await
    }
    /// Resume only after abort. The server may have disposed of the old ASR input.
    pub async fn interrupt(&mut self, mode: ListenMode, keyword: bool) -> Result<()> {
        timeout(Duration::from_secs(3), async {
            self.abort_playback(keyword).await?;
            self.listen(mode).await
        })
        .await
        .context("打断后恢复聆听超时")?
    }
    pub async fn transmit(&mut self, pcm: &[i16]) -> Result<()> {
        ensure!(pcm.len() == FRAME, "需要 60ms 音频");
        let pkt = self.enc.encode_vec(pcm, 1600)?;
        self.wire
            .audio(self.started.elapsed().as_millis() as u32, &pkt)
            .await?;
        self.stats.tx_frames += 1;
        if self.stats.tx_frames % 16 == 1 {
            self.log
                .emit("OPUS", format!("↑ 已发送 {} 帧", self.stats.tx_frames));
        }
        Ok(())
    }
    pub async fn next(&mut self) -> Result<Signal> {
        if let Some((remaining, deadline)) = self.tail {
            tokio::select! {
                packet = self.wire.next() => {
                    let event = self.handle(packet?).await?;
                    if matches!(event,Signal::Playing|Signal::End|Signal::Audio(_)|Signal::Bye|Signal::Spoke(_)) {
                        self.tail = None;
                    }
                    return Ok(event);
                }
                _ = tokio::time::sleep_until(deadline) => {
                    if remaining == 0 {
                        self.stop().await?;
                    } else {
                        self.transmit(&[0; FRAME]).await?;
                        self.tail = Some((remaining-1, tokio::time::Instant::now()+Duration::from_millis(60)));
                    }
                    return Ok(Signal::Other);
                }
            }
        }
        let packet = self.wire.next().await?;
        self.handle(packet).await
    }
    async fn handle(&mut self, packet: Packet) -> Result<Signal> {
        match packet {
            Packet::Audio(frame) => {
                let mut pcm = vec![0; self.hz as usize * 120 / 1000];
                let n = self
                    .dec
                    .decode(&frame, &mut pcm, false)
                    .context("下行 Opus 解码失败")?;
                pcm.truncate(n);
                self.stats.rx_frames += 1;
                self.stats.decoded_samples += n as u64;
                self.stats.peak = self
                    .stats
                    .peak
                    .max(pcm.iter().map(|x| x.unsigned_abs()).max().unwrap_or(0));
                self.stats
                    .first_audio_ms
                    .get_or_insert(self.started.elapsed().as_millis());
                if self.stats.rx_frames % 16 == 1 {
                    self.log
                        .emit("OPUS", format!("↓ 已解码 {} 帧", self.stats.rx_frames));
                }
                Ok(Signal::Audio(pcm))
            }
            Packet::Control(v) => {
                if let Some(id) = v["session_id"].as_str() {
                    if !id.is_empty() && !self.id.is_empty() && id != self.id {
                        return Ok(Signal::Other);
                    }
                }
                let text = || {
                    v["text"]
                        .as_str()
                        .unwrap_or_default()
                        .chars()
                        .take(512)
                        .collect()
                };
                Ok(
                    match (
                        v["type"].as_str().unwrap_or_default(),
                        v["state"].as_str().unwrap_or_default(),
                    ) {
                        ("tts", "start") => {
                            // Each reply starts a new encoder on the reference service.
                            // Reset prediction and overlap history once per TTS stream,
                            // never between sentence_start messages or audio frames.
                            self.dec.reset_state()?;
                            Signal::Playing
                        }
                        ("tts", "stop") => Signal::End,
                        ("tts", "sentence_start") => Signal::Spoke(text()),
                        ("stt", "partial") => Signal::Partial(text()),
                        ("stt", _) => Signal::Text(text()),
                        ("goodbye", _) => Signal::Bye,
                        ("mcp", _) => {
                            mcp(&mut self.wire, &v, &mut self.vol).await?;
                            Signal::Volume(self.vol)
                        }
                        _ => Signal::Other,
                    },
                )
            }
        }
    }
    pub fn set_volume(&mut self, n: u8) {
        self.vol = n.min(100)
    }
    pub async fn close(&mut self) {
        let _ = timeout(Duration::from_millis(500), self.wire.close(&self.id)).await;
    }
    pub async fn test(&mut self, pcm: &[i16]) -> Result<()> {
        self.test_with_mode(pcm, ListenMode::Manual).await
    }
    pub async fn test_with_mode(&mut self, pcm: &[i16], mode: ListenMode) -> Result<()> {
        self.listen(mode).await?;
        let mut chunks = pcm.chunks(FRAME);
        let mut done = false;
        let mut tick = tokio::time::interval(Duration::from_millis(60));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut end = false;
        loop {
            tokio::select! {
                _ = tick.tick(), if !done => {
                    if let Some(chunk) = chunks.next() {
                        let mut padded = [0; FRAME];
                        padded[..chunk.len()].copy_from_slice(chunk);
                        self.transmit(&padded).await?;
                    } else {
                        self.release(mode).await?;
                        done = true;
                        if end { break; }
                    }
                }
                packet = self.next() => match packet? {
                    Signal::End => {
                        end = true;
                        if done { break; }
                    }
                    Signal::Bye => break,
                    _ => {}
                }
            }
        }
        ensure!(done, "服务端提前结束");
        if self.stats.rx_frames == 0 {
            bail!("未收到下行音频")
        }
        ensure!(self.stats.peak > 0, "解码结果为静音");
        Ok(())
    }
}

async fn mcp(wire: &mut Wire, v: &Value, volume: &mut u8) -> Result<()> {
    let p = &v["payload"];
    if p["id"].is_null() {
        return Ok(());
    }
    let mut r = json!({"id":p["id"],"jsonrpc":"2.0"});
    let result = match p["method"].as_str().unwrap_or_default() {
        "initialize" => Some(
            json!({"protocolVersion":"2024-11-05","capabilities":{"tools":{}},"serverInfo":{"name":"hvd","version":env!("CARGO_PKG_VERSION")}}),
        ),
        "tools/list" => Some(json!({"tools":[
        {"name":"self.get_device_status","description":"Read speaker level","inputSchema":{"type":"object","properties":{}}},
        {"name":"self.audio_speaker.set_volume","description":"Set virtual speaker level","inputSchema":{"type":"object","properties":{"volume":{"type":"integer","minimum":0,"maximum":100}},"required":["volume"]}}
        ]})),
        "tools/call" => {
            let params = &p["params"];
            let name = params["name"].as_str().unwrap_or_default();
            let valid = match name {
                "self.get_device_status" => true,
                "self.audio_speaker.set_volume" => {
                    if let Some(n) = params["arguments"]["volume"].as_u64().filter(|x| *x <= 100) {
                        *volume = n as u8;
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            };
            let msg = if valid {
                json!({"audio_speaker":{"volume":*volume}}).to_string()
            } else {
                "Unsupported tool or invalid arguments".into()
            };
            Some(json!({"isError":!valid,"content":[{"type":"text","text":msg}]}))
        }
        _ => None,
    };
    if let Some(x) = result {
        r["result"] = x
    } else {
        r["error"] = json!({"code":-32601,"message":"Method not found"})
    }
    wire.send(json!({"type":"mcp","session_id":v["session_id"].as_str().unwrap_or(""),"payload":r}))
        .await
}

#[cfg(test)]
mod interrupt_tests {
    use super::*;
    use futures_util::{SinkExt, StreamExt};
    use tokio_tungstenite::tungstenite::Message;
    #[tokio::test]
    async fn abort_precedes_fresh_listen_and_audio() -> Result<()> {
        timeout(Duration::from_secs(6), async {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
            let cfg = json!({"websocket":{"url":format!("ws://{}/",listener.local_addr()?)}});
            let profile = Profile::new("http://127.0.0.1/", false)?;
            let server = tokio::spawn(async move {
                let (sock, _) = listener.accept().await?;
                let mut ws = tokio_tungstenite::accept_async(sock).await?;
                let hello = ws.next().await.context("missing hello")??;
                assert_eq!(
                    serde_json::from_slice::<Value>(&hello.into_data())?["type"],
                    "hello"
                );
                ws.send(Message::text(
                    json!({"type":"hello","transport":"websocket","session_id":"turn","dialogue":{"listen_mode":"auto"}})
                        .to_string(),
                ))
                .await?;
                for (mode, word) in [("auto", false), ("realtime", false), ("auto", true)] {
                    let abort: Value = serde_json::from_slice(
                        &ws.next().await.context("missing abort")??.into_data(),
                    )?;
                    assert_eq!(abort["type"], "abort");
                    assert_eq!(abort["session_id"], "turn");
                    assert_eq!(
                        abort["reason"].as_str(),
                        word.then_some("wake_word_detected")
                    );
                    let listen: Value = serde_json::from_slice(
                        &ws.next().await.context("missing listen")??.into_data(),
                    )?;
                    assert_eq!(listen["type"], "listen");
                    assert_eq!(listen["state"], "start");
                    assert_eq!(listen["mode"], mode);
                    assert!(ws.next().await.context("missing audio")??.is_binary());
                }
                Ok::<_, anyhow::Error>(())
            });
            let mut s = Session::open(&profile, &cfg, "auto", Trace::new(|_| {})).await?;
            assert_eq!(s.dialogue, Some(ListenMode::Auto));
            for (mode, word) in [
                (ListenMode::Auto, false),
                (ListenMode::Realtime, false),
                (ListenMode::Auto, true),
            ] {
                s.interrupt(mode, word).await?;
                s.transmit(&[0; FRAME]).await?;
            }
            server.await?
        })
        .await?
    }
}
