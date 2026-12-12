//! Opt-in private diagnostics, isolated from Trace and the clipboard report.
//! No disk writes on the audio path. Only a user export can create a file.
use anyhow::{ensure, Context, Result};
use hvd_device::Signal;
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    io::Write,
    sync::{Arc, Mutex},
};
use tauri::Manager;

const SECONDS: usize = 180;
const MAX_LINES: usize = 500;
#[derive(Default, Clone)]
pub struct Recorder(Arc<Mutex<Buffer>>);
#[derive(Default)]
struct Buffer {
    run: Option<u32>,
    active: bool,
    full: bool,
    lines: Vec<Line>,
    up: Track,
    down: Track,
}
#[derive(Serialize)]
struct Line {
    ms: u64,
    kind: &'static str,
    text: String,
}
#[derive(Default, Serialize)]
struct Track {
    hz: u32,
    // Packet arrival/send times and PCM offsets align the tracks with Trace.
    frames: Vec<(u64, usize)>,
    #[serde(skip)]
    pcm: Vec<i16>,
}
impl Track {
    fn push(&mut self, ms: u64, hz: u32, data: &[i16]) -> bool {
        if data.is_empty() {
            return true;
        }
        if self.hz != 0 && self.hz != hz
            || self.frames.len() >= 72000
            || self.pcm.len() + data.len() > hz as usize * SECONDS
        {
            return false;
        }
        self.hz = hz;
        self.frames.push((ms, self.pcm.len()));
        self.pcm.extend_from_slice(data);
        true
    }
    fn info(&self) -> Value {
        json!({"hz":self.hz,"ms":self.pcm.len()*1000/self.hz.max(1) as usize,"frames":self.frames.len()})
    }
    fn wav(&self) -> Result<Vec<u8>> {
        ensure!(!self.pcm.is_empty(), "当前方向还没有音频");
        let mut out = std::io::Cursor::new(Vec::new());
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: self.hz,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::new(&mut out, spec)?;
        for s in &self.pcm {
            writer.write_sample(*s)?;
        }
        writer.finalize()?;
        Ok(out.into_inner())
    }
}
impl Buffer {
    fn start(&mut self, run: u32) -> Result<()> {
        ensure!(
            self.run.is_none() || self.run == Some(run),
            "请先导出或清除上一连接的记录"
        );
        ensure!(!self.full, "已达到记录上限，请先导出或清除");
        self.run = Some(run);
        self.active = true;
        Ok(())
    }
    fn status(&self) -> Value {
        json!({"run":self.run,"active":self.active,"full":self.full,"lines":self.lines,"up":self.up.info(),"down":self.down.info()})
    }
    fn export(&self, kind: &str) -> Result<Vec<u8>> {
        ensure!(!self.active && self.run.is_some(), "请先停止记录");
        match kind {
            "up" => self.up.wav(),
            "down" => self.down.wav(),
            "timeline" => Ok(serde_json::to_vec_pretty(
                &json!({"version":env!("CARGO_PKG_VERSION"),"format":"frames = [elapsed_ms, sample_offset]","captured":self.status(),"up":self.up,"down":self.down}),
            )?),
            _ => anyhow::bail!("不支持的文件类型"),
        }
    }
}
impl Recorder {
    pub fn start(&self, run: u32) -> Result<()> {
        self.0.lock().unwrap().start(run)
    }
    pub fn stop(&self, run: u32) {
        let mut b = self.0.lock().unwrap();
        if b.run == Some(run) {
            b.active = false;
        }
    }
    fn update(&self, run: u32, f: impl FnOnce(&mut Buffer) -> bool) {
        let mut b = self.0.lock().unwrap();
        if b.active && b.run == Some(run) && !f(&mut b) {
            b.active = false;
            b.full = true;
        }
    }
    pub fn audio(&self, run: u32, ms: u64, up: bool, hz: u32, data: &[i16]) {
        self.update(run, |b| {
            if up { &mut b.up } else { &mut b.down }.push(ms, hz, data)
        });
    }
    pub fn signal(&self, run: u32, ms: u64, s: &Signal) {
        let (kind, text) = match s {
            Signal::Text(v) => ("识别", v),
            Signal::Partial(v) => ("识别中", v),
            Signal::Spoke(v) => ("回复", v),
            _ => return,
        };
        if text.trim().is_empty() {
            return;
        }
        self.update(run, |b| {
            if kind != "回复" && b.lines.last().is_some_and(|l| l.kind == "识别中") {
                b.lines.pop();
            }
            if b.lines.len() >= MAX_LINES {
                return false;
            }
            b.lines.push(Line {
                ms,
                kind,
                text: text.clone(),
            });
            true
        });
    }
}

#[tauri::command]
pub fn capture(
    state: tauri::State<'_, crate::Controller>,
    recorder: tauri::State<'_, Recorder>,
    action: String,
    run: u32,
) -> Result<Value, String> {
    let tasks = state.0.lock().unwrap();
    let mut b = recorder.0.lock().unwrap();
    match action.as_str() {
        "start" if tasks.as_ref().is_some_and(|t| t.online && t.run == run) => {
            b.start(run).map_err(|e| e.to_string())?
        }
        "stop" => b.active = false,
        "clear" => *b = Buffer::default(),
        "status" => {}
        _ => return Err("请先连接设备".into()),
    }
    Ok(b.status())
}
#[tauri::command]
pub async fn recording(
    app: tauri::AppHandle,
    kind: String,
    save: bool,
) -> Result<tauri::ipc::Response, String> {
    tauri::async_runtime::spawn_blocking(move || -> Result<_> {
        let data = app.state::<Recorder>().0.lock().unwrap().export(&kind)?;
        if !save {
            return Ok(tauri::ipc::Response::new(data));
        }
        let dir = app.path().download_dir()?;
        let ext = if kind == "timeline" { "json" } else { "wav" };
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_millis();
        let name = format!("HVD-{stamp}-{kind}.{ext}");
        let mut file = tempfile::NamedTempFile::new_in(&dir).context("无法写入下载目录")?;
        file.write_all(&data).context("写入失败，请检查磁盘空间")?;
        file.persist_noclobber(dir.join(&name))
            .context("无法保存到下载目录")?;
        Ok(tauri::ipc::Response::new(name.into_bytes()))
    })
    .await
    .map_err(|_| "导出失败")?
    .map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn private_opt_in_and_connection_boundary() {
        let r = Recorder::default();
        let put = |run| r.audio(run, 100, true, 16000, &[10; 960]);
        put(2);
        r.signal(2, 1, &Signal::Text("before".into()));
        r.start(2).unwrap();
        put(1);
        put(2);
        r.signal(2, 2, &Signal::Partial("你".into()));
        r.signal(2, 3, &Signal::Text("你好".into()));
        r.signal(2, 4, &Signal::Spoke("早上好".into()));
        assert!(r.0.lock().unwrap().export("up").is_err());
        r.stop(2);
        put(2);
        assert!(r.start(3).is_err());
        let b = r.0.lock().unwrap();
        assert_eq!(b.lines.len(), 2);
        assert_eq!(b.lines[0].text, "你好");
        assert_eq!(b.up.frames, [(100, 0)]);
        assert_eq!(b.up.pcm.len(), 960);
        assert!(b.export("down").is_err());
        let wav = b.export("up").unwrap();
        let wav = hound::WavReader::new(std::io::Cursor::new(wav)).unwrap();
        assert_eq!(wav.duration(), 960);
        assert_eq!(wav.spec().sample_rate, 16000);
        let json: Value = serde_json::from_slice(&b.export("timeline").unwrap()).unwrap();
        assert!(json["up"].get("pcm").is_none());
        assert_eq!(json["captured"]["lines"][1]["ms"], 4);
    }
    #[test]
    fn no_mixed_rates_or_unbounded_capture() {
        let r = Recorder::default();
        r.start(2).unwrap();
        r.audio(2, 0, false, 24000, &[1; 1440]);
        r.audio(2, 60, false, 16000, &[1; 960]);
        let b = r.0.lock().unwrap();
        assert!(!b.active && b.full);
        assert_eq!(b.down.pcm.len(), 1440);
        let mut track = Track::default();
        assert!(!track.push(1, 8000, &vec![0; SECONDS * 8000 + 1]));
    }
}
