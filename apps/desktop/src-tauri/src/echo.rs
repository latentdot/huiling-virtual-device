use anyhow::{ensure, Result};
use hvd_device::audio::FRAME;
use sonora::{config::EchoCanceller, AudioProcessing, Config, StreamConfig};

pub struct Echo(AudioProcessing);
impl Echo {
    pub fn new() -> Self {
        let cfg = Config {
            echo_canceller: Some(EchoCanceller::default()),
            ..Default::default()
        };
        Self(
            AudioProcessing::builder()
                .config(cfg)
                .capture_config(StreamConfig::new(16000, 1))
                .render_config(StreamConfig::new(16000, 1))
                .build(),
        )
    }
    pub fn process(&mut self, pcm: &mut [i16], render: [i16; FRAME]) -> Result<()> {
        ensure!(pcm.len() == FRAME, "音频帧长度异常");
        let mut tmp = [0; 160];
        for (mic, reference) in pcm
            .as_chunks_mut::<160>()
            .0
            .iter_mut()
            .zip(render.as_chunks::<160>().0)
        {
            self.0.process_render_i16(reference, &mut tmp)?;
            self.0.process_capture_i16(mic, &mut tmp)?;
            mic.copy_from_slice(&tmp);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn voice_without_playback_survives() {
        let mut echo = Echo::new();
        let mut nonzero = 0;
        for mut f in hvd_device::audio::tone()
            .as_chunks::<FRAME>()
            .0
            .iter()
            .map(|s| s.to_vec())
        {
            echo.process(&mut f, [0; FRAME]).unwrap();
            nonzero += f.iter().filter(|v| v.unsigned_abs() > 200).count();
        }
        assert!(nonzero > 2000);
    }
}
