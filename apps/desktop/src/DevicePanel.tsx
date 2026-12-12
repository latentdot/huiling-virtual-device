import { useState, useRef, type ButtonHTMLAttributes, type CSSProperties } from 'react'
import {
  Pencil,
  Copy,
  AudioLines,
  Mic,
  Minus,
  Plus,
  Volume2,
  VolumeX,
  Square,
  RotateCcw,
  Rotate3d,
  Check,
} from 'lucide-react'
import { materials, type Finish } from './shell'
import { useModel } from './useModel'
import './device.css'

type Props = {
  mac: string
  editMac?: () => void
  report: (message: string) => void
  ending: boolean
  state: string
  level: number
  output: number
  volume: number
  ptt: string
  press: ButtonHTMLAttributes<HTMLButtonElement>
  changeVolume: (n: number) => void
}

function Expression({ state, level, output }: Pick<Props, 'state' | 'level' | 'output'>) {
  const busy = ['checking', 'connecting', 'opening', 'waiting', 'waking', 'arming'].includes(state)
  return (
    <div className="glass" aria-hidden="true">
      <div className="eyes">
        <b />
        <b />
      </div>
      {busy ? (
        <div className="thought">
          <i />
          <i />
          <i />
        </div>
      ) : state === 'listening' ? (
        <div className="voiceLine">
          {[0.25, 0.5, 0.36, 0.74, 1, 0.55, 0.8, 0.4, 0.24].map((height, i) => (
            <i key={i} style={{ height: 4 + height * level * 0.32 + 'em' }} />
          ))}
        </div>
      ) : state === 'playing' ? (
        <div
          className="speaking"
          style={{ '--mouth': 0.22 + Math.min(1.24, Math.sqrt(output / 50)) } as CSSProperties}
        />
      ) : (
        <svg className="smile" viewBox="0 0 48 23">
          <path
            d="M5 5 C10 22 38 22 43 5"
            fill="none"
            stroke="currentColor"
            strokeWidth="6.5"
            strokeLinecap="round"
          />
        </svg>
      )}
    </div>
  )
}

export function DevicePanel({
  mac,
  editMac,
  report,
  ending,
  state,
  level,
  output,
  volume,
  ptt,
  press,
  changeVolume,
}: Props) {
  const model = useModel()
  const [copied, setCopied] = useState('')
  async function copy() {
    try {
      await navigator.clipboard.writeText(mac)
      setCopied(mac)
      setTimeout(() => setCopied(''), 1600)
    } catch {
      report('复制失败，请检查剪贴板权限。')
    }
  }
  const previous = useRef(75)
  const mute = () => {
    if (volume > 0) previous.current = volume
    changeVolume(volume ? 0 : previous.current)
  }
  return (
    <section className={'stage ' + state} aria-label="虚拟设备" data-finish={model.finish}>
      <div className="notation">
        <div className="macTools">
          {mac ? (
            <>
              <button
                title="复制虚拟设备 MAC 地址"
                aria-label="复制虚拟设备 MAC 地址"
                onClick={copy}
              >
                MAC <code>{mac}</code>
                {copied === mac ? <Check /> : <Copy />}
              </button>
              {editMac && (
                <button
                  aria-label="管理 MAC 地址"
                  title="修改、生成或切换 MAC 地址"
                  onClick={editMac}
                >
                  <Pencil />
                </button>
              )}
            </>
          ) : (
            <span>填写地址后显示设备 MAC</span>
          )}
        </div>
        <div role="group" aria-label="机身颜色" className="finishes">
          {(Object.keys(materials) as Finish[]).map((key) => (
            <button
              key={key}
              data-finish={key}
              title={materials[key].name}
              aria-label={materials[key].name}
              aria-pressed={key === model.finish}
              onClick={() => model.paint(key)}
            >
              {key === model.finish && <Check />}
            </button>
          ))}
        </div>
      </div>
      <div className="scene">
        <div className="ringMask" aria-hidden="true">
          <div className="ripples">
            <i />
            <i />
            <i />
          </div>
        </div>
        <div className="shadow" />
        <div
          ref={model.frame}
          className="instrument"
          role="group"
          tabIndex={0}
          aria-label="虚拟设备，拖动或使用方向键旋转，双击或按 Home 复位"
          {...model.rotate}
        >
          <canvas width={1300} height={1240} ref={model.canvas} aria-hidden="true" />
          <div className="front">
            <div className="sensor" />
            <Expression state={state} level={level} output={output} />
            <div className="grille" />
            <div className="keys">
              <button
                aria-label="减小音量"
                disabled={volume === 0}
                onClick={() => changeVolume(volume - 5)}
              >
                <Minus />
              </button>
              <button
                key={ending ? 'end' : state === 'playing' ? 'cut' : 'mic'}
                aria-label={ptt}
                className={'mic' + (ending ? ' ending' : '')}
                title={ptt}
                {...press}
              >
                {ending ? (
                  <Square fill="currentColor" />
                ) : state === 'playing' ? (
                  <AudioLines />
                ) : (
                  <Mic />
                )}
              </button>
              <button
                aria-label="增大音量"
                disabled={volume === 100}
                onClick={() => changeVolume(volume + 5)}
              >
                <Plus />
              </button>
            </div>
          </div>
        </div>
      </div>
      <div className="stageFoot">
        <div className="volume">
          <button
            title={volume ? '静音' : '取消静音'}
            aria-label={volume ? '静音' : '取消静音'}
            onClick={mute}
          >
            {volume ? <Volume2 /> : <VolumeX />}
          </button>
          <input
            aria-label="音量"
            value={volume}
            onChange={(e) => changeVolume(+e.target.value)}
            type="range"
            min="0"
            max="100"
            style={{ '--progress': volume + '%' } as CSSProperties}
          />
          <span>{volume}%</span>
        </div>
        <button className="rotateHint" disabled={!model.tilted} onClick={model.reset}>
          {model.tilted ? (
            <>
              <RotateCcw />
              视角复位
            </>
          ) : (
            <>
              <Rotate3d />
              拖动旋转
            </>
          )}
        </button>
      </div>
    </section>
  )
}
