//! Two-stage interruption: duck on a candidate, take the turn on sustained speech.
use earshot::{VoiceActivityDetector, VoiceActivityProfile};
use hvd_device::audio::FRAME;

const BINS: usize = FRAME / 4;

#[derive(Default)]
pub struct Onset(std::collections::VecDeque<hvd_device::audio::Pcm>);
impl Onset {
    pub fn remember(&mut self, pcm: &[i16]) {
        if self.0.len() == 6 {
            self.0.pop_front();
        }
        self.0.push_back(pcm.to_owned());
    }
    pub fn clear(&mut self) {
        self.0.clear()
    }
    pub fn take(
        &mut self,
        mode: hvd_device::ListenMode,
        url: &str,
    ) -> std::collections::VecDeque<hvd_device::audio::Pcm> {
        // Auto withheld the entire onset. The reference Huiling abort also
        // resets ASR. Other realtime servers already received every frame
        // except the one which just confirmed speech: do not double-submit.
        if mode == hvd_device::ListenMode::Realtime
            && url.trim_end_matches('/') != hvd_device::HUILING.trim_end_matches('/')
        {
            let last = self.0.pop_back();
            self.clear();
            last.into_iter().collect()
        } else {
            std::mem::take(&mut self.0)
        }
    }
}
pub struct Barge {
    vad: VoiceActivityDetector,
    recent: [f32; BINS * 5],
    streak: usize,
    hold: usize,
    age: usize,
}
impl Barge {
    pub fn new() -> Self {
        Self {
            vad: VoiceActivityDetector::new(VoiceActivityProfile::AGGRESSIVE),
            recent: [0.; BINS * 5],
            streak: 0,
            hold: 0,
            age: 0,
        }
    }
    pub fn reset(&mut self) {
        self.recent.fill(0.);
        self.streak = 0;
        self.hold = 0;
        self.age = 0;
        self.vad.reset();
    }
    pub fn active(&self) -> bool {
        self.hold > 0
    }
    pub fn confirmed(&self) -> bool {
        self.streak >= 7
    }
    pub fn update(&mut self, mic: &[i16], reference: &[i16; FRAME]) -> bool {
        self.age += 1;
        self.recent.copy_within(BINS.., 0);
        let mut near = [0f32; BINS];
        for (i, slot) in near.iter_mut().enumerate() {
            let a = i * 4;
            self.recent[4 * BINS + i] = reference[a..a + 4].iter().map(|v| f32::from(*v)).sum();
            *slot = mic[a..a + 4].iter().map(|v| f32::from(*v)).sum();
        }
        let energy = near.iter().map(|x| x * x).sum::<f32>();
        // Veto correlated copies over the preceding 240 ms. Use AEC output,
        // never the raw microphone or the presence of server subtitles.
        let echo = energy > 0.
            && self.recent.windows(BINS).any(|window| {
                let (mut dot, mut power) = (0., 0.);
                for (&a, &b) in near.iter().zip(window) {
                    dot += a * b;
                    power += b * b;
                }
                dot * dot > 0.20 * energy * power
            });
        for block in mic.as_chunks::<480>().0 {
            let speech = self.vad.predict_16khz(block).unwrap_or(false);
            let audible = block.iter().map(|v| i64::from(*v).pow(2)).sum::<i64>() > 480 * 260 * 260;
            if self.age > 2 && speech && audible && !echo {
                self.streak += 1;
            } else {
                self.streak = 0;
            }
            self.hold = if self.streak >= 3 {
                7
            } else {
                self.hold.saturating_sub(1)
            };
        }
        self.active()
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn onset_is_bounded_and_belongs_only_to_one_turn() {
        use hvd_device::{ListenMode::*, HUILING, OFFICIAL};
        for (mode, url, count) in [
            (Auto, OFFICIAL, 6),
            (Realtime, HUILING, 6),
            (Realtime, OFFICIAL, 1),
        ] {
            let mut onset = Onset::default();
            for i in 0..10 {
                onset.remember(&[i; FRAME]);
            }
            let frames = onset.take(mode, url);
            assert_eq!(frames.len(), count);
            assert_eq!(frames.back().unwrap()[0], 9);
            assert!(onset.take(mode, url).is_empty());
        }
    }
    #[test]
    fn silence_and_delay_aligned_echo_do_not_duck() {
        let mut gate = Barge::new();
        let mut last = [0; FRAME];
        for (i, block) in hvd_device::audio::tone()
            .as_chunks::<FRAME>()
            .0
            .iter()
            .enumerate()
        {
            let mic = if i < 2 { [0; FRAME] } else { last };
            assert!(!gate.update(&mic, block));
            last = *block;
        }
    }
    #[test]
    #[ignore = "requires synthesized speech in .local"]
    fn distinguish_double_talk_from_playback_through_echo_canceller() {
        use hvd_device::audio::wav;
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.local");
        let far = wav(&dir.join("你好回聆.wav")).unwrap().repeat(5);
        let near = wav(&dir.join("今天天气怎么样.wav")).unwrap();
        const ONSET: usize = FRAME * 20;
        // Two paths at 37 and 79 ms. Both runs feed the same loudspeaker
        // signal and room response to the normal 10 ms AEC processing path.
        for talk in [false, true] {
            let mut aec = crate::echo::Echo::new();
            let mut gate = Barge::new();
            let mut first = None;
            let mut confirmed = false;
            for (n, reference) in far.as_chunks::<FRAME>().0.iter().enumerate() {
                let mut mic = std::array::from_fn::<_, FRAME, _>(|i| {
                    let at = n * FRAME + i;
                    let sample = |src: &[i16], delay| {
                        at.checked_sub(delay)
                            .and_then(|p| src.get(p))
                            .copied()
                            .unwrap_or(0)
                    };
                    let room = sample(&far, 37 * 16) / 3 + sample(&far, 79 * 16) / 8;
                    if talk {
                        room.saturating_add(sample(&near, ONSET))
                    } else {
                        room
                    }
                });
                aec.process(&mut mic, *reference).unwrap();
                if gate.update(&mic, reference) {
                    confirmed |= gate.confirmed();
                    first.get_or_insert((n + 1) * FRAME);
                    assert!(
                        talk && n * FRAME >= ONSET && n * FRAME < ONSET + near.len() + 16000 / 2,
                        "unexpected duck at {} ms",
                        n * 60
                    );
                }
            }
            assert_eq!(first.is_some(), talk);
            assert_eq!(confirmed, talk);
            eprintln!(
                "double talk {talk}, first duck after onset in ms {:?}",
                first.map(|p| (p - ONSET) / 16)
            );
            assert!(!gate.active());
        }
    }
    #[test]
    #[ignore = "requires synthesized speech in .local"]
    fn near_speech_reduces_volume_and_releases() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.local");
        let wav = hvd_device::audio::wav(&dir.join("今天天气怎么样.wav")).unwrap();
        let mut gate = Barge::new();
        let mut first = None;
        for (i, p) in wav.as_chunks::<FRAME>().0.iter().enumerate() {
            if gate.update(p, &[0; FRAME]) {
                first.get_or_insert(i);
            }
        }
        eprintln!("first local duck at {:?} ms", first.map(|i| (i + 1) * 60));
        assert!(first.is_some());
        for _ in 0..5 {
            gate.update(&[0; FRAME], &[0; FRAME]);
        }
        assert!(!gate.active());
    }
}
