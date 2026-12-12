use crate::HUILING;
use serde::{Deserialize, Serialize};

/// The wire value is independent of firmware version and transport.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ListenMode {
    Auto,
    Manual,
    Realtime,
}

impl ListenMode {
    /// Optional extension for platforms which explicitly negotiate continuous
    /// listening. A model ID, transport or AEC flag cannot encode this choice.
    pub fn advertised(message: &serde_json::Value) -> Option<Self> {
        match message.pointer("/dialogue/listen_mode")?.as_str()? {
            "auto" => Some(Self::Auto),
            "realtime" => Some(Self::Realtime),
            _ => None,
        }
    }
    pub fn resolve(endpoint: &str, requested: Option<Self>) -> Self {
        requested.unwrap_or_else(|| {
            if endpoint.trim_end_matches('/') == HUILING.trim_end_matches('/') {
                Self::Realtime
            } else {
                Self::Manual
            }
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Manual => "manual",
            Self::Realtime => "realtime",
        }
    }
}

impl std::str::FromStr for ListenMode {
    type Err = &'static str;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "manual" => Ok(Self::Manual),
            "realtime" => Ok(Self::Realtime),
            _ => Err("监听模式仅支持 manual 或 realtime"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn platform_default_and_explicit_override() {
        use ListenMode::*;
        for url in [HUILING, HUILING.trim_end_matches('/')] {
            assert_eq!(ListenMode::resolve(url, None), Realtime);
            assert_eq!(ListenMode::resolve(url, Some(Manual)), Manual);
        }
        for url in [
            crate::OFFICIAL,
            "http://127.0.0.1:19520/",
            "https://ota.huilingaiot.com.example.org/xiaozhi/ota/",
        ] {
            assert_eq!(ListenMode::resolve(url, None), Manual);
            assert_eq!(ListenMode::resolve(url, Some(Realtime)), Realtime);
        }
    }
}
