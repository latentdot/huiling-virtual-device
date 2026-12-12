//! Single producer on the device thread, single consumer in the output
//! callback. No resampling, allocation, mutex or IPC in the output path.
use super::{audio::FRAME, Trace};
use anyhow::{bail, ensure, Context, Result};
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device, FromSample, SampleFormat, SizedSample, Stream, StreamConfig,
};
use rtrb::{Consumer, Producer, RingBuffer};
use std::{
    cell::{Cell, RefCell},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering},
        Arc,
    },
};

const START_MS: usize = 24;
const FADE_MS: usize = 4;
#[derive(Default)]
struct Shared {
    volume: AtomicU8,
    peak: AtomicU8,
    failed: AtomicBool,
    reference: AtomicBool,
    played: AtomicU64,
    skip_to: AtomicU64,
    gaps: AtomicU64,
    voice: AtomicBool,
}

pub struct Speaker {
    shared: Arc<Shared>,
    tx: RefCell<Producer<i16>>,
    written: Cell<u64>,
    reference: RefCell<Consumer<i16>>,
    rate: usize,
}
struct Render {
    shared: Arc<Shared>,
    rx: Consumer<i16>,
    tap: Producer<i16>,
    rate: usize,
    read: u64,
    phase: usize,
    sum: f32,
    samples: usize,
    primed: bool,
    wait: usize,
    attack: usize,
    gain: f32,
    last: f32,
    release: usize,
}

impl Speaker {
    fn create(rate: usize) -> (Self, Render) {
        let (tx, rx) = RingBuffer::new(rate * 6);
        let (tap, reference) = RingBuffer::new(FRAME * 4);
        let shared = Arc::new(Shared::default());
        shared.volume.store(75, Ordering::Relaxed);
        (
            Self {
                shared: shared.clone(),
                rate,
                tx: RefCell::new(tx),
                written: Cell::new(0),
                reference: RefCell::new(reference),
            },
            Render {
                shared,
                rate,
                rx,
                tap,
                read: 0,
                phase: 0,
                sum: 0.,
                samples: 0,
                primed: false,
                wait: 0,
                attack: 0,
                gain: 0.75,
                last: 0.,
                release: 0,
            },
        )
    }
    pub fn start(log: Trace) -> Result<(Self, Stream)> {
        let d = cpal::default_host()
            .default_output_device()
            .context("未找到扬声器")?;
        let s = d.default_output_config()?;
        ensure!(
            s.channels() > 0 && (8000..=384000).contains(&s.sample_rate().0),
            "输出设备参数异常"
        );
        let (p, render) = Self::create(s.sample_rate().0 as usize);
        let cfg = s.config();
        let stream = match s.sample_format() {
            SampleFormat::F32 => render.output::<f32>(&d, &cfg, log)?,
            SampleFormat::I16 => render.output::<i16>(&d, &cfg, log)?,
            SampleFormat::U16 => render.output::<u16>(&d, &cfg, log)?,
            SampleFormat::I32 => render.output::<i32>(&d, &cfg, log)?,
            _ => bail!("不支持该输出格式"),
        };
        stream.play()?;
        Ok((p, stream))
    }
    pub fn volume(&self) -> u8 {
        self.shared.volume.load(Ordering::Relaxed)
    }
    pub fn set_volume(&self, v: u8) {
        self.shared.volume.store(v.min(100), Ordering::Relaxed)
    }
    pub fn failed(&self) -> bool {
        self.shared.failed.load(Ordering::Relaxed)
    }
    pub fn clear(&self) {
        self.shared
            .skip_to
            .store(self.written.get(), Ordering::Release);
        self.duck(false);
    }
    pub fn duck(&self, quiet: bool) {
        self.shared.voice.store(quiet, Ordering::Relaxed)
    }
    pub fn empty(&self) -> bool {
        self.tx.borrow().slots() == self.rate * 6
    }
    /// Post-gain display meter. Reading it never consumes audio samples.
    pub fn take_peak(&self) -> u8 {
        self.shared.peak.swap(0, Ordering::Relaxed)
    }
    pub fn played_ms(&self) -> u64 {
        self.shared.played.load(Ordering::Acquire) * 1000 / self.rate as u64
    }
    pub fn gaps(&self) -> u64 {
        self.shared.gaps.load(Ordering::Relaxed)
    }
    pub fn queued_ms(&self) -> u64 {
        ((self.rate * 6 - self.tx.borrow().slots()) * 1000 / self.rate) as u64
    }
    pub fn echo_reference(&self, enabled: bool) {
        let mut r = self.reference.borrow_mut();
        let n = r.slots();
        if let Ok(c) = r.read_chunk(n) {
            c.commit_all();
        }
        self.shared.reference.store(enabled, Ordering::Release)
    }
    pub fn rendered(&self) -> [i16; FRAME] {
        let mut r = self.reference.borrow_mut();
        let n = r.slots();
        let mut pcm = [0; FRAME];
        if n > FRAME + 160 {
            if let Ok(c) = r.read_chunk(n - FRAME) {
                c.commit_all();
            }
        }
        let count = n.min(FRAME);
        let _ = r.pop_entire_slice(&mut pcm[FRAME - count..]);
        pcm
    }
    pub fn push(&self, samples: &[i16], rate: u32) -> Result<()> {
        ensure!(rate > 0, "无效采样率");
        let n = samples.len() * self.rate / rate as usize;
        let mut tx = self.tx.borrow_mut();
        ensure!(tx.slots() >= n, "播放队列超过 6 秒，已停止以避免积压");
        // Publish each entire packet at once. No partially converted packet
        // can become visible to the hardware callback.
        let data: Vec<_> = (0..n)
            .map(|i| {
                let pos = i * rate as usize;
                let a = pos / self.rate;
                let f = (pos % self.rate) as f32 / self.rate as f32;
                let l = samples[a] as f32;
                let r = samples[(a + 1).min(samples.len() - 1)] as f32;
                (l + (r - l) * f) as i16
            })
            .collect();
        tx.push_entire_slice(&data)
            .map_err(|_| anyhow::anyhow!("音频缓冲已满"))?;
        self.written.set(self.written.get() + n as u64);
        Ok(())
    }
}
impl Render {
    fn output<T: SizedSample + FromSample<f32>>(
        mut self,
        d: &Device,
        cfg: &StreamConfig,
        log: Trace,
    ) -> Result<Stream> {
        let failed = self.shared.clone();
        let channels = cfg.channels as usize;
        Ok(d.build_output_stream(
            cfg,
            move |out: &mut [T], _| self.fill(out, channels),
            move |_| {
                failed.failed.store(true, Ordering::Relaxed);
                log.emit("ERROR", "音频输出中断，请重新连接");
            },
            None,
        )?)
    }
    fn fill<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T], channels: usize) {
        let fade = self.rate * FADE_MS / 1000;
        let skip = self
            .shared
            .skip_to
            .load(Ordering::Acquire)
            .saturating_sub(self.read) as usize;
        if skip > 0 {
            if let Ok(c) = self.rx.read_chunk(skip) {
                c.commit_all();
                self.read += skip as u64;
            }
            self.primed = false;
            self.release = fade;
        }
        let mut left = self.rx.slots();
        if left > 0 && !self.primed {
            self.primed = true;
            self.attack = 0;
            self.wait = if left > self.rate * 80 / 1000 {
                0
            } else {
                self.rate * START_MS / 1000
            };
        }
        let target = self.shared.volume.load(Ordering::Relaxed) as f32 / 100.
            * if self.shared.voice.load(Ordering::Relaxed) {
                0.22
            } else {
                1.
            };
        let step = 1. / (self.rate as f32 * if target < self.gain { 0.012 } else { 0.085 });
        let reference = self.shared.reference.load(Ordering::Acquire);
        let mut played = 0;
        let mut peak = 0f32;
        for chunk in out.chunks_mut(channels) {
            self.gain += (target - self.gain).clamp(-step, step);
            let v = if self.wait > 0 || left == 0 {
                self.wait = self.wait.saturating_sub(1);
                if self.release > 0 {
                    self.release -= 1;
                    self.last * (self.release as f32 / fade as f32)
                } else {
                    0.
                }
            } else {
                let sample = self.rx.pop().unwrap_or(0) as f32 / 32768.;
                played += 1;
                self.attack = (self.attack + 1).min(fade);
                let envelope = self.attack.min(left) as f32 / fade as f32;
                self.last = sample * self.gain * envelope;
                self.release = 0;
                left -= 1;
                if left == 0 {
                    self.primed = false;
                    self.shared.gaps.fetch_add(1, Ordering::Relaxed);
                }
                self.last
            };
            peak = peak.max(v.abs());
            chunk.fill(T::from_sample(v));
            if reference {
                self.sum += v;
                self.samples += 1;
                self.phase += 16000;
                let emit = self.phase >= self.rate;
                while self.phase >= self.rate {
                    self.phase -= self.rate;
                    let _ = self
                        .tap
                        .push((self.sum * 32768. / self.samples as f32) as i16);
                }
                if emit {
                    self.sum = 0.;
                    self.samples = 0;
                }
            }
        }
        // One update per non-silent buffer. No IPC, allocations or locks here.
        if peak > 0. {
            self.shared
                .peak
                .fetch_max((peak * 255.) as u8, Ordering::Relaxed);
        }
        self.read += played;
        self.shared.played.fetch_add(played, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn display_meter_observes_output_and_preserves_playout() {
        let (s, mut render) = Speaker::create(48000);
        s.push(&[16384; 4800], 48000).unwrap();
        let mut out = [0f32; 480];
        render.fill(&mut out, 1);
        assert_eq!(s.take_peak(), 95); // 0.5 * 0.75 at default gain
        assert_eq!(s.take_peak(), 0);
        assert_eq!(s.played_ms(), 10);
        s.set_volume(0);
        render.fill(&mut out, 1);
        s.take_peak();
        render.fill(&mut out, 1);
        assert_eq!(s.take_peak(), 0);
        assert_eq!(s.played_ms(), 30);
    }
    #[test]
    fn jitter_does_not_insert_silence_between_packets() {
        let (s, mut render) = Speaker::create(48000);
        let mut out = vec![];
        for ms in 0..300 {
            if [0, 78, 125, 194].contains(&ms) {
                s.push(&[8000; 1440], 24000).unwrap();
            }
            let mut data = [0f32; 48];
            render.fill(&mut data, 1);
            out.extend(data);
        }
        assert_eq!(s.gaps(), 1);
        assert_eq!(s.played_ms(), 240);
        assert!(out[30 * 48..255 * 48].iter().all(|&v| v > 0.17));
        assert!(out.windows(2).all(|w| (w[0] - w[1]).abs() < 0.002));
    }
    #[test]
    fn interruption_fades_and_drops_only_old_audio() {
        let (s, mut render) = Speaker::create(48000);
        s.push(&[20000; 24000], 24000).unwrap();
        render.fill(&mut [0f32; 480], 1);
        s.clear();
        let mut output = [0f32; 480];
        render.fill(&mut output, 1);
        assert!(output[0] > 0.4 && output[192..].iter().all(|v| *v == 0.));
        assert!(s.empty());
        s.push(&[-5000; 1440], 24000).unwrap();
        render.fill(&mut [0f32; 4800], 1);
        assert_eq!(s.played_ms(), 70);
    }
}
