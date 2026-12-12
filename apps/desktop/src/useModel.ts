import { useLayoutEffect, useRef, useState, type HTMLAttributes } from 'react'
import { createShell, materials, original, type Finish, type View } from './shell'

const preference = 'hvd.device.finish'
function savedFinish(): Finish {
  try {
    const value = localStorage.getItem(preference)
    if (value && Object.hasOwn(materials, value)) return value as Finish
  } catch {
    /* Session-only if storage is unavailable. */
  }
  return 'porcelain'
}

function clamp(v: number, min: number, max: number) {
  return Math.min(max, Math.max(min, v))
}

export function useModel() {
  const [finish, setFinish] = useState<Finish>(savedFinish)
  const [tilted, setTilted] = useState(false)
  const frame = useRef<HTMLDivElement>(null)
  const canvas = useRef<HTMLCanvasElement>(null)
  const move = useRef<(next: View, animate?: boolean) => void>(() => {})
  const redraw = useRef(() => {})
  const view = useRef(original)
  const color = useRef(finish)
  const drag = useRef<{ pointer: number; x: number; y: number; origin: View } | null>(null)

  useLayoutEffect(() => {
    const el = frame.current!,
      layer = canvas.current!
    let model: ReturnType<typeof createShell>
    let target = view.current,
      raf = 0,
      last = 0
    const reduce = matchMedia('(prefers-reduced-motion: reduce)')
    function draw() {
      const { pitch, yaw } = view.current
      el.style.setProperty('--pitch', pitch + 'deg')
      el.style.setProperty('--yaw', yaw + 'deg')
      model?.draw(view.current, color.current)
    }
    redraw.current = draw
    function render(time: number) {
      raf = 0
      const f = 1 - Math.exp(-Math.min(40, time - last) / 72)
      last = time
      const { pitch, yaw } = view.current
      const dx = target.yaw - yaw,
        dy = target.pitch - pitch
      if (reduce.matches || Math.abs(dx) + Math.abs(dy) < 0.08) {
        view.current = target
      } else {
        view.current = { pitch: pitch + dy * f, yaw: yaw + dx * f }
        raf = requestAnimationFrame(render)
      }
      draw()
    }
    move.current = (next, animate = false) => {
      target = { yaw: clamp(next.yaw, -53, 53), pitch: clamp(next.pitch, -27, 20) }
      if (!animate || reduce.matches) view.current = target
      if (!raf) {
        last = performance.now()
        raf = requestAnimationFrame(render)
      }
      setTilted(Math.abs(target.yaw - original.yaw) + Math.abs(target.pitch - original.pitch) > 0.1)
    }
    function restore() {
      model = createShell(layer)
      el.classList.toggle('flat', !model)
      draw()
    }
    function lost(e: Event) {
      e.preventDefault()
      model = undefined
      el.classList.add('flat')
    }
    layer.addEventListener('webglcontextlost', lost)
    layer.addEventListener('webglcontextrestored', restore)
    restore()
    return () => {
      cancelAnimationFrame(raf)
      layer.removeEventListener('webglcontextlost', lost)
      layer.removeEventListener('webglcontextrestored', restore)
      model?.dispose()
    }
  }, [])

  function paint(value: Finish) {
    setFinish(value)
    color.current = value
    redraw.current()
    try {
      localStorage.setItem(preference, value)
    } catch {
      /* Keep the current color. */
    }
  }
  const reset = () => move.current(original, true)
  const rotate: HTMLAttributes<HTMLDivElement> = {
    onPointerDown(e) {
      if (!e.isPrimary || e.button !== 0 || (e.target as Element).closest('button')) return
      e.currentTarget.focus({ preventScroll: true })
      drag.current = { pointer: e.pointerId, x: e.clientX, y: e.clientY, origin: view.current }
      e.currentTarget.setPointerCapture(e.pointerId)
      e.currentTarget.dataset.drag = 'true'
    },
    onPointerMove(e) {
      const d = drag.current
      if (!d || d.pointer !== e.pointerId) return
      move.current({
        yaw: d.origin.yaw + (e.clientX - d.x) * 0.35,
        pitch: d.origin.pitch - (e.clientY - d.y) * 0.29,
      })
    },
    onLostPointerCapture(e) {
      if (drag.current?.pointer === e.pointerId) {
        drag.current = null
        delete e.currentTarget.dataset.drag
      }
    },
    onDoubleClick(e) {
      if (!(e.target as Element).closest('button')) reset()
    },
    onKeyDown(e) {
      if (e.target !== e.currentTarget) return
      const { pitch, yaw } = view.current
      switch (e.key) {
        case 'ArrowLeft':
          move.current({ pitch, yaw: yaw - 8 })
          break
        case 'ArrowRight':
          move.current({ pitch, yaw: yaw + 8 })
          break
        case 'ArrowUp':
          move.current({ yaw, pitch: pitch + 5 })
          break
        case 'ArrowDown':
          move.current({ yaw, pitch: pitch - 5 })
          break
        case 'Home':
          reset()
          break
        default:
          return
      }
      e.preventDefault()
    },
  }
  return { frame, canvas, finish, tilted, reset, rotate, paint }
}
