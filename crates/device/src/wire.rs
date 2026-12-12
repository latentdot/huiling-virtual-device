use super::{frame::*, Profile, Trace};
use anyhow::{anyhow, bail, ensure, Context, Result};
use futures_util::{SinkExt, StreamExt};
use rumqttc::{
    AsyncClient, Event, EventLoop, Incoming, MqttOptions, QoS, TlsConfiguration, Transport,
};
use serde_json::{json, Value};
use std::time::Duration;
use tokio::net::{TcpStream, UdpSocket};
use tokio_tungstenite::{
    connect_async,
    tungstenite::{client::IntoClientRequest, Message},
    MaybeTlsStream, WebSocketStream,
};
use url::Url;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
struct Broker {
    client: AsyncClient,
    events: EventLoop,
    topic: String,
    audio: Option<(UdpSocket, UdpCodec)>,
    buf: Vec<u8>,
}
enum Link {
    Ws(Box<Socket>),
    Mqtt(Box<Broker>),
}
pub enum Packet {
    Control(Value),
    Audio(Vec<u8>),
}
pub struct Wire {
    inner: Link,
    version: u64,
    log: Trace,
}
fn string<'a>(v: &'a Value, k: &str) -> Result<&'a str> {
    v[k].as_str()
        .filter(|s| !s.is_empty())
        .with_context(|| format!("缺少 {k}"))
}
async fn broker(v: &Value) -> Result<Broker> {
    let ep = string(v, "endpoint")?;
    let u = Url::parse(&if ep.contains("://") {
        ep.to_string()
    } else {
        format!("mqtts://{ep}")
    })?;
    ensure!(
        matches!(u.scheme(), "mqtt" | "mqtts" | "ssl" | "tcp"),
        "MQTT 地址无效"
    );
    let plain =
        matches!(u.scheme(), "mqtt" | "tcp") || (!ep.contains("://") && u.port() == Some(1883));
    let mut opts = MqttOptions::new(
        string(v, "client_id")?,
        u.host_str().context("缺少 MQTT 地址")?,
        u.port().unwrap_or(if plain { 1883 } else { 8883 }),
    );
    if !plain {
        opts.set_transport(Transport::tls_with_config(TlsConfiguration::Native));
    }
    opts.set_keep_alive(Duration::from_secs(
        v["keepalive"].as_u64().unwrap_or(240).clamp(5, 65535),
    ));
    if let Some(user) = v["username"].as_str() {
        opts.set_credentials(user, v["password"].as_str().unwrap_or_default());
    }
    let (client, mut events) = AsyncClient::new(opts, 32);
    loop {
        if matches!(
            events
                .poll()
                .await
                .map_err(|_| anyhow!("MQTT 连接或鉴权失败"))?,
            Event::Incoming(Incoming::ConnAck(_))
        ) {
            break;
        }
    }
    if let Some(sub) = v["subscribe_topic"].as_str().filter(|s| !s.is_empty()) {
        ensure!(!sub.contains(['#', '+']), "不允许通配订阅");
        client.subscribe(sub, QoS::AtMostOnce).await?;
    }
    Ok(Broker {
        client,
        events,
        topic: string(v, "publish_topic")?.into(),
        audio: None,
        buf: vec![0; 65536],
    })
}
impl Wire {
    pub async fn connect(p: &Profile, config: &Value, route: &str, log: Trace) -> Result<Self> {
        let (inner, version) = if route == "ws" {
            let ws = &config["websocket"];
            let url = string(ws, "url")?;
            ensure!(
                url.starts_with("ws://") || url.starts_with("wss://"),
                "WebSocket 地址无效"
            );
            let ver = ws["version"].as_u64().unwrap_or(1);
            ensure!((1..=3).contains(&ver), "不支持的 WS 版本");
            let mut r = url
                .into_client_request()
                .map_err(|_| anyhow!("无效 WS 地址"))?;
            let h = r.headers_mut();
            h.insert("Device-Id", p.mac.parse()?);
            h.insert("Client-Id", p.client.parse()?);
            h.insert("Protocol-Version", ver.to_string().parse()?);
            if let Some(token) = ws["token"].as_str().filter(|s| !s.is_empty()) {
                let t = if token.contains(' ') {
                    token.into()
                } else {
                    format!("Bearer {token}")
                };
                h.insert("Authorization", t.parse()?);
            }
            let (socket, _) = connect_async(r).await.map_err(|e| match e {
                tokio_tungstenite::tungstenite::Error::Http(res) => {
                    anyhow!("WS HTTP {}", res.status())
                }
                _ => anyhow!("WS 连接失败，请检查服务地址、网络和证书"),
            })?;
            (Link::Ws(Box::new(socket)), ver)
        } else {
            (Link::Mqtt(Box::new(broker(&config["mqtt"]).await?)), 3)
        };
        log.emit("LINK", format!("{route} v{version} 已连接"));
        let mut wire = Self {
            inner,
            version,
            log,
        };
        wire.send(json!({"type":"hello","version":version,"transport":if route=="ws"{"websocket"}else{"udp"},"features":p.features(),"audio_params":{"format":"opus","sample_rate":16000,"channels":1,"frame_duration":60}})).await?;
        Ok(wire)
    }
    pub async fn configure(&mut self, v: &Value) -> Result<()> {
        match &mut self.inner {
            Link::Ws(_) => ensure!(v["transport"] == "websocket", "WS 握手类型不匹配"),
            Link::Mqtt(m) => {
                ensure!(v["transport"] == "udp", "UDP 握手类型不匹配");
                let udp = &v["udp"];
                let host = string(udp, "server")?;
                let port = u16::try_from(udp["port"].as_u64().context("UDP 端口缺失")?)?;
                let addr = tokio::net::lookup_host((host, port))
                    .await?
                    .next()
                    .context("UDP 地址解析失败")?;
                let s = UdpSocket::bind(if addr.is_ipv4() {
                    "0.0.0.0:0"
                } else {
                    "[::]:0"
                })
                .await?;
                s.connect(addr).await?;
                m.audio = Some((s, UdpCodec::new(udp)?));
                self.log.emit("UDP", "已配置 AES-CTR 音频通道");
            }
        }
        Ok(())
    }
    pub async fn send(&mut self, v: Value) -> Result<()> {
        let s = v.to_string();
        let ty = v["type"].as_str().unwrap_or("unknown");
        match &mut self.inner {
            Link::Ws(ws) => ws
                .send(Message::Text(s.into()))
                .await
                .map_err(|_| anyhow!("WS 发送失败"))?,
            Link::Mqtt(m) => {
                m.client
                    .try_publish(&m.topic, QoS::AtMostOnce, false, s)
                    .map_err(|_| anyhow!("MQTT 队列已满或已关闭"))?;
            }
        }
        self.log.emit(
            "TX",
            format!("{} {}", ty, v["state"].as_str().unwrap_or("")),
        );
        Ok(())
    }
    pub async fn audio(&mut self, ms: u32, data: &[u8]) -> Result<()> {
        match &mut self.inner {
            Link::Ws(ws) => ws
                .send(Message::Binary(ws_encode(self.version, ms, data)?.into()))
                .await
                .map_err(|_| anyhow!("WS 音频发送失败"))?,
            Link::Mqtt(m) => {
                let (s, c) = m.audio.as_mut().context("UDP 尚未就绪")?;
                s.send(&c.seal(ms, data)?).await?;
            }
        };
        Ok(())
    }
    pub async fn next(&mut self) -> Result<Packet> {
        loop {
            let bytes = match &mut self.inner {
                Link::Ws(ws) => match ws
                    .next()
                    .await
                    .context("WS 连接已关闭")?
                    .map_err(|_| anyhow!("WS 读取失败"))?
                {
                    Message::Text(s) => s.as_bytes().to_vec(),
                    Message::Binary(b) => return Ok(Packet::Audio(ws_decode(self.version, &b)?)),
                    Message::Close(frame) => {
                        // Never include the peer's free-form reason in an exported report.
                        if let Some(frame) = frame {
                            bail!("WS 服务端关闭连接（关闭码 {}）", u16::from(frame.code));
                        }
                        bail!("WS 服务端关闭连接（无关闭码）");
                    }
                    _ => continue,
                },
                Link::Mqtt(m) => tokio::select! {
                    event = m.events.poll() => match event.map_err(|_|anyhow!("MQTT 连接中断"))? {
                        Event::Incoming(Incoming::Publish(p)) => p.payload.to_vec(),
                        _ => continue,
                    },
                    packet = async {
                        if let Some((s,c)) = &mut m.audio {
                            let n = s.recv(&mut m.buf).await?;
                            c.open(&m.buf[..n])
                        } else { std::future::pending().await }
                    } => match packet? {
                        Some((body,lost)) => {
                            if lost != 0 { self.log.emit("WARN",format!("UDP 缺少 {lost} 帧")); }
                            return Ok(Packet::Audio(body))
                        },
                        None => continue,
                    }
                },
            };
            ensure!(bytes.len() < 262144, "控制消息过长");
            let v: Value =
                serde_json::from_slice(&bytes).map_err(|_| anyhow!("控制报文 JSON 无效"))?;
            let kind = match v["type"].as_str().unwrap_or("") {
                k @ ("hello" | "stt" | "llm" | "tts" | "mcp" | "system" | "alert" | "custom"
                | "goodbye" | "iot" | "notify") => k,
                _ => "unknown",
            };
            let state = match v["state"].as_str().unwrap_or("") {
                s @ ("start" | "stop" | "sentence_start" | "sentence_end" | "partial") => s,
                _ => "",
            };
            self.log.emit("RX", format!("{kind} {state}"));
            return Ok(Packet::Control(v));
        }
    }
    pub async fn close(&mut self, id: &str) {
        if matches!(self.inner, Link::Mqtt(_)) {
            let _ = self.send(json!({"type":"goodbye","session_id":id})).await;
            if let Link::Mqtt(m) = &mut self.inner {
                let _ = m.client.try_disconnect();
                while let Ok(e) = m.events.poll().await {
                    if matches!(e, Event::Outgoing(rumqttc::Outgoing::Disconnect)) {
                        break;
                    }
                }
            }
        } else if let Link::Ws(ws) = &mut self.inner {
            let _ = ws.close().await;
        }
    }
}
