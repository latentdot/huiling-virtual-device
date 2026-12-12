use crate::spotter::Spotter;
use anyhow::{ensure, Context, Result};
use pinyin::{ToPinyin, ToPinyinMulti};
use serde_json::Value;

pub struct Wake {
    pub word: String,
    pub provided: bool,
    spelling: String,
    pub sensitivity: u8,
}
impl Wake {
    pub fn from_ota(ota: &Value) -> Self {
        let cfg = &ota["wake"];
        let word = cfg["name"].as_str().map(str::trim).filter(|v| {
            !v.is_empty() && v.chars().count() <= 50 && !v.chars().any(char::is_control)
        });
        let spelling = cfg["name_py"]
            .as_str()
            .filter(|v| word.is_some() && v.len() <= 400)
            .unwrap_or_default();
        Self {
            word: word.unwrap_or("你好小智").into(),
            provided: word.is_some(),
            spelling: spelling.into(),
            sensitivity: cfg["sensitivity"]
                .as_u64()
                .filter(|n| (1..=100).contains(n))
                .unwrap_or(50) as u8,
        }
    }
    pub fn detector(&self, word: &str) -> Result<Spotter> {
        let same = word == self.word;
        let tokens = pronunciation(word, if same { &self.spelling } else { "" })?;
        Spotter::new(&tokens, if same { self.sensitivity } else { 50 })
    }
}

// Use the platform pronunciation for polyphones. Plain concatenated pinyin
// is segmented using the characters when possible, tones come from the lexicon.
fn pronunciation(word: &str, py: &str) -> Result<String> {
    let chars: Vec<_> = word
        .chars()
        .filter(|c| !c.is_whitespace() && !"，。！？、,.!?".contains(*c))
        .collect();
    ensure!(
        (2..=16).contains(&chars.len()),
        "本地语音唤醒支持 2 至 16 个汉字，建议用 4 至 6 个字"
    );
    let py = py.trim().to_lowercase().replace('ü', "v");
    let mut rest = py.as_str();
    let mut tokens = Vec::new();
    for ch in chars {
        let default = ch
            .to_pinyin()
            .context("本地唤醒目前支持中文，请修改唤醒词或使用按键")?;
        rest = rest.trim_start_matches([' ', '\'', '-', ',']);
        let mut sound = default;
        if !rest.is_empty() {
            let all = ch.to_pinyin_multi().context("无法获取唤醒词拼音")?;
            let mut len = 0;
            for p in all.into_iter() {
                for choice in [p.with_tone_num_end(), p.with_tone(), p.plain()] {
                    if rest.starts_with(choice) && choice.len() > len {
                        sound = p;
                        len = choice.len();
                    }
                }
            }
            ensure!(len > 0, "平台拼音与汉字不符，请检查唤醒词读音或使用按键");
            rest = &rest[len..];
            rest = rest.trim_start_matches(['0', '5']);
        }
        let syllable = sound.with_tone();
        let initial = [
            "zh", "ch", "sh", "b", "p", "m", "f", "d", "t", "n", "l", "g", "k", "h", "j", "q", "x",
            "r", "z", "c", "s", "w", "y",
        ]
        .into_iter()
        .find(|i| syllable.starts_with(i))
        .unwrap_or("");
        if !initial.is_empty() {
            tokens.push(initial)
        }
        tokens.push(&syllable[initial.len()..]);
    }
    ensure!(
        rest.trim().is_empty(),
        "平台拼音长度不匹配，请检查唤醒词读音"
    );
    Ok(tokens.join(" "))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn custom_words() {
        let wake = Wake::from_ota(
            &serde_json::json!({"wake":{"name":"你好回聆","name_py":"ni hao hui ling","sensitivity":77}}),
        );
        assert_eq!(wake.sensitivity, 77);
        assert_eq!(
            pronunciation(&wake.word, &wake.spelling).unwrap(),
            "n ǐ h ǎo h uí l íng"
        );
        assert_eq!(
            pronunciation("你好小智", "ni3 hao3 xiao3 zhi4").unwrap(),
            "n ǐ h ǎo x iǎo zh ì"
        );
        assert!(pronunciation("你好", "ni bad").is_err());
        assert!(pronunciation("a@wake", "").is_err());
    }
    #[test]
    #[ignore = "requires scripts/prepare-wake.py assets and local synthesized WAV fixtures"]
    fn offline_detection() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../.local");
        let w = Wake::from_ota(&Value::Null);
        for word in ["你好小智", "你好回聆"] {
            for file in ["今天天气怎么样", "你好小智", "你好回聆"] {
                let mut detector = w.detector(word).unwrap();
                let mut pcm = vec![0; 8000];
                pcm.extend(hvd_device::audio::wav(&root.join(format!("{file}.wav"))).unwrap());
                pcm.extend(vec![0; 16000]);
                let hit = pcm.chunks(960).any(|f| detector.push(f));
                eprintln!("{word} / {file} = {hit}");
                assert_eq!(hit, word == file);
            }
        }
    }
}
