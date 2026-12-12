//! Speaker state is independent from capture. Network TTS stop is not
//! proof that the last sample already reached the output device.
use hvd_device::{audio::Pcm, ListenMode, Signal};

// Only explicit playback/control events may end audio. Recognition is an
// independent stream, with partial and final messages in either order vs TTS.
pub enum Update {
    Playback(Option<Pcm>),
    Caption(String),
    TranscriptDuringPlayback,
    DroppedAfterAbort,
    Volume(u8),
    Bye,
    None,
}
use std::time::{Duration, Instant};

pub struct Flow {
    mode: ListenMode,
    playing: Option<Instant>,
    draining: bool,
    pub waiting: bool,
    interrupted: bool,
    pub frames: u32,
    pub received: Instant,
}
impl Flow {
    pub fn new(mode: ListenMode) -> Self {
        Self {
            mode,
            playing: None,
            draining: false,
            waiting: false,
            interrupted: false,
            frames: 0,
            received: Instant::now(),
        }
    }
    pub fn receive(&mut self, signal: Signal) -> Update {
        match signal {
            Signal::Text(_) | Signal::Partial(_) if self.speaking() => {
                Update::TranscriptDuringPlayback
            }
            Signal::Text(text) => {
                self.waiting = true;
                self.received = Instant::now();
                Update::Caption(text)
            }
            Signal::Partial(text) | Signal::Spoke(text) => Update::Caption(text),
            Signal::Audio(_) if self.interrupted => Update::DroppedAfterAbort,
            Signal::Audio(data) => {
                self.audio();
                self.frames += 1;
                Update::Playback(Some(data))
            }
            Signal::Playing => {
                self.start();
                Update::Playback(None)
            }
            Signal::End => {
                self.stop();
                Update::None
            }
            Signal::Volume(n) => Update::Volume(n),
            Signal::Bye => Update::Bye,
            Signal::Other => Update::None,
        }
    }
    pub fn realtime(&self) -> bool {
        self.mode == ListenMode::Realtime
    }
    pub fn speaking(&self) -> bool {
        self.playing.is_some()
    }
    pub fn capture(&self) -> bool {
        !self.speaking() || self.realtime()
    }
    pub fn start(&mut self) {
        if !self.speaking() {
            self.frames = 0;
        }
        self.playing = Some(Instant::now());
        self.received = Instant::now();
        self.draining = false;
        self.waiting = false;
        self.interrupted = false;
    }
    pub fn audio(&mut self) {
        if !self.speaking() {
            self.start();
        }
        // UDP audio may follow the MQTT stop event. Keep the drain pending.
        self.playing = Some(Instant::now());
        self.received = Instant::now();
    }
    pub fn stop(&mut self) {
        self.draining = self.speaking()
    }
    pub fn drain(&mut self, empty: bool) -> bool {
        if !empty || !self.speaking() {
            return false;
        }
        if self.draining
            || self
                .playing
                .is_some_and(|t| t.elapsed() > Duration::from_secs(12))
        {
            self.playing = None;
            self.draining = false;
            return true;
        }
        false
    }
    pub fn cut(&mut self) {
        self.interrupted = true;
        self.waiting = false;
        self.playing = None;
        self.draining = false;
        self.received = Instant::now();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_rounds_require_playout_not_just_stop() {
        let mut s = Flow::new(ListenMode::Auto);
        for _ in 0..2 {
            assert!(s.capture());
            s.start();
            assert!(!s.capture());
            assert!(!s.drain(true));
            s.stop();
            s.audio();
            assert!(!s.drain(false));
            assert!(!s.capture());
            assert!(s.drain(true));
            assert!(s.capture());
            assert!(!s.drain(true));
        }
    }
    #[test]
    fn recorded_late_transcripts_preserve_every_frame() {
        // Real event times in ms. Recreate only the timing with synthetic PCM.
        // The log sampled frame counters every 16 frames, not every packet.
        let mut flow = Flow::new(ListenMode::Realtime);
        for (start, stt, stop) in [(23830, 23977, 28086), (29163, 29376, 34619)] {
            flow.receive(Signal::Playing);
            let mut submitted = 0;
            let mut received = 0;
            for t in start..stop {
                if t == stt {
                    for event in [
                        Signal::Partial("partial".into()),
                        Signal::Text("final".into()),
                    ] {
                        assert!(matches!(
                            flow.receive(event),
                            Update::TranscriptDuringPlayback
                        ));
                        assert!(flow.speaking() && !flow.waiting && flow.capture());
                    }
                }
                if (t - start) % 60 == 0 {
                    received += 1;
                    if let Update::Playback(Some(_)) = flow.receive(Signal::Audio(vec![123; 1440]))
                    {
                        submitted += 1;
                    }
                }
            }
            assert_eq!(submitted, received);
            assert_eq!(flow.frames, received);
            flow.receive(Signal::End);
            assert!(!flow.drain(false));
            assert!(flow.drain(true));
        }
    }
    #[test]
    fn only_a_real_abort_discards_residual_audio() {
        let mut flow = Flow::new(ListenMode::Realtime);
        flow.receive(Signal::Playing);
        flow.cut();
        assert!(matches!(
            flow.receive(Signal::Audio(vec![0; 1440])),
            Update::DroppedAfterAbort
        ));
        flow.receive(Signal::Playing);
        assert!(matches!(
            flow.receive(Signal::Audio(vec![0; 1440])),
            Update::Playback(Some(_))
        ));
    }
    #[test]
    fn realtime_keeps_capture_even_during_audio() {
        let mut s = Flow::new(ListenMode::Realtime);
        s.start();
        assert!(s.capture());
        s.cut();
        s.stop();
        assert!(s.capture() && s.interrupted && !s.speaking());
        s.start();
        assert!(!s.interrupted);
        s.stop();
        assert!(s.drain(true) && s.capture());
    }
}
