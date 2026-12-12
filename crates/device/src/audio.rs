pub use crate::playout::Speaker;
use anyhow::{ensure, Result};
use std::path::Path;
pub const FRAME: usize = 960;
pub type Pcm = Vec<i16>;
pub fn wav(path: &Path) -> Result<Pcm> {
    let mut r = hound::WavReader::open(path)?;
    let s = r.spec();
    ensure!(
        s.channels == 1
            && s.bits_per_sample == 16
            && s.sample_rate == 16000
            && r.duration() <= 16000 * 60
            && r.duration() > 0,
        "请选择 16kHz 单声道 16 位 PCM WAV，时长不超过 60 秒"
    );
    Ok(r.samples().collect::<Result<_, _>>()?)
}
pub fn tone() -> Pcm {
    (0..19200)
        .map(|i| {
            let t = i as f32 / 16000.;
            (8000.
                * (std::f32::consts::TAU * (330. + 80. * t) * t).sin()
                * (std::f32::consts::PI * t / 1.2).sin()) as i16
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn opus_round_trip() {
        let mut enc =
            opus::Encoder::new(16000, opus::Channels::Mono, opus::Application::Voip).unwrap();
        let mut dec = opus::Decoder::new(16000, opus::Channels::Mono).unwrap();
        let mut pcm = [0i16; FRAME];
        let mut energy = 0i64;
        for frame in tone().as_chunks::<FRAME>().0 {
            let pkt = enc.encode_vec(frame, 1500).unwrap();
            assert_eq!(dec.decode(&pkt, &mut pcm, false).unwrap(), FRAME);
            energy += pcm.iter().map(|v| i64::from(v.unsigned_abs())).sum::<i64>();
        }
        assert!(energy > 1000000);
    }
}
