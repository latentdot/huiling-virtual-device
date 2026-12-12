import { useEffect, useRef, type ButtonHTMLAttributes } from 'react'

// Exactly one pointer or key owns the press. Releasing another key cannot
// terminate a pointer recording. Blur is the unconditional release path.
export function useTalkButton(
  enabled: boolean,
  start: () => void,
  finish: () => void,
): ButtonHTMLAttributes<HTMLButtonElement> {
  const owner = useRef<string | number | null>(null)
  function press(id: string | number) {
    if (!enabled || owner.current !== null) return
    owner.current = id
    start()
  }
  function release(id?: string | number) {
    if (owner.current === null || (id !== undefined && owner.current !== id)) return
    owner.current = null
    finish()
  }

  useEffect(() => {
    if (!enabled) {
      release()
      return
    }
    const keyDown = (e: KeyboardEvent) => {
      if (e.code !== 'Space' || e.repeat || e.metaKey || e.altKey || e.ctrlKey) return
      if (
        e.target instanceof Element &&
        e.target.closest('input,select,button,textarea,[contenteditable]')
      )
        return
      e.preventDefault()
      press(e.code)
    }
    const keyUp = (e: KeyboardEvent) => release(e.code)
    const blur = () => release()
    const hide = () => {
      if (document.hidden) release()
    }
    window.addEventListener('keydown', keyDown)
    window.addEventListener('keyup', keyUp)
    window.addEventListener('blur', blur)
    document.addEventListener('visibilitychange', hide)
    return () => {
      window.removeEventListener('keydown', keyDown)
      window.removeEventListener('keyup', keyUp)
      window.removeEventListener('blur', blur)
      document.removeEventListener('visibilitychange', hide)
    }
  }, [enabled, start, finish])

  return {
    disabled: !enabled,
    onPointerDown(e) {
      if (e.button !== 0 || !e.isPrimary) return
      e.currentTarget.setPointerCapture(e.pointerId)
      press(e.pointerId)
    },
    onPointerUp: (e) => release(e.pointerId),
    onPointerCancel: (e) => release(e.pointerId),
    onLostPointerCapture: (e) => release(e.pointerId),
    onKeyDown(e) {
      if (e.key === ' ' || e.key === 'Enter') {
        e.preventDefault()
        if (!e.repeat) press(e.code)
      }
    },
    onKeyUp: (e) => release(e.code),
    onContextMenu: (e) => e.preventDefault(),
    onBlur: () => release(),
  }
}
