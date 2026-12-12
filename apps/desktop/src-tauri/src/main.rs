#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod access;
mod barge;
mod capture;
mod continuous;
mod echo;
mod flow;
mod instance;
mod library;
mod runner;
mod spotter;
mod wake;
use capture::Recorder;
use hvd_device::{HUILING, OFFICIAL};
use runner::{Command, Device};
use serde_json::{json, Value};
use std::sync::Mutex;
use tauri::Manager;
use tauri::State;
use tokio::sync::{mpsc, oneshot};

struct Task {
    online: bool,
    run: u32,
    tx: mpsc::UnboundedSender<Command>,
    cancel: oneshot::Sender<()>,
}
#[derive(Default)]
struct Controller(Mutex<Option<Task>>);

#[tauri::command]
async fn audio_inputs(explicit: bool) -> Result<Option<hvd_device::input::Inputs>, String> {
    if !access::microphone(explicit)
        .await
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    tauri::async_runtime::spawn_blocking(hvd_device::input::inputs)
        .await
        .map_err(|_| "读取音频设备失败")?
        .map(Some)
        .map_err(|_| "无法读取麦克风列表，请刷新或检查系统权限".to_string())
}

#[tauri::command]
fn platforms() -> Value {
    json!({"huiling":HUILING,"official":OFFICIAL})
}

#[derive(serde::Deserialize)]
struct Options {
    url: String,
    check: bool,
    mac: String,
    interrupt: bool,
    record: bool,
    volume: u8,
    run: u32,
}
#[tauri::command]
fn start(
    app: tauri::AppHandle,
    state: State<'_, Controller>,
    options: Options,
) -> Result<(), String> {
    let mut guard = state.0.lock().unwrap();
    let online = !options.check && !options.url.is_empty();
    let profile = if online {
        Some(library::for_connection(&options.url, &options.mac).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let recorder = app.state::<Recorder>().inner().clone();
    if let Some(old) = guard.take() {
        recorder.stop(old.run);
        let _ = old.cancel.send(());
    }
    let (tx, rx) = mpsc::unbounded_channel();
    let (stop, stopped) = oneshot::channel();
    let run = options.run;
    if online && options.record {
        recorder.start(run).map_err(|e| e.to_string())?;
    }
    let handle = Device {
        recorder: recorder.clone(),
        app,
        run: options.run,
    };
    std::thread::Builder::new()
        .name("hvd-device".into())
        .stack_size(8 * 1024 * 1024)
        .spawn(move || {
            let trace = handle.trace();
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| e.to_string())
                .and_then(|rt| {
                    rt.block_on(async {
                        tokio::select! {
                            biased;
                            _ = stopped => Ok(()),
                            r = handle.run(options,profile,rx,trace.clone()) => r.map_err(|e|e.to_string())
                        }
                    })
                });
            if let Err(e) = result {
                trace.emit("ERROR", &e);
                handle.event("error", e);
            }
            {
                let controller=handle.app.state::<Controller>();
                let mut tasks=controller.0.lock().unwrap();
                if tasks.as_ref().is_some_and(|t|t.run==run){tasks.take();}
                handle.recorder.stop(run);
            }
            handle.event("state", "idle");
        })
        .map_err(|e| {recorder.stop(run);e.to_string()})?;
    *guard = Some(Task {
        online,
        run,
        tx,
        cancel: stop,
    });
    Ok(())
}
#[tauri::command]
fn control(
    recorder: State<'_, Recorder>,
    state: State<'_, Controller>,
    run: u32,
    action: String,
    volume: Option<u8>,
    input: Option<String>,
    word: Option<String>,
) {
    let mut g = state.0.lock().unwrap();
    if g.as_ref().is_none_or(|t| t.run != run) {
        return;
    }
    let cmd = match action.as_str() {
        "stop" => {
            if let Some(task) = g.take() {
                recorder.stop(run);
                let _ = task.cancel.send(());
            }
            return;
        }
        "wake" => Command::Wake(input),
        "arm" => Command::Arm(input, word.unwrap_or_default()),
        "disarm" => Command::Disarm,
        "end" => Command::End,
        "interrupt" => Command::Interrupt,
        "down" => Command::Down(input),
        "up" => Command::Up,
        "bound" => Command::Bound,
        "volume" => Command::Volume(volume.unwrap_or(75).min(100)),
        _ => return,
    };
    if let Some(t) = g.as_ref() {
        let _ = t.tx.send(cmd);
    }
}
fn main() {
    let Some(_instance) = instance::claim().expect("无法锁定虚拟设备目录") else {
        return;
    };
    tauri::Builder::default()
        .manage(Controller::default())
        .manage(Recorder::default())
        .invoke_handler(tauri::generate_handler![
            audio_inputs,
            platforms,
            library::library,
            library::random_mac,
            capture::capture,
            capture::recording,
            start,
            control
        ])
        .run(tauri::generate_context!())
        .expect("desktop startup");
}
