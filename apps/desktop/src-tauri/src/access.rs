//! No device enumeration before explicit authorization on macOS. Even a
//! CoreAudio device query may cause TCC to compare the current app signature.
use anyhow::Result;
#[cfg(target_os = "macos")]
pub async fn microphone(explicit: bool) -> Result<bool> {
    use anyhow::{ensure, Context};
    use objc2_av_foundation::{AVAuthorizationStatus as Status, AVCaptureDevice, AVMediaTypeAudio};
    const DENIED: &str =
        "麦克风权限未开启。请前往系统设置 → 隐私与安全性 → 麦克风，允许回聆虚拟设备后点刷新。";
    static PROMPT: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
    let _guard = PROMPT
        .try_lock()
        .context("正在等待麦克风授权，请处理系统弹窗")?;
    // SAFETY: AVMediaTypeAudio is the immutable AVFoundation constant for
    // audio. Querying authorization status does not request permission.
    let audio = unsafe { AVMediaTypeAudio }.context("无法读取系统音频权限")?;
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(audio) };
    if status == Status::Authorized {
        return Ok(true);
    }
    if !explicit {
        return Ok(false);
    }
    ensure!(status == Status::NotDetermined, DENIED);
    let (tx, mut rx) = tokio::sync::mpsc::channel(1);
    {
        let callback = block2::RcBlock::new(move |allowed: objc2::runtime::Bool| {
            let _ = tx.try_send(allowed.as_bool());
        });
        // SAFETY: the callback captures only a Send + Sync sender, and
        // AVFoundation copies the block before dispatch to its completion queue.
        unsafe { AVCaptureDevice::requestAccessForMediaType_completionHandler(audio, &callback) };
    }
    ensure!(rx.recv().await == Some(true), DENIED);
    Ok(true)
}
#[cfg(not(target_os = "macos"))]
pub async fn microphone(_explicit: bool) -> Result<bool> {
    Ok(true)
}

pub async fn authorize() -> Result<()> {
    microphone(true).await.map(|_| ())
}
