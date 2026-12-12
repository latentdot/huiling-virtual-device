use super::Options;
use anyhow::{ensure, Context, Result};
use hvd_device::{audio::*, input::Microphone, *};
use serde_json::json;
use std::time::Instant;
use tauri::Emitter;
use tokio::{
    sync::mpsc::UnboundedReceiver,
    time::{sleep, Duration},
};

pub enum Command {
    Wake(Option<String>),
    Arm(Option<String>, String),
    Disarm,
    End,
    Interrupt,
    Down(Option<String>),
    Up,
    Volume(u8),
    Bound,
}
pub struct Connection {
    pub profile: Profile,
    pub cfg: serde_json::Value,
    pub route: &'static str,
}
impl Connection {
    pub async fn open(&self, log: &Trace) -> Result<(Session, &'static str)> {
        match Session::open(&self.profile, &self.cfg, self.route, log.clone()).await {
            Ok(s) => Ok((s, self.route)),
            Err(_) if self.route == "mqtt" && self.cfg["websocket"].is_object() => {
                log.emit("WARN", "MQTT 握手失败，尝试平台提供的 WebSocket 通道");
                let s = Session::open(&self.profile, &self.cfg, "ws", log.clone()).await?;
                Ok((s, "ws"))
            }
            Err(e) => Err(e),
        }
    }
}
#[derive(Clone)]
pub struct Device {
    pub recorder: crate::capture::Recorder,
    pub app: tauri::AppHandle,
    pub run: u32,
}
impl Device {
    pub fn event(&self, key: &str, value: impl serde::Serialize) {
        let _ = self
            .app
            .emit("device", json!({"run":self.run,"key":key,"value":value}));
    }
    pub fn trace(&self) -> Trace {
        let handle = self.clone();
        Trace::new(move |e| handle.event("log", e))
    }
    async fn connect(
        &self,
        p: Profile,
        rx: &mut UnboundedReceiver<Command>,
        log: &Trace,
    ) -> Result<Connection> {
        let mut cfg = p.query(false, log).await?;
        while pending(&cfg) {
            let digits = code(&cfg).unwrap_or("");
            ensure!(
                digits.len() <= 16 && digits.bytes().all(|b| b.is_ascii_digit()),
                "无法识别绑定码"
            );
            self.event("code", digits);
            self.event("state", "binding");
            while !matches!(rx.recv().await.context("会话已结束")?, Command::Bound) {}
            self.event("state", "connecting");
            if cfg["activation"]["challenge"].is_string() {
                for _ in 0..10 {
                    if p.query(true, log).await? == true {
                        break;
                    }
                    sleep(Duration::from_secs(3)).await;
                }
            }
            cfg = p.query(false, log).await?;
        }
        self.event("code", "");
        let route = route(&cfg, p.legacy, "auto")?;
        self.event("route", route);
        Ok(Connection {
            profile: p,
            cfg,
            route,
        })
    }
    pub fn notice(&self, log: &Trace, message: &str) {
        log.emit("WARN", message);
        self.event("notice", message);
    }

    pub async fn run(
        &self,
        o: Options,
        profile: Option<Profile>,
        mut rx: UnboundedReceiver<Command>,
        log: Trace,
    ) -> Result<()> {
        if o.check {
            lab::check(log.clone()).await?;
            log.emit("PASS", "本机双协议自检通过");
            return Ok(());
        }
        let connection = if let Some(p) = profile {
            Some(self.connect(p, &mut rx, &log).await?)
        } else {
            log.emit("LOCAL", "离线试机 · 不发送网络请求");
            None
        };
        let (out, _play) = Speaker::start(log.clone()).context("扬声器不可用，请检查默认输出")?;
        out.set_volume(o.volume);
        if let Some(conn) = connection {
            return self.continuous(conn, o.interrupt, rx, out, log).await;
        }
        self.event("state", "ready");
        log.emit("DEVICE", "设备就绪");
        self.local_test(out, rx, log).await
    }
    // Local audition never owns a network session, even if an OTA was filled in.
    async fn local_test(
        &self,
        out: Speaker,
        mut rx: UnboundedReceiver<Command>,
        log: Trace,
    ) -> Result<()> {
        let mut mic: Option<Microphone> = None;
        let mut turn = Turn::default();
        let mut playing = false;
        let mut last_frame = Instant::now();
        let mut clock = tokio::time::interval(Duration::from_millis(80));
        clock.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        enum Action {
            Control(Command),
            Frame(Option<Pcm>),
            Tick,
        }
        loop {
            let action = tokio::select! {
                cmd = rx.recv() => Action::Control(cmd.context("控制通道关闭")?),
                sample = async {
                    match &mut mic {
                        Some(m) => m.recv().await,
                        None => std::future::pending().await,
                    }
                } => Action::Frame(sample),
                _ = clock.tick() => Action::Tick,
            };
            match action {
                Action::Control(Command::Down(selected)) if mic.is_none() => {
                    self.event("notice", "");
                    if playing || !out.empty() {
                        out.clear();
                        playing = false;
                        self.event("state", "ready");
                        log.emit("DEVICE", "打断播放");
                        continue;
                    }
                    self.event("text", "");
                    self.event("state", "opening");
                    match crate::access::authorize()
                        .await
                        .and_then(|_| Microphone::open(selected.as_deref(), &log))
                    {
                        Ok(stream) => {
                            self.event("source", &stream.name);
                            mic = Some(stream);
                            turn = Turn::default();
                            last_frame = Instant::now();
                            log.emit("MIC", "开始采集");
                            self.event("state", "listening");
                        }
                        Err(e) => {
                            self.notice(&log, &e.to_string());
                            self.event("state", "ready");
                        }
                    }
                    continue;
                }
                Action::Control(Command::Volume(v)) => {
                    out.set_volume(v);
                    continue;
                }
                Action::Control(Command::Up) if mic.is_some() => {}
                Action::Control(_) => continue,
                Action::Frame(Some(chunk)) => {
                    last_frame = Instant::now();
                    let level = turn.push(chunk);
                    self.event(
                        "meter",
                        json!({"peak":level,"max":turn.peak,"frames":turn.frames}),
                    );
                    if turn.frames < 80 {
                        continue;
                    }
                    log.emit("MIC", "达到录音上限");
                }
                Action::Frame(None) => {
                    mic = None;
                    self.notice(&log, "音频输入中断，请检查设备连接并重新选择麦克风");
                    self.event("state", "ready");
                    continue;
                }
                Action::Tick => {
                    let peak = out.take_peak();
                    if playing {
                        self.event("speaker", peak);
                    }
                    ensure!(!out.failed(), "播放设备已断开，请检查系统输出后重新连接");
                    if mic.is_some() && last_frame.elapsed() >= Duration::from_secs(3) {
                        mic = None;
                        self.notice(&log, "麦克风没有返回数据，请检查录音权限或切换设备");
                        self.event("state", "ready");
                    }
                    if playing && out.empty() {
                        playing = false;
                        self.event("state", "ready");
                        log.emit("AUDIO", "播放队列已清空");
                    }
                    continue;
                }
            }
            // Only release and the per-turn capture limit reach this boundary.
            if mic.is_none() {
                continue;
            }
            mic = None;
            log.emit(
                "MIC",
                format!("停止采集 · {} 帧 · 峰值 {} dBFS", turn.frames, turn.db()),
            );
            if let Some(message) = turn.problem() {
                self.notice(&log, message);
                self.event("state", "ready");
            } else {
                let samples: Vec<_> = turn.queue.drain(..).flatten().collect();
                out.push(&samples, 16000)?;
                playing = true;
                self.event("state", "playing");
            }
        }
    }
}

// A local test is limited to 80 frames (4.8 seconds).
#[derive(Default)]
struct Turn {
    queue: std::collections::VecDeque<Pcm>,
    peak: u16,
    frames: usize,
}
impl Turn {
    fn push(&mut self, pcm: Pcm) -> u16 {
        let peak = pcm
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap_or_default();
        self.peak = self.peak.max(peak);
        self.frames += 1;
        self.queue.push_back(pcm);
        peak
    }
    fn db(&self) -> i32 {
        (20. * (self.peak.max(1) as f32 / 32768.).log10()).round() as i32
    }
    fn audible(&self) -> bool {
        self.peak >= 16 && self.frames >= 3
    }
    fn problem(&self) -> Option<&'static str> {
        if self.frames < 3 {
            Some("按住麦克风说完一句话再松开，刚才按得太短了。")
        } else if !self.audible() {
            Some("几乎没有输入声音，请检查静音键、麦克风权限或切换输入设备。")
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn mqtt_setup_failure_falls_back_before_first_listen() -> Result<()> {
        let profile = Profile::new(&lab::start(0, false).await?, false)?;
        let log = Trace::new(|_| {});
        let mut cfg = profile.query(false, &log).await?;
        cfg["mqtt"] = json!({});
        let conn = Connection {
            profile,
            cfg,
            route: "mqtt",
        };
        let (mut link, route) = conn.open(&log).await?;
        assert_eq!(route, "ws");
        assert_eq!(link.stats.tx_frames, 0);
        link.close().await;
        Ok(())
    }
    #[test]
    fn local_audition_rejects_short_and_silent_presses() {
        let mut t = Turn::default();
        assert!(t.problem().is_some());
        t.push(vec![1000; FRAME]);
        assert!(!t.audible());
        let mut t = Turn::default();
        for _ in 0..79 {
            t.push(vec![0; FRAME]);
        }
        assert!(t.problem().is_some());
        assert_eq!(t.queue.len(), 79);
        t.push(vec![i16::MIN; FRAME]);
        assert_eq!(t.queue.len(), 80);
        assert!(t.audible());
        assert_eq!(t.db(), 0);
    }
}
