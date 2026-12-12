//! Device discovery never starts an input stream. A pinned device must resolve
//! unambiguously at press time, otherwise recording is refused.
use crate::{
    audio::{Pcm, FRAME},
    Trace,
};
use anyhow::{bail, ensure, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, FromSample, Sample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use serde::Serialize;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::mpsc;

#[derive(Serialize)]
pub struct Inputs {
    default: Option<String>,
    devices: Vec<String>,
    output: Option<String>,
}

pub fn inputs() -> Result<Inputs> {
    let host = cpal::default_host();
    let mut devices: Vec<_> = host
        .input_devices()?
        .filter_map(|d| d.name().ok())
        .filter(|name| !name.is_empty())
        .collect();
    devices.sort();
    Ok(Inputs {
        devices,
        default: host.default_input_device().and_then(|d| d.name().ok()),
        output: host.default_output_device().and_then(|d| d.name().ok()),
    })
}

fn resolve(name: Option<&str>) -> Result<Device> {
    let host = cpal::default_host();
    let Some(name) = name else {
        return host
            .default_input_device()
            .context("未找到默认麦克风，请选择输入设备");
    };
    let mut found = host
        .input_devices()
        .context("读取麦克风列表失败，请刷新")?
        .filter(|d| d.name().ok().as_deref() == Some(name));
    let device = found.next().context("所选麦克风已断开，请重新选择")?;
    ensure!(
        found.next().is_none(),
        "发现多个同名麦克风，请在系统中指定后选择跟随系统"
    );
    Ok(device)
}

pub struct Microphone {
    _stream: Stream,
    rx: mpsc::Receiver<Pcm>,
    failed: Arc<AtomicBool>,
    pub name: String,
}
impl Microphone {
    pub fn open(selected: Option<&str>, log: &Trace) -> Result<Self> {
        let d = resolve(selected)?;
        let name = d.name().unwrap_or_else(|_| "系统默认".to_owned());
        let s = d
            .default_input_config()
            .context("无法读取输入格式，请检查设备连接或切换麦克风")?;
        let cfg = s.config();
        ensure!(
            cfg.channels > 0 && cfg.channels <= 64 && cfg.sample_rate.0 >= 8000,
            "麦克风格式异常，请切换设备"
        );
        let (tx, rx) = mpsc::channel(12);
        let failed = Arc::new(AtomicBool::new(false));
        let stream = match s.sample_format() {
            SampleFormat::F32 => input::<f32>(&d, &cfg, tx, failed.clone()),
            SampleFormat::I16 => input::<i16>(&d, &cfg, tx, failed.clone()),
            SampleFormat::U16 => input::<u16>(&d, &cfg, tx, failed.clone()),
            SampleFormat::I32 => input::<i32>(&d, &cfg, tx, failed.clone()),
            _ => bail!("不支持该输入格式，请切换麦克风"),
        }
        .context("无法打开麦克风，请检查录音权限或切换设备")?;
        stream
            .play()
            .context("无法启动录音，请检查麦克风权限和设备占用")?;
        log.emit(
            "MIC",
            format!(
                "{} · {} Hz · {} 声道",
                if selected.is_some() {
                    "指定输入"
                } else {
                    "系统默认"
                },
                cfg.sample_rate.0,
                cfg.channels
            ),
        );
        Ok(Self {
            _stream: stream,
            rx,
            failed,
            name,
        })
    }
    pub async fn recv(&mut self) -> Option<Pcm> {
        if self.failed.load(Ordering::Relaxed) {
            return None;
        }
        self.rx.recv().await
    }
}

// Select a whole channel per 60 ms block. A stereo wireless receiver may carry
// speech only on one side, or the same signal in opposite polarity.
struct Converter {
    hz: u32,
    phase: u32,
    sums: Vec<f32>,
    count: u32,
    channels: Vec<Vec<i16>>,
}
impl Converter {
    fn new(hz: u32, channels: usize) -> Self {
        Self {
            hz,
            phase: 0,
            sums: vec![0.; channels],
            count: 0,
            channels: (0..channels).map(|_| Vec::with_capacity(FRAME)).collect(),
        }
    }
    fn push<T: SizedSample>(&mut self, data: &[T], mut send: impl FnMut(Pcm))
    where
        f32: FromSample<T>,
    {
        for samples in data.chunks_exact(self.channels.len()) {
            for (sum, sample) in self.sums.iter_mut().zip(samples) {
                *sum += sample.to_sample::<f32>();
            }
            self.count += 1;
            self.phase += 16000;
            if self.phase < self.hz {
                continue;
            }
            while self.phase >= self.hz {
                self.phase -= self.hz;
                for (channel, sum) in self.channels.iter_mut().zip(&self.sums) {
                    channel.push(i16::from_sample((sum / self.count as f32).clamp(-1., 1.)));
                }
                if self.channels[0].len() == FRAME {
                    let best = self
                        .channels
                        .iter_mut()
                        .max_by_key(|c| c.iter().map(|&v| i64::from(v).pow(2)).sum::<i64>())
                        .unwrap();
                    send(std::mem::replace(best, Vec::with_capacity(FRAME)));
                    for channel in &mut self.channels {
                        channel.clear()
                    }
                }
            }
            self.sums.fill(0.);
            self.count = 0;
        }
    }
}

fn input<T: SizedSample>(
    d: &Device,
    cfg: &StreamConfig,
    tx: mpsc::Sender<Pcm>,
    failed: Arc<AtomicBool>,
) -> Result<Stream>
where
    f32: FromSample<T>,
{
    let mut converter = Converter::new(cfg.sample_rate.0, cfg.channels as usize);
    let overrun = failed.clone();
    Ok(d.build_input_stream(
        cfg,
        move |data: &[T], _| {
            converter.push(data, |pcm| {
                if tx.try_send(pcm).is_err() {
                    overrun.store(true, Ordering::Relaxed);
                }
            });
        },
        move |_| failed.store(true, Ordering::Relaxed),
        None,
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stereo_and_fractional_sampling() {
        for hz in [8000, 16000, 44100, 48000] {
            for pair in [[0., 0.5], [-0.5, 0.], [0.5, -0.5], [0., 0.]] {
                let data = pair.repeat(hz * 3 / 25);
                let mut c = Converter::new(hz as u32, 2);
                let mut result = vec![];
                for part in data.chunks(274) {
                    c.push::<f32>(part, |pcm| result.extend(pcm));
                }
                assert_eq!(result.len(), 2 * FRAME);
                let expected = if pair == [0., 0.] { 0 } else { 16384 };
                assert!(result.iter().all(|x| x.unsigned_abs() == expected));
            }
        }
    }
}
