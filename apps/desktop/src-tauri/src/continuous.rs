use crate::{
    echo::Echo,
    flow::{Flow, Update},
    runner::{Command, Connection, Device},
    spotter::Spotter,
    wake::Wake,
};
use anyhow::{ensure, Context, Result};
use hvd_device::{
    audio::{Pcm, Speaker},
    input::Microphone,
    ListenMode, Trace, HUILING,
};
use serde_json::json;
use std::time::{Duration, Instant};
use tokio::{
    sync::mpsc::UnboundedReceiver,
    time::{interval, timeout, MissedTickBehavior},
};

type Controls = UnboundedReceiver<Command>;
struct Armed {
    detector: Spotter,
    input: Option<String>,
    word: String,
}
struct Dialogue<'a> {
    device: &'a Device,
    link: Connection,
    interrupt: bool,
    out: Speaker,
    log: Trace,
}

fn choose(
    hello: Option<ListenMode>,
    ota: Option<ListenMode>,
    url: &str,
) -> (ListenMode, &'static str) {
    if let Some(mode) = hello {
        return (mode, "握手下发");
    }
    if let Some(mode) = ota {
        return (mode, "OTA 下发");
    }
    if url.trim_end_matches('/') == HUILING.trim_end_matches('/') {
        (ListenMode::Realtime, "回聆兼容")
    } else {
        (ListenMode::Auto, "默认兼容")
    }
}

impl Device {
    pub async fn continuous(
        &self,
        link: Connection,
        interrupt: bool,
        mut rx: Controls,
        out: Speaker,
        log: Trace,
    ) -> Result<()> {
        let call = Dialogue {
            device: self,
            link,
            interrupt,
            out,
            log,
        };
        let wake = Wake::from_ota(&call.link.cfg);
        self.event(
            "wake",
            json!({"word":wake.word,"provided":wake.provided,"sensitivity":wake.sensitivity}),
        );
        let mut armed: Option<Armed> = None;
        loop {
            let (input, voice) = call.standby(&mut rx, &wake, &mut armed).await?;
            let word = armed.as_ref().filter(|_| voice).map(|a| a.word.clone());
            self.event("state", "waking");
            self.event("notice", "");
            self.event("text", "");
            call.log.emit(
                "WAKE",
                if voice {
                    "语音唤醒"
                } else {
                    "按键唤醒"
                },
            );
            let result = call
                .run(
                    &mut rx,
                    input.as_deref(),
                    word.as_deref(),
                    armed.as_mut().map(|a| &mut a.detector),
                )
                .await;
            call.out.clear();
            call.out.echo_reference(false);
            if let Err(e) = result {
                // Error recovery must not auto-reopen a failed microphone.
                armed = None;
                self.notice(
                    &call.log,
                    &format!("{e}。已退出对话，可重新唤醒或检查连接设置。"),
                );
            }
            if let Some(a) = armed.as_mut() {
                self.event("state", "arming");
                // Never carry recognition state (or wake-word samples) across sessions.
                match wake.detector(&a.word) {
                    Ok(detector) => a.detector = detector,
                    Err(e) => {
                        armed = None;
                        self.notice(&call.log, &e.to_string());
                    }
                }
            }
        }
    }
}
impl Dialogue<'_> {
    fn mode(&self, hello: Option<ListenMode>) -> ListenMode {
        let (mode, source) = choose(
            hello,
            ListenMode::advertised(&self.link.cfg),
            &self.link.profile.endpoint,
        );
        self.device
            .event("dialogue", json!({"mode":mode,"source":source}));
        self.log
            .emit("MODE", format!("{source} · {}", mode.as_str()));
        mode
    }
    async fn send(&self, s: &mut hvd_device::Session, pcm: &[i16]) -> Result<()> {
        timeout(Duration::from_secs(3), s.transmit(pcm))
            .await
            .context("音频发送超时")??;
        self.device
            .recorder
            .audio(self.device.run, self.log.elapsed_ms(), true, 16000, pcm);
        Ok(())
    }
    async fn open(&self, input: Option<&str>) -> Result<Microphone> {
        ensure!(
            crate::access::microphone(false).await?,
            "麦克风权限有变化，请点刷新确认"
        );
        let m = Microphone::open(input, &self.log)?;
        self.device.event("source", &m.name);
        Ok(m)
    }
    async fn standby(
        &self,
        rx: &mut Controls,
        wake: &Wake,
        armed: &mut Option<Armed>,
    ) -> Result<(Option<String>, bool)> {
        self.mode(None);
        let mut mic = None;
        loop {
            if let Some(a) = armed.as_ref() {
                if mic.is_none() {
                    match self.open(a.input.as_deref()).await {
                        Ok(m) => {
                            mic = Some(m);
                            self.device.event("state", "armed");
                            self.log.emit("WAKE", "待机 · 仅本地检测");
                        }
                        Err(e) => {
                            *armed = None;
                            self.device.notice(&self.log, &e.to_string());
                            continue;
                        }
                    }
                }
            } else {
                mic = None;
                self.device.event("state", "standby");
            }
            let cmd = tokio::select! {
                biased;
                c=rx.recv()=>c.context("控制通道关闭")?,
                sample=timeout(Duration::from_secs(3),frame(&mut mic)), if mic.is_some()=>{
                    let Ok(Some(pcm))=sample else{
                        *armed=None;
                        self.device.notice(&self.log,"本地收音中断，语音唤醒已关闭，请检查输入设备。");
                        continue
                    };
                    if let Some(a)=armed.as_mut(){
                        if a.detector.push(&pcm){return Ok((a.input.clone(),true))}
                    }
                    continue
                }
            };
            match cmd {
                Command::Wake(input) => return Ok((input, false)),
                Command::Arm(input, word) if armed.is_none() => {
                    self.device.event("notice", "");
                    self.device.event("state", "arming");
                    match crate::access::authorize()
                        .await
                        .and_then(|_| wake.detector(word.trim()))
                    {
                        Ok(detector) => {
                            *armed = Some(Armed {
                                detector,
                                input,
                                word: word.trim().into(),
                            })
                        }
                        Err(e) => self.device.notice(&self.log, &e.to_string()),
                    }
                }
                Command::Disarm | Command::End => {
                    *armed = None;
                    self.device.event("notice", "");
                }
                Command::Volume(v) => self.out.set_volume(v),
                _ => {}
            }
        }
    }
    async fn run(
        &self,
        rx: &mut Controls,
        input: Option<&str>,
        word: Option<&str>,
        mut keyword: Option<&mut Spotter>,
    ) -> Result<()> {
        if word.is_none() {
            crate::access::authorize().await?;
        }
        let (mut s, route) = {
            let pending = self.link.open(&self.log);
            tokio::pin!(pending);
            loop {
                tokio::select! {
                    biased;
                    c=rx.recv()=>match c.context("控制通道关闭")?{
                        Command::End=>return Ok(()),
                        Command::Volume(v)=>self.out.set_volume(v),
                        _=>{}
                    },
                    result=&mut pending=>break result?
                }
            }
        };
        self.device.event("route", route);
        s.set_volume(self.out.volume());
        self.log.emit(
            "BARGE",
            if self.interrupt {
                "实时打断已开启"
            } else if keyword.is_some() {
                "唤醒词或按键打断"
            } else {
                "仅按键打断"
            },
        );
        let mode = self.mode(s.dialogue);
        let mut flow = Flow::new(mode);
        self.out.take_peak();
        let mut baseline = self.out.played_ms();
        let mut gap_base = self.out.gaps();
        let mut barge = crate::barge::Barge::new();
        let mut peak_queue = 0;
        let monitoring = self.interrupt || keyword.is_some();
        let mut preroll = crate::barge::Onset::default();
        let mut echo = (flow.realtime() || monitoring).then(Echo::new);
        self.out.echo_reference(echo.is_some());
        let mut mic = Some(self.open(input).await?);
        s.wake(word, mode).await?;
        self.device.event("state", "listening");
        let mut last_frame = Instant::now();
        let mut peak = 0;
        let mut count = 0usize;
        let mut display = Instant::now();
        let mut clock = interval(Duration::from_millis(35));
        clock.set_missed_tick_behavior(MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                cmd=rx.recv()=>match cmd.context("控制通道关闭")?{
                    Command::End=>{
                        drop(mic);
                        self.out.clear();
                        let _=timeout(Duration::from_millis(500),s.abort()).await;
                        s.close().await;
                        self.log.emit("DEVICE","结束对话 · 麦克风上行已停止");
                        return Ok(())
                    }
                    Command::Volume(v)=>{self.out.set_volume(v);s.set_volume(v);}
                    Command::Interrupt if flow.speaking()||flow.waiting=>{
                        self.log.emit("PLAY","用户点击打断 · 清空播放队列");
                        preroll.clear();
                        flow.cut();
                        barge.reset();
                        self.out.clear();
                        s.interrupt(mode,false).await?;
                        self.device.event("text","");
                        if mic.is_none(){mic=Some(self.open(input).await?);}
                        last_frame=Instant::now();
                        self.device.event("state","listening");
                    }
                    _=>{}
                },
                chunk=frame(&mut mic)=>{
                    let mut pcm=chunk.context("输入中断，请检查麦克风")?;
                    if !flow.capture()&&!monitoring{continue}
                    last_frame=Instant::now();
                    if let Some(aec)=echo.as_mut(){
                        let reference=self.out.rendered();
                        aec.process(&mut pcm,reference).context("回声消除失败")?;
                        if flow.speaking() && monitoring {
                            let before=barge.active();
                            let duck=barge.update(&pcm,&reference);
                            if self.interrupt && before!=duck{
                                self.out.duck(duck);
                                self.device.event("duck",duck);
                                self.log.emit("BARGE",if duck{"检测到近端语音 · 暂降音量"}else{"音量恢复"});
                            }
                            let hit=keyword.as_mut().is_some_and(|k|k.push(&pcm));
                            if self.interrupt{
                                preroll.remember(&pcm);
                            }
                            if hit || (self.interrupt && barge.confirmed()){
                                self.log.emit("BARGE",if hit{"唤醒词打断"}else{"近端语音确认 · 重新聆听"});
                                flow.cut();
                                self.out.clear();
                                barge.reset();
                                s.interrupt(mode,hit).await?;
                                self.device.event("text","");
                                self.device.event("state","listening");
                                if !hit{
                                    let frames=preroll.take(mode,&self.link.profile.endpoint);
                                    self.log.emit("BARGE",format!("新一轮起始音频 {} ms",frames.len()*60));
                                    for frame in frames{
                                        self.send(&mut s,&frame).await?;
                                    }
                                }
                                preroll.clear();
                                last_frame=Instant::now();
                                continue
                            }
                        }
                    }
                    if !flow.speaking() || self.interrupt {
                        let level=pcm.iter().map(|v|v.unsigned_abs()).max().unwrap_or(0);
                        count+=1;
                        peak=peak.max(level);
                        self.device.event("meter",json!({"peak":level,"max":peak,"frames":count}));
                    }
                    if flow.speaking(){
                        if !flow.realtime(){continue}
                        // Maintain the realtime clock without uploading speech when disabled.
                        if !self.interrupt{pcm.fill(0);}
                    }
                    self.send(&mut s,&pcm).await?;
                },
                incoming=s.next()=>{
                    let speaking=flow.speaking();
                    let signal=incoming?;
                    self.device.recorder.signal(self.device.run,self.log.elapsed_ms(),&signal);
                    match flow.receive(signal){
                        Update::Playback(data)=>{
                            if !speaking{
                                baseline=self.out.played_ms();
                                gap_base=self.out.gaps();
                                peak_queue=0;
                                preroll.clear();
                                if let Some(k)=keyword.as_mut(){k.reset()?;}
                                barge.reset();
                                self.out.duck(false);
                                self.device.event("notice","");
                                self.device.event("state","playing");
                            }
                            if !flow.capture()&&!monitoring{mic=None;}
                            if let Some(data)=data{
                                self.out.push(&data,s.hz)?;
                                self.device.recorder.audio(self.device.run,self.log.elapsed_ms(),false,s.hz,&data);
                                peak_queue=peak_queue.max(self.out.queued_ms());
                            }
                        }
                        Update::Caption(text)=>{
                            self.device.event("notice","");
                            self.device.event("text",text);
                            if flow.waiting{self.device.event("state","waiting");}
                        }
                        Update::TranscriptDuringPlayback=>self.log.emit("PLAY","播放中收到识别文字 · 继续播放"),
                        Update::DroppedAfterAbort=>self.log.emit("PLAY","打断后丢弃尾帧"),
                        Update::Volume(v)=>{self.out.set_volume(v);self.device.event("volume",v);}
                        Update::Bye=>{
                            drop(mic);
                            self.device.notice(&self.log,"平台已结束对话，可再次唤醒。");
                            return Ok(())
                        }
                        Update::None=>{}
                    }
                },
                _=clock.tick()=>{
                    ensure!(!self.out.failed(),"扬声器已断开，请重新连接");
                    ensure!(mic.is_none()||last_frame.elapsed()<Duration::from_secs(3),"麦克风未返回数据，请检查权限");
                    if display.elapsed() >= Duration::from_millis(60) {
                        display = Instant::now();
                        let peak = self.out.take_peak();
                        if flow.speaking(){self.device.event("speaker",peak);}
                    }
                    if flow.drain(self.out.empty()){
                        self.out.duck(false);
                        let gaps=self.out.gaps().saturating_sub(gap_base+1);
                        self.log.emit("BUFFER",format!("播放中断流 {gaps} 次 · 最长排队 {peak_queue} ms"));
                        preroll.clear();
                        if !flow.realtime(){
                            if mic.is_none(){mic=Some(self.open(input).await?);}
                            s.listen(mode).await?;
                            last_frame=Instant::now();
                        }
                        self.device.event("state","listening");
                        self.log.emit("PLAY",format!("入队 {} 帧 · 输出回调读取 {} ms · 继续聆听",flow.frames,self.out.played_ms().saturating_sub(baseline)));
                    }
                    if flow.waiting && flow.received.elapsed()>=Duration::from_secs(15){
                        flow.waiting=false;
                        self.device.event("state","listening");
                        self.device.notice(&self.log,"尚未收到语音回复，仍在聆听。");
                    }
                    if !flow.speaking() && flow.received.elapsed()>=Duration::from_secs(90){
                        drop(mic);
                        s.close().await;
                        self.device.notice(&self.log,"90 秒没有收到新回复，已回到待机。");
                        return Ok(())
                    }
                }
            }
        }
    }
}
async fn frame(m: &mut Option<Microphone>) -> Option<Pcm> {
    match m {
        Some(m) => m.recv().await,
        None => std::future::pending().await,
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use ListenMode::*;
    #[test]
    fn hello_then_ota_then_compatibility() {
        assert_eq!(choose(Some(Auto), Some(Realtime), HUILING).0, Auto);
        assert_eq!(choose(None, Some(Auto), HUILING).0, Auto);
        assert_eq!(choose(None, None, HUILING).0, Realtime);
        assert_eq!(choose(None, None, hvd_device::OFFICIAL).0, Auto);
    }
}
