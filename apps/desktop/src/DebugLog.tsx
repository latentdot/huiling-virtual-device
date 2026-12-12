import { version } from '../package.json'
import { memo, useMemo, useState, useRef, useEffect } from 'react'
import { Activity, Check, Copy, Pause, Play, Trash2 } from 'lucide-react'
import './debug.css'

export type Log = { ms: number; module: string; detail: string }
type Props = { logs: Log[]; clear: () => void; setError: (value: string) => void }
const groups: Record<string, string[]> = {
  全部: [],
  音频: ['AUDIO', 'OPUS', 'PLAY', 'BUFFER', 'BARGE', 'MIC', 'VAD'],
  会话: [
    'ROUTE',
    'LINK',
    'WAKE',
    'MODE',
    'LISTEN',
    'DEVICE',
    'RX',
    'TX',
    'OTA',
    'UDP',
    'LOCAL',
    'PASS',
  ],
  异常: ['ERROR', 'WARN'],
}
const Lines = memo(function Lines({ items }: { items: Log[] }) {
  return (
    <>
      {items.map((l, i) => (
        <div key={i}>
          <time>{(l.ms / 1000).toFixed(3)}</time>
          <b className={l.module}>{l.module}</b>
          <span>{l.detail}</span>
        </div>
      ))}
    </>
  )
})
export function DebugLog({ logs, clear, setError }: Props) {
  const [filter, setFilter] = useState('')
  const [group, setGroup] = useState('全部')
  const [pause, setPause] = useState(false)
  const [copied, setCopied] = useState(false)
  const scroll = useRef<HTMLDivElement>(null)
  const visible = useMemo(() => {
    const keyword = filter.trim().toLowerCase()
    const modules = groups[group]
    return logs.filter(
      (l) =>
        (!modules.length || modules.includes(l.module)) &&
        (l.module + ' ' + l.detail).toLowerCase().includes(keyword),
    )
  }, [logs, group, filter])
  useEffect(() => {
    if (!pause && scroll.current) scroll.current.scrollTop = scroll.current.scrollHeight
  }, [visible, pause])
  const timer = useRef<number>(0)
  useEffect(() => () => clearTimeout(timer.current), [])
  async function copy() {
    const data = JSON.stringify({ tool: 'HVD ' + version, events: visible }, null, 2)
    try {
      await navigator.clipboard.writeText(data)
    } catch {
      const el = document.createElement('textarea')
      el.value = data
      document.body.append(el)
      el.select()
      const ok = document.execCommand('copy')
      el.remove()
      if (!ok) {
        setError('复制失败，请手动选择日志')
        return
      }
    }
    setCopied(true)
    clearTimeout(timer.current)
    timer.current = window.setTimeout(() => setCopied(false), 1600)
  }
  return (
    <>
      <div className="tools">
        <input
          aria-label="搜索日志"
          placeholder="搜索模块或事件"
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        <button
          aria-label={pause ? '继续滚动' : '暂停滚动'}
          title={pause ? '自动滚动' : '暂停滚动'}
          onClick={() => setPause(!pause)}
        >
          {pause ? <Play /> : <Pause />}
        </button>
        <button
          aria-label="复制筛选后的脱敏报告"
          disabled={!visible.length}
          title="复制筛选后的脱敏报告"
          onClick={copy}
        >
          {copied ? <Check /> : <Copy />}
        </button>
        <button
          aria-label="清空日志"
          title="清空日志"
          disabled={!logs.length}
          onClick={() => {
            clear()
            setPause(false)
          }}
        >
          <Trash2 />
        </button>
      </div>
      <div className="logFilters" role="group" aria-label="日志类型">
        {Object.keys(groups).map((name) => (
          <button key={name} aria-pressed={name === group} onClick={() => setGroup(name)}>
            {name}
          </button>
        ))}
        {pause && (
          <button className="resume" onClick={() => setPause(false)}>
            回到最新
          </button>
        )}
      </div>
      <div
        className="logs"
        ref={scroll}
        tabIndex={0}
        onWheel={(e) => {
          if (e.deltaY < 0) setPause(true)
        }}
        onScroll={(e) => {
          const el = e.currentTarget
          if (el.scrollTop + el.clientHeight < el.scrollHeight - 4) setPause(true)
        }}
      >
        <Lines items={visible} />
        {visible.length === 0 && (
          <section>
            <Activity />
            {filter || group !== '全部' ? '没有匹配的事件' : '试机或连接后，这里会显示设备事件。'}
          </section>
        )}
      </div>
      <p>显示 {visible.length} 条，最多保留 800 条。复制报告不含对话与音频。</p>
    </>
  )
}
