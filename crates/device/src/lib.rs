pub mod audio;
mod frame;
pub mod input;
mod listen;
mod playout;
pub use listen::ListenMode;
mod ota;
mod wire;
pub use ota::*;
use serde::{Deserialize, Serialize};
use std::{sync::Arc, time::Instant};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Event {
    pub ms: u64,
    pub module: String,
    pub detail: String,
}
#[derive(Clone)]
pub struct Trace {
    start: Instant,
    output: Arc<dyn Fn(Event) + Send + Sync>,
}
impl Trace {
    pub fn new(f: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self {
            start: Instant::now(),
            output: Arc::new(f),
        }
    }
    pub fn elapsed_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
    pub fn emit(&self, module: &str, detail: impl Into<String>) {
        (self.output)(Event {
            ms: self.elapsed_ms(),
            module: module.into(),
            detail: detail.into(),
        })
    }
}

mod session;
pub use session::*;
pub mod lab;
