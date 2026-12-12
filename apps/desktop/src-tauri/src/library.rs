//! A separate address book and device history. Editing a bookmark must never
//! move a bound client identity to a different server.
use anyhow::{ensure, Context, Result};
use hvd_device::{data_dir, endpoint, Profile, HUILING, OFFICIAL};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

#[derive(Default, Serialize, Deserialize)]
struct Library {
    names: BTreeMap<String, String>,
    // Last selected first. The client UUID stays paired with its MAC.
    devices: BTreeMap<String, Vec<Profile>>,
    last: Option<String>,
}

fn mac(raw: &str) -> Result<String> {
    let s = raw.trim().replace('-', ":").to_ascii_lowercase();
    let valid = s.len() == 17
        && s.split(':').count() == 6
        && s.split(':')
            .all(|v| v.len() == 2 && v.bytes().all(|b| b.is_ascii_hexdigit()));
    ensure!(valid, "请输入六组十六进制数字，例如 02:11:22:33:44:55");
    ensure!(
        u8::from_str_radix(&s[..2], 16)? & 1 == 0 && s != "00:00:00:00:00:00",
        "请使用有效的单播 MAC 地址"
    );
    Ok(s)
}
fn old_name(url: &str) -> String {
    let mut hash = DefaultHasher::new();
    url.hash(&mut hash);
    format!("d{:016x}", hash.finish())
}
impl Library {
    fn read(dir: &Path) -> Result<Self> {
        let file = dir.join("workbench.json");
        if file.try_exists()? {
            return serde_json::from_slice(&fs::read(file)?)
                .context("无法读取地址簿，请检查 workbench.json，原文件已保留");
        }
        let mut book = Self::default();
        // Only import desktop identities. A CLI profile is an independent device.
        for item in fs::read_dir(dir)? {
            let f = item?;
            let key = f.file_name();
            let Some(name) = key.to_str().and_then(|s| s.strip_suffix(".device.json")) else {
                continue;
            };
            if name.len() != 17
                || !name.starts_with('d')
                || !name[1..].bytes().all(|b| b.is_ascii_hexdigit())
            {
                continue;
            }
            let p: Profile = serde_json::from_slice(&fs::read(f.path())?)
                .context("旧设备文件无法读取，请先检查备份")?;
            if name == old_name(&p.endpoint) && endpoint(&p.endpoint)?.as_str() == p.endpoint {
                book.devices.insert(p.endpoint.clone(), vec![p]);
            }
        }
        Ok(book)
    }
    fn store(&self, dir: &Path) -> Result<()> {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(tmp.as_file_mut(), self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join("workbench.json"))?;
        Ok(())
    }
    fn save_name(&mut self, url: &str, name: &str, previous: &str) -> Result<()> {
        let name = name.trim();
        ensure!(![HUILING, OFFICIAL].contains(&url), "预设地址无需保存");
        ensure!(
            !name.is_empty() && name.chars().count() <= 40 && !name.chars().any(char::is_control),
            "请输入 1 至 40 个字符的名称"
        );
        ensure!(
            !["回聆平台", "小智 AI"].contains(&name)
                && !self
                    .names
                    .iter()
                    .any(|(k, v)| k != previous && v.to_lowercase() == name.to_lowercase()),
            "名称已存在，请换一个名称"
        );
        ensure!(
            url == previous || !self.names.contains_key(url),
            "这个地址已保存，可直接选择或编辑"
        );
        if !previous.is_empty() {
            ensure!(
                self.names.remove(previous).is_some(),
                "原地址已变更，请重新选择"
            );
        }
        self.names.insert(url.to_string(), name.into());
        Ok(())
    }
    fn select(&mut self, url: &str, value: &str) -> Result<Profile> {
        let value = mac(value)?;
        let list = self.devices.entry(url.to_string()).or_default();
        let mut p = if let Some(i) = list.iter().position(|p| p.mac.eq_ignore_ascii_case(&value)) {
            list.remove(i)
        } else {
            let mut p = Profile::new(url, false)?;
            p.mac = value;
            p
        };
        ensure!(p.endpoint == url, "设备地址不一致，请重新选择");
        p.legacy = false;
        list.insert(0, p.clone());
        Ok(p)
    }
    fn preview(&self, url: &str) -> Result<Value> {
        let history = self.devices.get(url).map(Vec::as_slice).unwrap_or_default();
        let current = if let Some(p) = history.first() {
            p.mac.clone()
        } else {
            Profile::new(url, false)?.mac
        };
        let recent: Vec<_> = self
            .devices
            .keys()
            .filter(|u| !self.names.contains_key(*u) && ![HUILING, OFFICIAL].contains(&u.as_str()))
            .collect();
        Ok(
            json!({"url":url,"mac":current,"history":history.iter().map(|v|&v.mac).collect::<Vec<_>>(),"names":self.names,"recent":recent}),
        )
    }
}

#[tauri::command]
pub fn random_mac() -> Result<String, String> {
    Profile::new(HUILING, false)
        .map(|p| p.mac)
        .map_err(|e| e.to_string())
}

#[derive(Deserialize)]
pub struct Request {
    action: String,
    #[serde(default)]
    url: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    previous: String,
    #[serde(default)]
    mac: String,
}
fn apply(dir: &Path, r: Request) -> Result<Value> {
    let mut book = Library::read(dir)?;
    let initial = r.action == "init";
    let url = if initial {
        book.last.clone().unwrap_or_else(|| HUILING.to_string())
    } else {
        endpoint(&r.url)?.to_string()
    };
    match r.action.as_str() {
        "init" if !book.devices.contains_key(&url) => {
            let p = Profile::new(&url, false)?;
            book.devices.insert(url.clone(), vec![p]);
        }
        "init" | "preview" => return book.preview(&url),
        "save" => book.save_name(&url, &r.name, &r.previous)?,
        "delete" => {
            ensure!(book.names.remove(&url).is_some(), "未找到该收藏");
        }
        "select" => {
            if !book.devices.contains_key(&url) && !r.previous.is_empty() {
                book.select(&url, &r.previous)?;
            }
            book.select(&url, &r.mac)?;
            book.last = Some(url.clone());
        }
        _ => anyhow::bail!("未知的地址簿操作"),
    }
    book.store(dir)?;
    book.preview(&url)
}
#[tauri::command]
pub fn library(
    state: tauri::State<'_, crate::Controller>,
    request: Request,
) -> Result<Value, String> {
    let _guard = state.0.lock().unwrap();
    (|| apply(&data_dir()?, request))().map_err(|e| e.to_string())
}
pub fn for_connection(raw: &str, expected: &str) -> Result<Profile> {
    let dir = data_dir()?;
    let url = endpoint(raw)?.to_string();
    let mut book = Library::read(&dir)?;
    let p = book.select(&url, expected)?;
    book.last = Some(url);
    book.store(&dir)?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn existing_identity_survives_platform_and_device_switches() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let old = Profile::load(dir, &old_name(HUILING), Some(HUILING), true).unwrap();
        let mut b = Library::read(dir).unwrap();
        assert_eq!(b.preview(HUILING).unwrap()["mac"], old.mac);
        let new = b.select(HUILING, "02-AB-00-33-44-55").unwrap();
        assert_ne!(new.client, old.client);
        assert_ne!(new.client, b.select(OFFICIAL, &new.mac).unwrap().client);
        b.store(dir).unwrap();
        let mut restored = Library::read(dir).unwrap();
        assert_eq!(
            restored.select(HUILING, &old.mac).unwrap().client,
            old.client
        );
        assert_eq!(restored.devices[HUILING].len(), 2);
        assert!(hvd_device::profile_path(dir, &old_name(HUILING))
            .unwrap()
            .exists());
    }
    #[test]
    fn rename_or_delete_does_not_erase_history() {
        let mut b = Library::default();
        let a = "http://localhost:8080/";
        let c = "http://localhost:8090/";
        let p = b.select(a, "02:01:23:45:67:89").unwrap();
        b.save_name(a, "测试", "").unwrap();
        assert!(b.save_name(c, "测试", "").is_err());
        b.save_name(c, "新地址", a).unwrap();
        assert_eq!(b.devices[a][0], p);
        assert!(!b.devices.contains_key(c));
        assert_eq!(b.names.len(), 1);
    }
    #[test]
    fn reject_invalid_special_and_multicast_mac() {
        for bad in [
            "",
            "ff:ff:ff:ff:ff:ff",
            "01:11:22:33:44:55",
            "00:00:00:00:00:00",
            "02:11:22:33:44:5g",
            ":::",
        ] {
            assert!(mac(bad).is_err());
        }
    }
}
