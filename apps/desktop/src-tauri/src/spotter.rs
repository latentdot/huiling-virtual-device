//! Minimal binding to sherpa-onnx C API v1.12.23. Keep all FFI here.
//! The optional library and models are installed by scripts/prepare-wake.py.
use anyhow::{ensure, Context, Result};
use libloading::Library;
use std::{
    ffi::{c_char, c_void, CStr, CString},
    path::{Path, PathBuf},
    sync::OnceLock,
};

type Str = *const c_char;
type Handle = *const c_void;
type Destroy = unsafe extern "C" fn(Handle);
#[repr(C)]
#[derive(Default)]
struct OnlineModel {
    transducer: [Str; 3],
    paraformer: [Str; 2],
    zipformer: Str,
    tokens: Str,
    threads: i32,
    provider: Str,
    debug: i32,
    model_type: Str,
    unit: Str,
    bpe: Str,
    tokens_buf: Str,
    tokens_size: i32,
    nemo: Str,
    tone: Str,
}
#[repr(C)]
struct Config {
    rate: i32,
    dim: i32,
    model: OnlineModel,
    paths: i32,
    trailing: i32,
    score: f32,
    threshold: f32,
    file: Str,
    keywords: Str,
    length: i32,
}

struct Api {
    create: unsafe extern "C" fn(*const Config) -> Handle,
    stream: unsafe extern "C" fn(Handle) -> Handle,
    accept: unsafe extern "C" fn(Handle, i32, *const f32, i32),
    ready: unsafe extern "C" fn(Handle, Handle) -> i32,
    decode: unsafe extern "C" fn(Handle, Handle),
    result: unsafe extern "C" fn(Handle, Handle) -> Handle,
    free: Destroy,
    destroy_stream: Destroy,
    destroy: Destroy,
    _library: Library,
    _runtime: Library,
}
fn locations() -> Result<(PathBuf, PathBuf)> {
    let exe = std::env::current_exe()?;
    let dir = exe.parent().context("无法定位应用")?;
    #[cfg(test)]
    let dir = dir.parent().unwrap();
    if cfg!(target_os = "macos") && dir.ends_with("MacOS") {
        let contents = dir.parent().context("缺少应用资源")?;
        return Ok((contents.join("Frameworks"), contents.join("Resources/wake")));
    }
    Ok((dir.join("wake"), dir.join("wake")))
}
impl Api {
    fn load(dir: &Path) -> Result<Self> {
        let (lib, ort) = if cfg!(windows) {
            ("sherpa-onnx-c-api.dll", "onnxruntime.dll")
        } else {
            ("libsherpa-onnx-c-api.dylib", "libonnxruntime.1.23.2.dylib")
        };
        // SAFETY: only load the pinned app-relative CPU libraries. The ABI
        // below is version-specific, and the handles outlive all instances.
        unsafe {
            let runtime = Library::new(dir.join(ort))?;
            let library = Library::new(dir.join(lib))?;
            let version =
                library.get::<unsafe extern "C" fn() -> Str>(b"SherpaOnnxGetVersionStr")?;
            let version = CStr::from_ptr(version()).to_str()?;
            ensure!(
                version.trim_start_matches('v') == "1.12.23",
                "唤醒引擎版本不匹配"
            );
            Ok(Self {
                create: *library.get(b"SherpaOnnxCreateKeywordSpotter")?,
                stream: *library.get(b"SherpaOnnxCreateKeywordStream")?,
                accept: *library.get(b"SherpaOnnxOnlineStreamAcceptWaveform")?,
                ready: *library.get(b"SherpaOnnxIsKeywordStreamReady")?,
                decode: *library.get(b"SherpaOnnxDecodeKeywordStream")?,
                result: *library.get(b"SherpaOnnxGetKeywordResult")?,
                free: *library.get(b"SherpaOnnxDestroyKeywordResult")?,
                destroy_stream: *library.get(b"SherpaOnnxDestroyOnlineStream")?,
                destroy: *library.get(b"SherpaOnnxDestroyKeywordSpotter")?,
                _library: library,
                _runtime: runtime,
            })
        }
    }
}
pub struct Spotter {
    api: &'static Api,
    model: Handle,
    stream: Handle,
}
impl Spotter {
    pub fn new(tokens: &str, sensitivity: u8) -> Result<Self> {
        static API: OnceLock<Api> = OnceLock::new();
        let (dir, models) = locations()?;
        let bank = std::fs::read_to_string(models.join("tokens.txt"))
            .context("缺少本地唤醒资源，请保留完整应用或使用按键唤醒")?;
        ensure!(
            tokens.split_whitespace().all(|t| bank
                .lines()
                .any(|line| line.split_whitespace().next() == Some(t))),
            "当前离线模型不支持这个读音，请换用中文唤醒词"
        );
        if API.get().is_none() {
            let _ = API.set(
                Api::load(&dir).context("离线唤醒引擎无法加载，请保留完整应用或使用按键唤醒")?,
            );
        }
        let api = API.get().context("唤醒引擎初始化失败")?;
        let path = |file: &str| -> Result<CString> {
            let p = models.join(file);
            ensure!(p.is_file(), "离线唤醒模型缺失");
            Ok(CString::new(p.to_str().context("唤醒资源路径无效")?)?)
        };
        let (enc, dec, join, vocab) = (
            path("encoder.onnx")?,
            path("decoder.onnx")?,
            path("joiner.onnx")?,
            path("tokens.txt")?,
        );
        let kw = CString::new(format!("{tokens} @wake\n"))?;
        let cfg = Config {
            rate: 16000,
            dim: 80,
            model: OnlineModel {
                transducer: [enc.as_ptr(), dec.as_ptr(), join.as_ptr()],
                tokens: vocab.as_ptr(),
                threads: 1,
                provider: c"cpu".as_ptr(),
                ..Default::default()
            },
            paths: 4,
            trailing: 1,
            score: 1.5,
            threshold: 0.43 - 0.0036 * f32::from(sensitivity.clamp(1, 100)),
            file: std::ptr::null(),
            keywords: kw.as_ptr(),
            length: kw.as_bytes().len() as i32,
        };
        // SAFETY: sherpa copies the config and strings during creation. Every
        // successful allocation is owned by this instance on one device thread.
        unsafe {
            let model = (api.create)(&cfg);
            ensure!(!model.is_null(), "无法初始化离线唤醒模型");
            let stream = (api.stream)(model);
            if stream.is_null() {
                (api.destroy)(model);
                anyhow::bail!("无法启动本地唤醒检测")
            }
            Ok(Self { api, model, stream })
        }
    }
    // The keyword model can be reused. Never carry the standby hit into playback.
    pub fn reset(&mut self) -> Result<()> {
        // SAFETY: create the replacement before releasing the old owned stream.
        unsafe {
            let next = (self.api.stream)(self.model);
            ensure!(!next.is_null(), "无法重置语音唤醒");
            (self.api.destroy_stream)(self.stream);
            self.stream = next;
        }
        Ok(())
    }
    pub fn push(&mut self, samples: &[i16]) -> bool {
        let floats: Vec<_> = samples.iter().map(|v| f32::from(*v) / 32768.).collect();
        // SAFETY: handles stay valid until drop. The first member of the
        // v1.12.23 C result is the keyword C string, valid until free.
        unsafe {
            (self.api.accept)(self.stream, 16000, floats.as_ptr(), floats.len() as i32);
            while (self.api.ready)(self.model, self.stream) > 0 {
                (self.api.decode)(self.model, self.stream);
                let result = (self.api.result)(self.model, self.stream);
                if !result.is_null() {
                    let word = *result.cast::<Str>();
                    let hit = !word.is_null() && *word != 0;
                    (self.api.free)(result);
                    if hit {
                        return true;
                    }
                }
            }
        }
        false
    }
}
impl Drop for Spotter {
    fn drop(&mut self) {
        // SAFETY: exclusively owned, initialized by new(), released once.
        unsafe {
            (self.api.destroy_stream)(self.stream);
            (self.api.destroy)(self.model);
        }
    }
}
