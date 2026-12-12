import { useCallback, useEffect, useRef, useState } from 'react'
import { invoke, isTauri } from '@tauri-apps/api/core'
import { Mic, LockKeyhole, RefreshCw, ChevronDown, Volume2, TriangleAlert } from 'lucide-react'
import './microphone.css'

type Inputs = { default: string | null; devices: string[]; output: string | null }
export type Meter = { peak: number; max: number; frames: number }
export const emptyMeter: Meter = { peak: 0, max: 0, frames: 0 }
const key = 'hvd.microphone.v1'
const db = (value: number) => (value > 0 ? Math.round(20 * Math.log10(value / 32768)) : -Infinity)
export function percent(peak: number) {
  return Math.max(0, Math.min(100, ((db(peak) + 60) * 100) / 60))
}

export function useMicrophones(locked: boolean) {
  const [selected, select] = useState(() => {
    try {
      return localStorage.getItem(key) || ''
    } catch {
      return ''
    }
  })
  const [inputs, setInputs] = useState<Inputs>()
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState('')
  const inFlight = useRef(false)
  const refresh = useCallback(async (visible = true) => {
    if (!isTauri() || inFlight.current) return
    inFlight.current = true
    if (visible) setLoading(true)
    try {
      const list = await invoke<Inputs | null>('audio_inputs', { explicit: visible })
      setInputs(list ?? undefined)
      setError('')
    } catch (error) {
      setError(typeof error === 'string' ? error : '无法刷新设备，请检查系统音频设置。')
    } finally {
      inFlight.current = false
      setLoading(false)
    }
  }, [])
  useEffect(() => {
    // No polling or focus-based rescans. On macOS even device discovery can
    // re-trigger authorization when different local builds have been opened.
    void refresh(false)
  }, [refresh])
  const change = (name: string) => {
    select(name)
    try {
      localStorage.setItem(key, name)
    } catch {
      setError('此窗口无法保存选择，下次启动需重新选择。')
    }
  }
  const matches = inputs?.devices.filter((n) => n === selected).length
  let problem = error
  if (inputs && !error) {
    if (selected && matches === 0) problem = '所选麦克风已断开，请重新选择或刷新。'
    else if (selected && matches !== 1) problem = '设备同名，请在系统中指定后选择跟随系统。'
    else if (!selected && !inputs.default) problem = '未找到默认麦克风，请连接或选择输入设备。'
  }
  return { inputs, selected, change, refresh, loading, problem, locked }
}

type Props = {
  mic: ReturnType<typeof useMicrophones>
  meter: Meter
  live: boolean
  source: string
  onChange: () => void
}
export function MicrophonePicker({ mic, onChange }: Pick<Props, 'mic' | 'onChange'>) {
  const { inputs, selected, change, locked, refresh, problem, loading } = mic
  const options = Array.from(new Set(inputs?.devices))
  const missing = selected && !options.includes(selected)
  return (
    <section className="picker">
      <div className="row">
        <label htmlFor="microphone">麦克风</label>
        <button
          className="refresh"
          type="button"
          title={locked ? '结束对话或关闭语音唤醒后可更换输入' : '刷新麦克风列表'}
          disabled={locked || loading}
          onClick={() => refresh()}
        >
          {locked ? <LockKeyhole /> : <RefreshCw className={loading ? 'rotating' : ''} />}
          {locked ? '已锁定' : inputs || problem ? '刷新' : '授权查看设备'}
        </button>
      </div>
      <div className={'micField' + (problem ? ' unavailable' : '')}>
        <Mic />
        <select
          title={selected || inputs?.default || '跟随系统'}
          id="microphone"
          disabled={locked}
          value={selected}
          onChange={(e) => {
            change(e.target.value)
            onChange()
          }}
        >
          <option value="">跟随系统{inputs?.default ? ' · ' + inputs.default : ''}</option>
          {missing && (
            <option value={selected}>
              {selected}
              {inputs ? '（已断开）' : ''}
            </option>
          )}
          {options.map((n) => (
            <option key={n} value={n}>
              {n}
            </option>
          ))}
        </select>
        {!locked && <ChevronDown />}
      </div>
      {problem && (
        <div className="advice" role="status">
          <TriangleAlert />
          {problem}
        </div>
      )}
    </section>
  )
}

export function Monitor({
  mic,
  meter,
  live,
  source,
  continuous = false,
}: Omit<Props, 'onChange'> & { continuous?: boolean }) {
  const peak = live ? meter.peak : continuous ? 0 : meter.max
  const low = meter.frames >= 15 && meter.max < 128
  const label = live || continuous ? '输入电平' : meter.frames ? '上次峰值' : '输入电平'
  const legend =
    continuous && !live
      ? '暂停上传语音'
      : !meter.frames
        ? continuous
          ? '正在准备…'
          : '按住说话时显示'
        : (meter.frames * 0.06).toFixed(1) + ' 秒　' + (peak ? db(peak) + ' dBFS' : '静音')
  return (
    <section className={'monitor' + (live ? ' live' : '')}>
      <div className="row">
        <span>{label}</span>
        <span>{legend}</span>
      </div>
      <div
        role="meter"
        aria-label={label}
        aria-valuenow={Math.round(percent(peak))}
        aria-valuemin={0}
        aria-valuemax={100}
        className="bars"
      >
        <i style={{ transform: 'scaleX(' + percent(peak) / 100 + ')' }} />
      </div>
      <div className="monitorNote">
        {live ? (
          <>
            <Mic />
            {low
              ? '输入很轻，请检查麦克风或静音键'
              : source === mic.selected
                ? '正在采集所选麦克风'
                : source || '正在开启麦克风'}
          </>
        ) : (
          <>
            <Volume2 />
            {mic.inputs?.output ? '默认输出 · ' + mic.inputs.output : '系统默认输出'}
          </>
        )}
      </div>
    </section>
  )
}
