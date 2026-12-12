import {
  AudioLines,
  Mic,
  MicOff,
  Power,
  Square,
  TriangleAlert,
  Unplug,
  RotateCcw,
  LoaderCircle,
} from 'lucide-react'
import { type ReactNode, type ButtonHTMLAttributes } from 'react'
import { Monitor, type Meter, type useMicrophones } from './Microphone'
import './dialogue.css'

export type WakeConfig = { word: string; provided: boolean; sensitivity: number }
export type DialogueMode = { mode: 'auto' | 'realtime'; source: string }
export const defaults: WakeConfig = { word: '你好小智', provided: false, sensitivity: 50 }
export const waitingForWake = (s: string) => ['standby', 'arming', 'armed'].includes(s)
export const liveInput = (s: string, interrupt: boolean) =>
  ['listening', 'waiting'].includes(s) || (s === 'playing' && interrupt)
type Props = {
  status: string
  state: string
  duck: boolean
  interrupt: boolean
  keyword: boolean
  wake: WakeConfig
  word: string
  setWord: (word: string) => void
  control: (action: string) => void
  stop: () => void
  picker: ReactNode
  mic: ReturnType<typeof useMicrophones>
  text: string
  notice: string
  meter: Meter
  volume: number
  source: string
  press: ButtonHTMLAttributes<HTMLButtonElement>
  ptt: string
}

export function Dialogue({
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
}: Props) {
  const armed = state === 'armed',
    busy = state === 'arming',
    playing = state === 'playing'
  const standby = waitingForWake(state)
  const guide = armed
    ? `说「${word}」唤醒，等到「聆听中」再提问。`
    : busy
      ? '正在载入本地模型，首次使用请允许麦克风权限。'
      : standby
        ? '点一下麦克风开始对话，也可开启语音唤醒。'
        : state === 'waking'
          ? '正在建立语音通道，请等到「聆听中」再说话。'
          : playing
            ? interrupt
              ? duck
                ? '听到你在说话，已暂时降低播放音量。'
                : '可直接插话，也可以点「打断回复」。'
              : keyword
                ? '可说唤醒词或按键打断，播完自动聆听。'
                : '可按键打断，播完自动聆听。'
            : state === 'waiting'
              ? '已收到识别文字，正在等待平台回复。'
              : interrupt
                ? '请直接说话，回复时也可以插话。'
                : '请直接说话，设备回复完会继续聆听。'
  const info = word === wake.word ? (wake.provided ? '平台下发' : '默认') : '本次自定义'
  return (
    <>
      <div className="row conversationTitle">
        <h1>{status}</h1>
        <span className="modeTag">
          {interrupt ? '实时打断已开' : keyword ? '唤醒词或按键打断' : '按键打断'}
        </span>
      </div>
      <p className={duck ? 'duckNote' : ''}>{guide}</p>
      {picker}
      {standby ? (
        <section className="wakeConfig">
          <div className="row">
            <label htmlFor="wakeWord">
              唤醒词 <span>{info}</span>
            </label>
            <button
              className="voiceSwitch"
              role="switch"
              aria-label="本地语音唤醒"
              aria-checked={armed}
              disabled={busy || (!armed && (!!mic.problem || !word.trim()))}
              onClick={() => control(armed ? 'disarm' : 'arm')}
            >
              本地语音唤醒 <i />
            </button>
          </div>
          <div className={'field wordField' + (armed ? ' armed' : '')}>
            {armed ? <AudioLines /> : <MicOff />}
            <input
              id="wakeWord"
              value={word}
              maxLength={50}
              spellCheck={false}
              disabled={armed || busy}
              onChange={(e) => setWord(e.target.value)}
              placeholder="输入中文唤醒词"
            />
            {word !== wake.word && !armed && !busy && (
              <button className="restore" title="还原唤醒词" onClick={() => setWord(wake.word)}>
                <RotateCcw />
              </button>
            )}
          </div>
        </section>
      ) : (
        <Monitor
          mic={mic}
          source={source}
          live={liveInput(state, interrupt)}
          meter={meter}
          continuous
        />
      )}
      <div
        className={
          'caption' +
          (!standby ? ' ongoing' : '') +
          (!standby && text && !notice && volume > 0 ? ' subtitle' : '')
        }
        aria-live="polite"
      >
        {notice ? (
          <div className="advice">
            <TriangleAlert />
            {notice}
          </div>
        ) : volume === 0 ? (
          '音量为零，请调高音量。'
        ) : standby ? (
          armed ? (
            <span className="localOnly">本地检测中 · 关闭语音唤醒后可更改唤醒词</span>
          ) : busy ? (
            '正在准备语音唤醒…'
          ) : (
            '待机麦克风已关闭。唤醒后语音将发送到平台。'
          )
        ) : text ? (
          <span key={text} tabIndex={0}>
            {text}
          </span>
        ) : null}
      </div>
      <div className="actions">
        {playing && (
          <button className="secondary cut" onClick={() => control('interrupt')}>
            <AudioLines />
            打断回复
          </button>
        )}
        <button className={'primary talk ' + state} {...press}>
          {busy ? <LoaderCircle className="rotating" /> : standby ? <Mic /> : <Square />}
          {ptt}
        </button>
      </div>
      <button className="secondary" onClick={stop}>
        {armed ? <Power /> : <Unplug />}断开设备
      </button>
    </>
  )
}
