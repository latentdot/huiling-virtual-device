import { useLibrary } from './useLibrary'
import { Recordings, useCapture } from './Recordings'
import { states } from './states'
import {
  Dialogue,
  type WakeConfig,
  type DialogueMode,
  defaults,
  waitingForWake,
  liveInput,
} from './Dialogue'
import { useTalkButton } from './useTalkButton'
import { useState, useEffect, useRef } from 'react'
import { createRoot } from 'react-dom/client'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import {
  TriangleAlert,
  Square,
  LoaderCircle,
  Mic,
  Terminal,
  Volume2,
  Unplug,
  ShieldCheck,
  Activity,
  Box,
} from 'lucide-react'
import './style.css'
import { say } from './binding'
import { Setup } from './Setup'
import {
  MicrophonePicker,
  Monitor,
  useMicrophones,
  emptyMeter,
  percent,
  type Meter,
} from './Microphone'
import { DevicePanel } from './DevicePanel'
import { DebugLog, type Log } from './DebugLog'
type Msg = { run: number } & (
  | { key: 'duck'; value: boolean }
  | { key: 'wake'; value: WakeConfig }
  | { key: 'dialogue'; value: DialogueMode }
  | { key: 'log'; value: Log }
  | { key: 'meter'; value: Meter }
  | { key: 'speaker'; value: number }
  | { key: 'volume'; value: number }
  | { key: 'state' | 'code' | 'notice' | 'source' | 'error' | 'route' | 'text'; value: string }
)
const native = isTauri()
function App() {
  const [platforms, setPlatforms] = useState<Record<string, string>>({})
  const [dev, setDev] = useState(false)
  const [privateTab, setPrivateTab] = useState(false)
  const [interrupt, setInterrupt] = useState(() => localStorage.getItem('interrupt') !== 'off')
  const [keyword, setKeyword] = useState(false)
  const [state, setState] = useState('idle'),
    [logs, setLogs] = useState<Log[]>([]),
    [error, setError] = useState('')
  const [code, setCode] = useState(''),
    [text, setText] = useState(''),
    [local, setLocal] = useState(false)
  const [route, setRoute] = useState(''),
    [volume, setVolume] = useState(75),
    [meter, setMeter] = useState(emptyMeter),
    [notice, setNotice] = useState(''),
    [source, setSource] = useState('')
  const [wake, setWake] = useState(defaults),
    [word, setWord] = useState(defaults.word)
  const [output, setOutput] = useState(0)
  const [duck, setDuck] = useState(false)
  const library = useLibrary(setError)
  const { url, mac } = library
  const continuous = !local
  const idle = state === 'idle',
    standby = waitingForWake(state)
  const active =
    standby || ['ready', 'waking', 'opening', 'listening', 'playing', 'waiting'].includes(state)
  const mic = useMicrophones(
    continuous ? active && state !== 'standby' : ['opening', 'listening'].includes(state),
  )
  const level = (continuous ? liveInput(state, interrupt) : state === 'listening')
    ? percent(meter.peak)
    : 0
  const run = useRef(0)
  const capture = useCapture(run.current, idle, setError)
  const unavailable = !!mic.problem && !mic.locked && state !== 'playing'
  function add(l: Log) {
    setLogs((prev) => [...prev.slice(-799), l])
  }
  useEffect(() => {
    if (!native) return
    window.speechSynthesis?.getVoices()
    invoke<Record<string, string>>('platforms').then(setPlatforms)
    const sub = listen<Msg>('device', ({ payload: m }) => {
      if (m.run !== run.current) return
      switch (m.key) {
        case 'speaker':
          setOutput(m.value)
          break
        case 'duck':
          setDuck(m.value)
          break
        case 'wake':
          setWake(m.value)
          setWord(m.value.word)
          break
        case 'dialogue':
          // Protocol choices and their sources are already in the device log.
          break
        case 'state':
          setState(m.value)
          if (m.value === 'armed') setKeyword(true)
          if (['idle', 'standby'].includes(m.value)) setKeyword(false)
          if (m.value !== 'playing') {
            setDuck(false)
            setOutput(0)
          }
          if (waitingForWake(m.value) || m.value === 'waking') {
            setMeter(emptyMeter)
            setText('')
          }
          if (m.value === 'idle') {
            setCode('')
            setMeter(emptyMeter)
            window.speechSynthesis?.cancel()
          }
          break
        case 'code':
          setCode(m.value)
          say(m.value)
          break
        case 'source':
          setSource(m.value)
          break
        case 'notice':
          setNotice(m.value)
          break
        case 'error':
          setError(m.value)
          break
        case 'log':
          add(m.value)
          break
        case 'text':
          setText(m.value)
          break
        case 'volume':
          setVolume(m.value)
          break
        case 'meter':
          setMeter(m.value)
          break
        case 'route':
          setRoute(m.value)
          break
      }
    })
    return () => {
      sub.then((f) => f())
    }
  }, [])
  async function start(offline: boolean, check = false) {
    if (!native) {
      setError('请在桌面应用中使用设备')
      return
    }
    if (!idle) return
    if (!offline && !url.trim()) {
      document.querySelector<HTMLInputElement>('#url')?.focus()
      setError('请先填写服务端 OTA 地址')
      return
    }
    if (!offline) {
      try {
        const dest = new URL(url.trim())
        if (
          !['https:', 'http:'].includes(dest.protocol) ||
          !dest.hostname ||
          dest.username ||
          dest.password ||
          /[?#]/.test(dest.href)
        )
          throw new Error()
      } catch {
        document.querySelector<HTMLInputElement>('#url')?.focus()
        setError('请填写完整的 HTTP 或 HTTPS 地址，去掉账号、密码、查询参数和片段。')
        return
      }
    }
    if (!offline && !mac) {
      setError('无法读取该地址的设备身份，请检查地址或本地设备文件。')
      return
    }
    const record = !offline && capture.planned
    if (record) capture.plan(false)
    library.setPage('home')
    setSource('')
    setDuck(false)
    setLogs([])
    setError('')
    setText('')
    setRoute('')
    setMeter(emptyMeter)
    setNotice('')
    setCode('')
    setLocal(offline)
    setState(check ? 'checking' : 'connecting')
    try {
      await invoke('start', {
        options: {
          url: offline ? '' : url.trim(),
          check,
          mac,
          interrupt,
          record,
          volume,
          run: ++run.current,
        },
      })
      if (!offline) library.fill(url)
    } catch (e) {
      setError(String(e))
      setState('idle')
    }
  }
  function control(action: string, v?: number) {
    if (native)
      invoke('control', {
        run: run.current,
        action,
        volume: v,
        input: ['down', 'wake', 'arm'].includes(action) ? mic.selected || null : null,
        word: action === 'arm' ? word.trim() : null,
      }).catch((e) => setError(String(e)))
  }
  function stop() {
    setError('')
    setDuck(false)
    setOutput(0)
    control('stop')
    run.current++
    setKeyword(false)
    window.speechSynthesis?.cancel()
    setCode('')
    setState('idle')
    setMeter(emptyMeter)
    setNotice('')
    setRoute('')
    setText('')
    setLogs((prev) => [
      ...prev.slice(-799),
      { ms: prev.at(-1)?.ms ?? 0, module: 'DEVICE', detail: '已断开' },
    ])
  }
  function changeVolume(n: number) {
    const v = Math.min(100, Math.max(0, n))
    setVolume(v)
    if (!idle) control('volume', v)
  }
  const hold = useTalkButton(
    active && !unavailable && !continuous,
    () => {
      if (state !== 'playing') {
        setMeter(emptyMeter)
        setSource('')
        setNotice('')
      }
      control('down')
    },
    () => control('up'),
  )
  const press = continuous
    ? {
        disabled: !active || state === 'arming' || (standby && unavailable),
        onClick: () => control(standby ? 'wake' : 'end'),
      }
    : hold
  const canInterrupt = continuous && state === 'playing'
  const hardwarePress = canInterrupt ? { onClick: () => control('interrupt') } : press
  const status =
    continuous && state === 'playing'
      ? '说话中'
      : local && state === 'ready'
        ? '本地试机'
        : states[state]
  const picker = (
    <MicrophonePicker
      mic={mic}
      onChange={() => {
        setMeter(emptyMeter)
        setNotice('')
        setSource('')
      }}
    />
  )
  const guide =
    state === 'waiting'
      ? '语音已发送，正在等服务端回复。'
      : state === 'playing'
        ? local
          ? '正在回放本次录音。'
          : '正在播放回复，点击麦克风可打断。'
        : state === 'listening'
          ? local
            ? '松开自动回放，最长 4.8 秒。'
            : '正在收音，松手后麦克风立即关闭。'
          : state === 'opening'
            ? '首次使用时，请允许应用访问麦克风。'
            : local
              ? '按住说话，松开回放。录音仅留在本机。'
              : '按住麦克风或空格键说话，松开结束。'
  const ptt = continuous
    ? !active
      ? '请先连接设备'
      : state === 'arming'
        ? '正在准备…'
        : standby
          ? unavailable
            ? '请选择麦克风'
            : '唤醒设备'
          : state === 'waking'
            ? '取消唤醒'
            : '结束对话'
    : !active
      ? '请先连接设备'
      : unavailable
        ? '请选择麦克风'
        : state === 'playing'
          ? '点击打断'
          : mic.locked
            ? '松开结束'
            : '按住说话'
  const setup = {
    library,
    setError,
    interrupt,
    setInterrupt: (value: boolean) => {
      setInterrupt(value)
      localStorage.setItem('interrupt', value ? 'on' : 'off')
    },
    platforms,
    picker,
    start,
  }
  return (
    <div className={dev ? 'app debugging' : 'app'}>
      <header>
        <div className="brand">
          <img alt="" src="/mark.svg" />
          回聆虚拟设备
        </div>
        <nav aria-label="工作区">
          <i aria-hidden="true" />
          <button aria-pressed={!dev} className={!dev ? 'on' : ''} onClick={() => setDev(false)}>
            <Box />
            设备体验
          </button>
          <button aria-pressed={dev} className={dev ? 'on' : ''} onClick={() => setDev(true)}>
            <Terminal />
            调试台
          </button>
        </nav>
        <span role="status" className={'status ' + state}>
          <i />
          {state === 'armed' ? '本地唤醒已开启' : status}
        </span>
      </header>
      <main>
        <DevicePanel
          {...{ state, level, output, volume, changeVolume, mac }}
          report={setError}
          editMac={
            idle
              ? () => {
                  setDev(false)
                  setError('')
                  library.setPage('identity')
                }
              : undefined
          }
          ptt={canInterrupt ? '打断回复，继续聆听' : ptt}
          press={hardwarePress}
          ending={continuous && active && !standby && !canInterrupt}
        />
        <aside
          key={dev ? 'dev' : idle ? 'home' : active ? (standby ? 'standby' : 'voice') : state}
          className={
            dev ? 'dev' : idle ? 'setup' : active ? (continuous ? 'inCall dialogue' : 'inCall') : ''
          }
        >
          {dev ? (
            <>
              <div className="debugTabs">
                <button aria-pressed={!privateTab} onClick={() => setPrivateTab(false)}>
                  设备日志
                </button>
                <button aria-pressed={privateTab} onClick={() => setPrivateTab(true)}>
                  对话与音频
                </button>
                <span>{privateTab ? '仅本机' : logs.length + ' 条事件'}</span>
              </div>
              {privateTab ? (
                <Recordings
                  capture={capture}
                  idle={idle}
                  online={!local && active}
                  run={run.current}
                  report={setError}
                />
              ) : (
                <DebugLog
                  key={run.current}
                  logs={logs}
                  clear={() => setLogs([])}
                  setError={setError}
                />
              )}
              {idle ? (
                privateTab ? (
                  <button className="primary" onClick={() => setDev(false)}>
                    返回设备体验
                  </button>
                ) : (
                  <button className="primary" onClick={() => start(true, true)}>
                    <Activity />
                    本机双协议自检
                  </button>
                )
              ) : (
                <div className="row">
                  {active && (
                    <button className="primary" {...press}>
                      {ptt}
                    </button>
                  )}
                  <button className="secondary" onClick={stop}>
                    断开
                  </button>
                </div>
              )}
            </>
          ) : idle ? (
            <Setup {...setup} />
          ) : state === 'binding' ? (
            <>
              <h1>绑定设备</h1>
              <p>在对应平台的设备管理中输入绑定码。</p>
              <strong className="digits">{code || '等待平台授权'}</strong>
              {code && (
                <button
                  className="advanced"
                  onClick={() => {
                    if (!say(code)) setError('未找到本地中文语音，请使用屏幕上的绑定码。')
                  }}
                >
                  <Volume2 />
                  播报绑定码
                </button>
              )}
              <button
                className="primary"
                onClick={() => {
                  setError('')
                  window.speechSynthesis?.cancel()
                  control('bound')
                  setState('connecting')
                }}
              >
                已完成绑定，检查结果
              </button>
              <button className="secondary" onClick={stop}>
                取消
              </button>
            </>
          ) : continuous && active ? (
            <Dialogue
              {...{
                status,
                state,
                interrupt,
                keyword,
                duck,
                wake,
                word,
                setWord,
                control,
                stop,
                picker,
                mic,
                text,
                notice,
                meter,
                volume,
                source,
                press,
                ptt,
              }}
            />
          ) : (
            <>
              <h1>
                {!active && <LoaderCircle className="rotating" />}
                {status}
              </h1>
              <p>
                {state === 'checking'
                  ? '正在本机模拟绑定并测试两条音频通道，结果会显示在调试台。'
                  : !active
                    ? '正在获取设备配置及建立通道…'
                    : guide}
              </p>
              {active && (
                <>
                  {picker}
                  <Monitor mic={mic} meter={meter} live={mic.locked} source={source} />
                  <div className="caption" aria-live="polite">
                    {mic.problem ? null : notice ? (
                      <div className="advice">
                        <TriangleAlert />
                        {notice}
                      </div>
                    ) : volume === 0 ? (
                      '音量为零，调高音量后才能听到播放。'
                    ) : !mic.locked && text ? (
                      text
                    ) : !mic.locked && meter.frames > 0 && meter.max < 128 ? (
                      '上次输入很轻，请靠近麦克风或更换输入源。'
                    ) : !mic.locked && local && meter.frames > 0 && state === 'ready' ? (
                      '已完成回放，可切换麦克风再次试音。'
                    ) : null}
                  </div>
                  <button className={'primary talk ' + state} {...press}>
                    {state === 'playing' ? <Square /> : <Mic />}
                    {ptt}
                  </button>
                </>
              )}
              <button className="secondary" onClick={stop}>
                <Unplug />
                {active ? (local ? '结束试机' : '断开设备') : '取消连接'}
              </button>
            </>
          )}
          {error && (
            <div role="alert">
              <TriangleAlert />
              {error}
            </div>
          )}
        </aside>
      </main>
      <footer>
        <div>
          <ShieldCheck />
          {active
            ? local
              ? '本地试机 · 录音仅在本机回放'
              : state === 'armed'
                ? '待机检测在本机进行，唤醒后上传语音'
                : standby
                  ? '配置已就绪 · 语音通道未开启'
                  : (route === 'mqtt' ? 'MQTT + UDP' : 'WebSocket') +
                    (state === 'waking' ? ' · 正在建立语音通道' : ' · 语音通道已建立')
            : '本地运行 · 仅连接你选择的平台'}
        </div>
        <div>
          {capture.data.active || capture.planned ? (
            <button
              className="recordFlag"
              onClick={() => {
                setDev(true)
                setPrivateTab(true)
              }}
            >
              {capture.data.active ? '正在记录对话与音频' : '下次连接将记录对话与音频'}
            </button>
          ) : (
            '回聆科技'
          )}
        </div>
      </footer>
    </div>
  )
}
createRoot(document.getElementById('root')!).render(<App />)
