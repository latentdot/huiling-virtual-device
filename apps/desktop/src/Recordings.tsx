import { invoke, isTauri } from '@tauri-apps/api/core'
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'
import { Circle, Download, Pause, Play, Trash2, Square, AudioLines } from 'lucide-react'
import './recordings.css'

type Track = { ms: number; hz: number; frames: number }
type Snapshot = {
  active: boolean
  full: boolean
  run: null | number
  lines: { ms: number; kind: string; text: string }[]
  up: Track
  down: Track
}
const empty = { ms: 0, hz: 0, frames: 0 }
const initial: Snapshot = {
  run: null,
  active: false,
  full: false,
  lines: [],
  up: empty,
  down: empty,
}
export function useCapture(run: number, idle: boolean, report: (s: string) => void) {
  const [data, set] = useState(initial)
  const [planned, plan] = useState(false)
  const serial = useRef(0)
  const request = useCallback(
    async (action: string) => {
      if (!isTauri()) return
      const seq = ++serial.current
      try {
        const status = await invoke<Snapshot>('capture', { action, run })
        if (seq === serial.current) set(status)
      } catch (e) {
        if (seq === serial.current) report(String(e))
      }
    },
    [run, report],
  )
  useEffect(() => {
    void request('status')
  }, [request, idle])
  useEffect(() => {
    if (!data.active) return
    const timer = window.setTimeout(() => void request('status'), 650)
    return () => clearTimeout(timer)
  }, [data, request])
  return { data, planned, plan, request }
}

type Props = {
  capture: ReturnType<typeof useCapture>
  idle: boolean
  online: boolean
  run: number
  report: (s: string) => void
}
type Direction = 'up' | 'down'
export function Recordings({ capture, idle, online, run, report }: Props) {
  const { data, planned, plan, request } = capture
  const [query, setQuery] = useState('')
  const [note, setNote] = useState('')
  const [confirm, ask] = useState(false)
  const [playing, play] = useState<Direction | null>(null)
  const [loading, load] = useState(false)
  const audio = useRef<HTMLAudioElement>(null)
  const serial = useRef(0)
  const timeline = useRef<HTMLDivElement>(null)
  const follow = useRef(true)
  const present = data.run !== null
  const other = present && (idle || data.run !== run)
  const canStart = !present || (!other && !data.full)
  function release() {
    serial.current++
    const el = audio.current
    if (el?.src) {
      el.pause()
      URL.revokeObjectURL(el.src)
      el.removeAttribute('src')
    }
  }
  function stop() {
    release()
    play(null)
    load(false)
  }
  // Pause and revoke before React detaches the audio element on workspace changes.
  useLayoutEffect(() => () => release(), [])
  useEffect(() => {
    if (!idle || !present) stop()
  }, [idle, present])
  useEffect(() => {
    if (follow.current && timeline.current)
      timeline.current.scrollTop = timeline.current.scrollHeight
  }, [data.lines, query])
  async function file(kind: Direction | 'timeline', save: boolean) {
    report('')
    setNote('')
    if (!save) stop()
    const seq = serial.current
    load(true)
    try {
      const bytes = await invoke<ArrayBuffer>('recording', { kind, save })
      if (seq !== serial.current) return
      if (save) {
        setNote('已保存到下载目录 · ' + new TextDecoder().decode(bytes))
        return
      }
      const el = audio.current
      if (!el || kind === 'timeline') return
      el.src = URL.createObjectURL(new Blob([bytes], { type: 'audio/wav' }))
      play(kind)
      await el.play()
    } catch (e) {
      if (seq === serial.current) {
        stop()
        report(String(e))
      }
    } finally {
      if (seq === serial.current) load(false)
    }
  }
  function toggle() {
    setNote('')
    report('')
    if (data.active) {
      void request('stop')
      return
    }
    if (idle) {
      plan(!planned)
      return
    }
    if (online) void request('start')
  }
  const lines = data.lines.filter((l) => l.text.toLowerCase().includes(query.trim().toLowerCase()))
  return (
    <>
      <div className="row captureHead">
        <strong>
          {data.active
            ? '正在记录'
            : planned
              ? '等待连接'
              : other
                ? '上次连接'
                : present
                  ? '已暂停'
                  : '私密调试'}
        </strong>
        {confirm ? (
          <div className="recordActions">
            <button
              className="erase"
              onClick={() => {
                stop()
                void request('clear')
                setNote('')
                setQuery('')
                ask(false)
              }}
            >
              确认清除
            </button>
            <button onClick={() => ask(false)}>取消</button>
          </div>
        ) : (
          <div className="recordActions">
            {(canStart || data.active) && (
              <button
                className={data.active ? 'erase' : 'recordStart'}
                disabled={!data.active && !idle && !online}
                onClick={toggle}
              >
                {data.active ? <Square /> : <Circle />}
                {data.active
                  ? '停止记录'
                  : idle
                    ? planned
                      ? '取消记录'
                      : '下次连接时记录'
                    : present
                      ? '继续记录'
                      : '开始记录'}
              </button>
            )}
            {present && !data.active && (
              <>
                <button disabled={loading} onClick={() => file('timeline', true)}>
                  <Download />
                  导出时间线
                </button>
                <button
                  className="trash"
                  aria-label="清除记录"
                  title="清除内存中的对话和音频"
                  onClick={() => ask(true)}
                >
                  <Trash2 />
                </button>
              </>
            )}
          </div>
        )}
      </div>
      <p className="recordExplain">
        {data.full
          ? '已到容量上限或采样率变化，记录已停止。请导出后清除。'
          : present
            ? '上行是编码前的声音，下行是解码后的回复。断开后可回放，导出文件含私密信息。'
            : '仅记录本次连接唤醒后的正文和双向音频。每路最多 3 分钟，断开停止，退出清除。'}
      </p>
      {present ? (
        <>
          <div className="recordTracks">
            {(['up', 'down'] as const).map((d) => {
              const info = data[d],
                title = d === 'up' ? '上行' : '下行'
              return (
                <div className="track" key={d}>
                  <button
                    disabled={loading || !idle || !info.ms || data.active}
                    aria-label={'回放' + title}
                    title={idle ? '回放' + title : '断开后可回放'}
                    onClick={() => (playing === d ? stop() : file(d, false))}
                  >
                    {playing === d ? <Pause /> : <Play />}
                  </button>
                  <span>
                    {title} · {(info.ms / 1000).toFixed(2)} 秒
                    <small>{info.hz ? info.hz + ' Hz · ' + info.frames + ' 帧' : '暂无音频'}</small>
                  </span>
                  <button
                    disabled={loading || data.active || !info.ms}
                    aria-label={'导出' + title + ' WAV'}
                    title={'导出' + title + ' WAV'}
                    onClick={() => file(d, true)}
                  >
                    <Download />
                  </button>
                </div>
              )
            })}
          </div>
          <audio
            controlsList="nodownload"
            className={playing ? 'replay' : ''}
            controls
            ref={audio}
            onEnded={stop}
          />
          <div className="tools transcriptTools">
            <input
              value={query}
              aria-label="搜索对话"
              placeholder="搜索识别文字和回复"
              onChange={(e) => {
                follow.current = true
                setQuery(e.target.value)
              }}
            />
            <span className="count">{lines.length} 条</span>
          </div>
          <div
            className="transcript"
            tabIndex={0}
            ref={timeline}
            onScroll={(e) => {
              const el = e.currentTarget
              follow.current = el.scrollHeight - el.clientHeight - el.scrollTop < 8
            }}
          >
            {lines.length ? (
              lines.map((line, i) => (
                <div key={i}>
                  <time>{(line.ms / 1000).toFixed(3)}</time>
                  <b>{line.kind}</b>
                  <span>{line.text}</span>
                </div>
              ))
            ) : (
              <p>{query ? '没有匹配的对话' : '暂无字幕，平台返回识别文字或播报文本后显示。'}</p>
            )}
          </div>
          <p className="recordFoot" role="status">
            {note || '时间与设备日志对齐。最多 500 条，退出应用后清除。'}
          </p>
        </>
      ) : (
        <div className="recordEmpty">
          <AudioLines />
          <strong>{planned ? '下一次连接会自动开始记录' : '对照听原声，定位识别和播放问题'}</strong>
          <span>
            {!idle && !online
              ? '请先结束试机或完成连接。'
              : '记录只保留在内存中，单独导出后才会保存。'}
          </span>
        </div>
      )}
    </>
  )
}
