import { invoke, isTauri } from '@tauri-apps/api/core'
import { useEffect, useRef, useState } from 'react'

type Book = {
  url: string
  mac: string
  history: string[]
  names: Record<string, string>
  recent: string[]
}
type Request = {
  action: 'init' | 'preview' | 'save' | 'delete' | 'select'
  url?: string
  name?: string
  previous?: string
  mac?: string
}
export type Page = 'home' | 'list' | 'address' | 'identity'

export function useLibrary(report: (message: string) => void) {
  const [url, setUrl] = useState('')
  const [page, setPage] = useState<Page>('home')
  const [book, setBook] = useState<Book>({ url: '', mac: '', history: [], names: {}, recent: [] })
  const [pending, setPending] = useState(false)
  const cache = useRef(new Map<string, string>())
  const serial = useRef(0)
  async function request(r: Request, quiet = false) {
    const seq = ++serial.current
    setPending(true)
    if (!quiet) report('')
    try {
      const next = await invoke<Book>('library', { request: r })
      if (serial.current !== seq) return
      if (!next.history.length) next.mac = cache.current.get(next.url) ?? next.mac
      cache.current.set(next.url, next.mac)
      setBook(next)
      if (r.action !== 'preview') setUrl(next.url)
      return next
    } catch (e) {
      if (!quiet && serial.current === seq) report(String(e))
    } finally {
      if (serial.current === seq) setPending(false)
    }
  }
  useEffect(() => {
    if (isTauri()) void request({ action: 'init' })
  }, [])
  function fill(value: string) {
    report('')
    setUrl(value)
    if (!value.trim()) {
      serial.current++
      setPending(false)
      return
    }
    if (isTauri()) void request({ action: 'preview', url: value }, true)
  }
  let match = false
  try {
    match = new URL(url).href === book.url
  } catch {
    /* incomplete URL */
  }
  const mac = match && !pending ? book.mac : ''
  return { url, fill, mac, page, setPage, book, pending, request }
}
export type Library = ReturnType<typeof useLibrary>
