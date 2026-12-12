use aes::cipher::{KeyIvInit, StreamCipher};
use anyhow::{bail, ensure, Context, Result};
use serde_json::Value;
type Cipher = ctr::Ctr128BE<aes::Aes128>;

pub fn ws_encode(version: u64, ms: u32, opus: &[u8]) -> Result<Vec<u8>> {
    ensure!(!opus.is_empty() && opus.len() <= 65535, "音频长度无效");
    let mut out = vec![];
    match version {
        1 => {}
        2 => {
            out.extend([0, 2, 0, 0, 0, 0, 0, 0]);
            out.extend(ms.to_be_bytes());
            out.extend((opus.len() as u32).to_be_bytes());
        }
        3 => {
            out.extend([0, 0]);
            out.extend((opus.len() as u16).to_be_bytes());
        }
        _ => bail!("WS 帧版本不受支持"),
    }
    out.extend(opus);
    Ok(out)
}
pub fn ws_decode(version: u64, frame: &[u8]) -> Result<Vec<u8>> {
    let n = frame.len();
    let data = match version {
        1 => frame,
        2 if n >= 16
            && frame[..4] == [0, 2, 0, 0]
            && u32::from_be_bytes(frame[12..16].try_into()?) as usize == n - 16 =>
        {
            &frame[16..]
        }
        3 if n >= 4
            && frame[0] == 0
            && u16::from_be_bytes([frame[2], frame[3]]) as usize == n - 4 =>
        {
            &frame[4..]
        }
        _ => bail!("WS 音频包头或长度错误"),
    };
    ensure!(!data.is_empty() && data.len() <= 65535, "音频长度无效");
    Ok(data.to_vec())
}
pub struct UdpCodec {
    key: [u8; 16],
    nonce: [u8; 16],
    sent: u32,
    seen: u32,
}
impl UdpCodec {
    pub fn new(udp: &Value) -> Result<Self> {
        let param = |name: &str| -> Result<[u8; 16]> {
            let mut b = [0; 16];
            hex::decode_to_slice(udp[name].as_str().context("缺少 UDP 参数")?, &mut b)
                .map_err(|_| anyhow::anyhow!("UDP 参数长度或编码无效"))?;
            Ok(b)
        };
        Ok(Self {
            key: param("key")?,
            nonce: param("nonce")?,
            sent: 0,
            seen: 0,
        })
    }
    fn transform(&self, header: &[u8], bytes: &mut [u8]) -> Result<()> {
        Cipher::new_from_slices(&self.key, header)
            .map_err(|_| anyhow::anyhow!("UDP IV 长度无效"))?
            .apply_keystream(bytes);
        Ok(())
    }
    pub fn seal(&mut self, ms: u32, opus: &[u8]) -> Result<Vec<u8>> {
        ensure!(!opus.is_empty() && opus.len() < 65500, "UDP 音频长度无效");
        self.sent = self.sent.checked_add(1).context("需重建 UDP 通道")?;
        let mut hdr = self.nonce;
        hdr[2..4].copy_from_slice(&(opus.len() as u16).to_be_bytes());
        hdr[8..12].copy_from_slice(&ms.to_be_bytes());
        hdr[12..16].copy_from_slice(&self.sent.to_be_bytes());
        let mut pkt = hdr.to_vec();
        pkt.extend(opus);
        self.transform(&hdr, &mut pkt[16..])?;
        Ok(pkt)
    }
    pub fn open(&mut self, pkt: &[u8]) -> Result<Option<(Vec<u8>, u32)>> {
        ensure!(
            pkt.len() > 16
                && pkt[0] == 1
                && u16::from_be_bytes([pkt[2], pkt[3]]) as usize == pkt.len() - 16,
            "UDP 头或长度异常"
        );
        let seq = u32::from_be_bytes(pkt[12..16].try_into()?);
        if seq <= self.seen {
            return Ok(None);
        }
        let lost = seq - self.seen - 1;
        let mut body = pkt[16..].to_vec();
        self.transform(&pkt[..16], &mut body)?;
        self.seen = seq;
        Ok(Some((body, lost)))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        for v in 1..=3 {
            let f = ws_encode(v, 800, &[7, 4]).unwrap();
            assert_eq!(ws_decode(v, &f).unwrap(), [7, 4]);
            if v > 1 {
                assert!(ws_decode(v, &f[1..]).is_err());
            }
        }
    }
    #[test]
    fn datagrams() {
        let mut codec=UdpCodec::new(&serde_json::json!({"key":"000102030405060708090a0b0c0d0e0f","nonce":"01000000000000010000000000000000"})).unwrap();
        let f = codec.seal(20, b"hello").unwrap();
        assert_eq!(&f[..4], &[1, 0, 0, 5]);
        assert_ne!(&f[16..], b"hello");
        assert_eq!(codec.open(&f).unwrap().unwrap().0, b"hello");
        assert!(codec.open(&f).unwrap().is_none());
        assert!(codec.open(&f[..16]).is_err());
    }
}
