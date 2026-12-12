use super::Trace;
use anyhow::{anyhow, bail, ensure, Context, Result};
use reqwest::{Client, Response};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::Duration,
};
use url::Url;
use uuid::Uuid;

pub const HUILING: &str = "https://ota.huilingaiot.com/xiaozhi/ota/";
pub const OFFICIAL: &str = "https://api.tenclass.net/xiaozhi/ota/";
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Profile {
    pub endpoint: String,
    pub mac: String,
    pub client: String,
    pub legacy: bool,
}

pub fn data_dir() -> Result<PathBuf> {
    let root = dirs::data_local_dir()
        .context("找不到应用目录")?
        .join("HuilingVirtualDevice");
    fs::create_dir_all(&root)?;
    Ok(root)
}
pub fn profile_path(dir: &Path, name: &str) -> Result<PathBuf> {
    ensure!(
        !name.is_empty()
            && name.len() <= 64
            && name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c)),
        "配置名仅允许英文、数字、下划线及连字符"
    );
    Ok(dir.join(format!("{name}.device.json")))
}
pub fn endpoint(raw: &str) -> Result<Url> {
    let u = Url::parse(raw.trim()).map_err(|_| anyhow!("请填写完整 OTA 地址"))?;
    ensure!(
        matches!(u.scheme(), "http" | "https")
            && u.host().is_some()
            && u.username().is_empty()
            && u.password().is_none()
            && u.fragment().is_none()
            && u.query().is_none(),
        "OTA 仅支持无凭据、无查询参数的 HTTP(S) 地址"
    );
    Ok(u)
}
impl Profile {
    pub fn new(raw: &str, legacy: bool) -> Result<Self> {
        let u = endpoint(raw)?;
        let id = Uuid::new_v4();
        let mac = format!(
            "02:{}",
            id.as_bytes()[1..6]
                .iter()
                .map(|v| format!("{v:02x}"))
                .collect::<Vec<_>>()
                .join(":")
        );
        Ok(Self {
            endpoint: u.to_string(),
            mac,
            client: Uuid::new_v4().to_string(),
            legacy,
        })
    }
    pub fn load(dir: &Path, name: &str, raw: Option<&str>, legacy: bool) -> Result<Self> {
        let path = profile_path(dir, name)?;
        if path.try_exists()? {
            let mut p: Self = serde_json::from_slice(&fs::read(path)?)?;
            endpoint(&p.endpoint)?;
            if let Some(u) = raw {
                ensure!(
                    endpoint(u)?.as_str() == p.endpoint,
                    "此设备已关联其他平台，请更换配置名"
                );
                p.legacy = legacy;
            }
            return Ok(p);
        }
        let p = Self::new(raw.context("首次使用需指定 --ota")?, legacy)?;
        use std::io::Write;
        let mut out = fs::File::create_new(path)?;
        out.write_all(&serde_json::to_vec(&p)?)?;
        Ok(p)
    }
    pub fn version(&self) -> &str {
        if self.legacy {
            "1.9.6.1"
        } else {
            "2.6.0"
        }
    }
    pub fn features(&self) -> Value {
        if self.legacy {
            json!({})
        } else {
            json!({"mcp":true,"mcp_20260728":false,"aec":false,"udp_probe":false,"glyph_push":false})
        }
    }
    pub fn request(&self) -> Value {
        let mut v = json!({"version":2,"language":"zh-CN","flash_size":16777216,"minimum_free_heap_size":131072,"mac_address":self.mac,"uuid":self.client,"chip_model_name":"esp32s3","chip_info":{"model":9,"cores":2,"revision":0,"features":18},
 "application":{"name":"hvd-virtual","version":self.version()},
 "partition_table":[],"ota":{"label":"ota_0"},"display":{"width":240,"height":240,"monochrome":false},
 "board":{"name":"hvd-virtual","type":"hvd-virtual","mac":self.mac}});
        if !self.legacy {
            v["protocol"] = json!({"features":self.features()})
        }
        v
    }
    pub async fn query(&self, activate: bool, log: &Trace) -> Result<Value> {
        let mut url = endpoint(&self.endpoint)?;
        if activate {
            url.path_segments_mut()
                .map_err(|_| anyhow!("激活路径无效"))?
                .pop_if_empty()
                .push("activate");
        }
        let tag = if activate { "ACT" } else { "OTA" };
        log.emit(
            tag,
            if activate {
                "检查激活状态"
            } else {
                "请求设备配置"
            },
        );
        let body = if activate { json!({}) } else { self.request() };
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .timeout(Duration::from_secs(12))
            .build()?;
        let response = client
            .post(url)
            .header("Activation-Version", "1")
            .header("Client-Id", &self.client)
            .header("Device-Id", &self.mac)
            .header("Accept-Language", "zh-CN")
            .header("User-Agent", format!("hvd-virtual/{}", self.version()))
            .json(&body)
            .send()
            .await
            .map_err(|e| e.without_url())?;
        let status = response.status().as_u16();
        log.emit(tag, format!("HTTP {status}"));
        if activate && (status == 200 || status == 202) {
            return Ok(json!(status == 200));
        }
        ensure!(
            status == 200,
            "{tag} HTTP {status}，请检查地址和平台准入条件"
        );
        let v = read_json(response).await?;
        ensure!(
            v.is_object() && v.get("error").is_none_or(|e| e.is_null()),
            "OTA 未返回有效设备配置"
        );
        log.emit(
            tag,
            format!(
                "WS={} MQTT={} 绑定码={} challenge={} 固件信息={}",
                v["websocket"].is_object(),
                v["mqtt"].is_object(),
                code(&v).is_some(),
                v["activation"]["challenge"].is_string(),
                v["firmware"].is_object()
            ),
        );
        Ok(v)
    }
}
async fn read_json(mut r: Response) -> Result<Value> {
    let mut bytes = vec![];
    while let Some(chunk) = r.chunk().await.map_err(|e| e.without_url())? {
        ensure!(bytes.len() + chunk.len() <= 262144, "OTA 响应超过 256 KiB");
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| anyhow!("OTA 返回非 JSON，请检查地址"))
}
pub fn code(v: &Value) -> Option<&str> {
    v["activation"]["code"].as_str().filter(|s| !s.is_empty())
}
pub fn pending(v: &Value) -> bool {
    code(v).is_some() || v["activation"]["challenge"].is_string()
}
pub fn route(v: &Value, legacy: bool, choice: &str) -> Result<&'static str> {
    let ws = v["websocket"].is_object();
    let mqtt = v["mqtt"].is_object();
    match choice {
        "ws" if ws => Ok("ws"),
        "mqtt" if mqtt => Ok("mqtt"),
        "auto" if mqtt && (!legacy || !ws) => Ok("mqtt"),
        "auto" if ws => Ok("ws"),
        _ => bail!("OTA 未提供所需通道"),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn routing() {
        let both = json!({"mqtt":{},"websocket":{}});
        assert_eq!(route(&both, false, "auto").unwrap(), "mqtt");
        assert_eq!(route(&both, true, "auto").unwrap(), "ws");
        assert!(route(&json!({"mqtt":{}}), false, "ws").is_err());
    }
    #[test]
    fn identity() {
        let id = Profile::new(OFFICIAL, false).unwrap();
        assert_eq!(id.mac.len(), 17);
        assert_eq!(id.request()["uuid"], id.client);
        assert_ne!(id.mac, Profile::new(OFFICIAL, false).unwrap().mac);
        assert!(endpoint("http://user:key@host").is_err());
        assert!(profile_path(Path::new("."), "../foo").is_err());
        assert_eq!(
            code(&json!({"activation":{"code":"012345"}})),
            Some("012345")
        );
    }
}

#[cfg(test)]
mod persistence {
    use super::*;
    #[test]
    fn preserves_identity_but_rejects_switching_servers() -> Result<()> {
        let root = std::env::temp_dir().join(Uuid::new_v4().to_string());
        fs::create_dir(&root)?;
        let p = Profile::load(&root, "check", Some(OFFICIAL), false)?;
        assert_eq!(p, Profile::load(&root, "check", None, false)?);
        assert!(Profile::load(&root, "check", Some(HUILING), false).is_err());
        fs::remove_file(profile_path(&root, "check")?)?;
        fs::remove_dir(root)?;
        Ok(())
    }
    #[test]
    fn reject_untrusted_profile_fields() {
        for s in [
            "file:///some-path",
            "https://example.test/?token=key",
            "ftp://example.test",
            "https://example.test/#abc",
        ] {
            assert!(endpoint(s).is_err())
        }
    }
}
