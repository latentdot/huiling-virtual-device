use anyhow::Result;
use clap::Parser;
use hvd_device::*;
use serde_json::json;
use std::{
    fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Parser)]
#[command(
    about = "Huiling Virtual Device · probe OTA, doctor handshake, test audio, report previous run, lab local echo"
)]
struct Args {
    #[arg(value_parser=["probe","doctor","test","report","lab"])]
    action: String,
    #[arg(long, default_value = "demo")]
    profile: String,
    #[arg(long)]
    ota: Option<String>,
    #[arg(long)]
    legacy: bool,
    #[arg(long,default_value="auto",value_parser=["auto","ws","mqtt"])]
    transport: String,
    /// Listen mode for test (manual or realtime). Defaults to the platform preset.
    #[arg(long)]
    listen: Option<ListenMode>,
    #[arg(long)]
    json: bool,
    #[arg(long)]
    audio: Option<PathBuf>,
    #[arg(long)]
    sample: Option<String>,
    #[arg(long)]
    dir: Option<PathBuf>,
    #[arg(long, default_value_t = 19520)]
    port: u16,
    #[arg(long)]
    activation: bool,
    #[arg(long)]
    last: bool,
    #[arg(long,value_parser=["json"])]
    format: Option<String>,
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    let args = Args::parse();
    match run(&args).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            println!("{}", json!({"ok":false,"error":e.to_string()}));
            std::process::ExitCode::FAILURE
        }
    }
}
async fn run(a: &Args) -> Result<()> {
    if a.action == "lab" {
        println!(
            "Local echo OTA  {}",
            lab::start(a.port, a.activation).await?
        );
        tokio::signal::ctrl_c().await?;
        return Ok(());
    }
    let dir = match &a.dir {
        Some(d) => {
            fs::create_dir_all(d)?;
            d.clone()
        }
        None => data_dir()?,
    };
    let report = dir.join("last.json");
    if a.action == "report" {
        println!("{}", fs::read_to_string(report)?);
        return Ok(());
    }
    let mut events = vec![];
    let log = Arc::new(Mutex::new(Vec::new()));
    let out = log.clone();
    let quiet = a.json;
    let trace = Trace::new(move |e| {
        if !quiet {
            eprintln!("{:>6} {:<6} {}", e.ms, e.module, e.detail)
        }
        out.lock().unwrap().push(e)
    });
    let mut p = Profile::load(&dir, &a.profile, a.ota.as_deref(), a.legacy)?;
    if a.legacy {
        p.legacy = true;
    }
    let result = execute(a, &p, &trace).await;

    let mut res = result.unwrap_or_else(|e| json!({"ok":false,"error":e.to_string()}));
    events.append(&mut log.lock().unwrap());
    res["events"] = json!(events);
    res["action"] = json!(a.action);
    res["version"] = json!(env!("CARGO_PKG_VERSION"));
    let text = serde_json::to_string_pretty(&res)?;
    fs::write(report, &text)?;
    if res["ok"] != true {
        println!("{text}");
        std::process::exit(2)
    }
    println!("{text}");
    Ok(())
}

async fn execute(a: &Args, p: &Profile, trace: &Trace) -> Result<serde_json::Value> {
    let cfg = p.query(false, trace).await?;
    if a.action == "probe" || pending(&cfg) {
        return Ok(
            json!({"ok":a.action=="probe","binding_required":pending(&cfg),"route":route(&cfg,p.legacy,&a.transport).ok()}),
        );
    }
    let mut s = Session::open(p, &cfg, &a.transport, trace.clone()).await?;
    if a.action == "test" {
        let samples = match (&a.audio, a.sample.as_deref()) {
            (Some(path), None) => audio::wav(path)?,
            (None, Some("tone")) => audio::tone(),
            _ => anyhow::bail!("请指定 --audio 语音.wav 或 --sample tone"),
        };
        let result = tokio::time::timeout(
            Duration::from_secs(30 + samples.len() as u64 / 8000),
            s.test_with_mode(&samples, ListenMode::resolve(&p.endpoint, a.listen)),
        )
        .await;
        s.close().await;
        return Ok(match result {
            Ok(Ok(())) => json!({"ok":true,"audio":s.stats}),
            Ok(Err(e)) => json!({"ok":false,"audio":s.stats,"error":e.to_string()}),
            Err(_) => json!({"ok":false,"audio":s.stats,"error":"未在期限内完成音频往返"}),
        });
    }
    s.close().await;
    Ok(json!({"ok":true,"handshake":true}))
}
