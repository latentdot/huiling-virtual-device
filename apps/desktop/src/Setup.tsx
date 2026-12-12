import {
  AudioLines,
  ArrowRight,
  ArrowLeft,
  Link2,
  X,
  Check,
  BookOpen,
  BookmarkPlus,
  Pencil,
  Plus,
  Shuffle,
  Trash2,
  Search,
  BookmarkCheck,
} from 'lucide-react'
import { type ReactNode, useRef, useState, useEffect } from 'react'
import { invoke } from '@tauri-apps/api/core'
import { type Library, type Page } from './useLibrary'
import './setup.css'

type Props = {
  library: Library
  setError: (v: string) => void
  interrupt: boolean
  setInterrupt: (v: boolean) => void
  platforms: Record<string, string>
  picker: ReactNode
  start: (offline: boolean) => void
}

export function Setup({
  library,
  setError,
  interrupt,
  setInterrupt,
  platforms,
  picker,
  start,
}: Props) {
  const { page, setPage, fill, url, book, request, mac, pending } = library
  const address = useRef<HTMLInputElement>(null)
  const [draft, setDraft] = useState({ name: '', url: '', previous: '' })
  const [value, setValue] = useState('')
  const [remove, setRemove] = useState(false)
  const [search, setSearch] = useState('')
  const [back, setBack] = useState<Page>('home')
  const preset = Object.values(platforms).includes(book.url)
  const name = mac ? book.names[book.url] : ''
  function go(page: Page) {
    setError('')
    setPage(page)
  }
  function edit(raw: string) {
    const saved = book.names[raw]
    setBack(page)
    setDraft({ name: saved || '', url: raw, previous: saved ? raw : '' })
    setRemove(false)
    go('address')
  }
  useEffect(() => {
    if (page === 'identity') setValue(mac)
  }, [page])
  useEffect(() => {
    if (page === 'home') return
    const escape = (e: KeyboardEvent) => {
      if (e.key === 'Escape' && !e.isComposing && !pending) {
        if (remove) setRemove(false)
        else go(page === 'address' ? back : 'home')
      }
    }
    window.addEventListener('keydown', escape)
    return () => window.removeEventListener('keydown', escape)
  }, [page, back, pending, remove])
  const top = (
    <button
      type="button"
      disabled={pending}
      className="back"
      onClick={() => go(page === 'address' ? back : 'home')}
    >
      <ArrowLeft />
      返回
    </button>
  )
  if (page === 'identity')
    return (
      <form
        key="identity"
        className="manage view"
        onSubmit={async (e) => {
          e.preventDefault()
          if (await request({ action: 'select', url, mac: value, previous: book.mac })) go('home')
        }}
      >
        <div className="row">{top}</div>
        <h1>设备身份</h1>
        <p>每个服务端单独保存设备身份。换用新地址可能需要重新绑定，切回历史地址可复用原身份。</p>
        <div className="row editLabel">
          <label htmlFor="mac">虚拟 MAC 地址</label>
          <button
            type="button"
            className="smallLink"
            onClick={() =>
              invoke<string>('random_mac')
                .then(setValue)
                .catch((e) => setError(String(e)))
            }
          >
            <Shuffle />
            随机生成
          </button>
        </div>
        <div className="field">
          <input
            id="mac"
            autoFocus
            autoComplete="off"
            spellCheck={false}
            value={value}
            onChange={(e) => {
              setValue(e.target.value)
              setError('')
            }}
          />
        </div>
        <div className="listTitle">当前服务端的历史地址</div>
        <div className="entryList">
          {[...new Set([book.mac, ...book.history])].map((item) => (
            <button
              type="button"
              key={item}
              className="identityEntry"
              onClick={() => {
                setValue(item)
                setError('')
              }}
              aria-pressed={value === item}
            >
              <code>{item}</code>
              <small>{item === book.mac ? '当前' : ''}</small>
              {value === item && <Check />}
            </button>
          ))}
        </div>
        <button className="primary" disabled={pending || !value.trim()}>
          使用此地址
          <Check />
        </button>
      </form>
    )
  if (page === 'address')
    return (
      <form
        key="address"
        className="manage view"
        onSubmit={async (e) => {
          e.preventDefault()
          if (remove) return
          if (await request({ action: 'save', ...draft })) go('home')
        }}
      >
        <div className="row">
          {top}
          {draft.previous && !remove && (
            <button type="button" className="remove" onClick={() => setRemove(true)}>
              <Trash2 />
              移除收藏
            </button>
          )}
        </div>
        <h1>{draft.previous ? '编辑地址' : '保存地址'}</h1>
        <p>{remove ? '移除后仍可在历史地址里找到原设备。' : '只保存在本机，选择后再点连接。'}</p>
        {remove ? (
          <>
            <strong className="removeName">{draft.name}</strong>
            <button
              type="button"
              className="primary danger"
              onClick={async () => {
                if (await request({ action: 'delete', url: draft.previous })) {
                  setRemove(false)
                  go('list')
                }
              }}
            >
              确认移除收藏
            </button>
            <button type="button" className="secondary" onClick={() => setRemove(false)}>
              取消
            </button>
          </>
        ) : (
          <>
            <label htmlFor="serverName">名称</label>
            <div className="field">
              <input
                autoFocus
                id="serverName"
                placeholder="例如，实验室开发环境"
                autoComplete="off"
                maxLength={40}
                value={draft.name}
                onChange={(e) => setDraft({ ...draft, name: e.target.value })}
              />
            </div>
            <label htmlFor="serverUrl">服务端 OTA 地址</label>
            <div className="field">
              <Link2 />
              <input
                id="serverUrl"
                spellCheck={false}
                autoComplete="off"
                value={draft.url}
                placeholder="https://example.com/xiaozhi/ota/"
                onChange={(e) => setDraft({ ...draft, url: e.target.value })}
              />
            </div>
            <button
              className="primary"
              disabled={pending || !draft.name.trim() || !draft.url.trim()}
            >
              保存并选用
              <Check />
            </button>
          </>
        )}
      </form>
    )
  if (page === 'list') {
    const entries = [...Object.keys(book.names), ...book.recent].filter((key) =>
      (key + ' ' + (book.names[key] || '')).toLowerCase().includes(search.toLowerCase().trim()),
    )
    return (
      <div key="list" className="manage view">
        <div className="row">
          {top}
          <button className="smallLink" onClick={() => edit(mac && !preset && !name ? url : '')}>
            <Plus />
            新增地址
          </button>
        </div>
        <h1>地址簿</h1>
        <div className="field">
          <Search />
          <input
            autoFocus
            aria-label="搜索地址"
            value={search}
            placeholder="搜索名称或地址"
            onChange={(e) => setSearch(e.target.value)}
          />
        </div>
        <div className="entryList addresses">
          {entries.length === 0 ? (
            <p>{search ? '没有匹配的地址' : '点击「新增地址」，保存常用的开发环境。'}</p>
          ) : (
            entries.map((key) => (
              <div className="serverEntry" key={key}>
                <button
                  className="chooseUrl"
                  aria-pressed={key === book.url && !!mac}
                  onClick={() => {
                    fill(key)
                    setPage('home')
                  }}
                >
                  <strong>{book.names[key] || '历史地址'}</strong>
                  <span>{key}</span>
                </button>
                <button
                  title={book.names[key] ? '编辑 ' + book.names[key] : '保存历史地址'}
                  onClick={() => edit(key)}
                >
                  {book.names[key] ? <Pencil /> : <BookmarkPlus />}
                </button>
              </div>
            ))
          )}
        </div>
      </div>
    )
  }
  return (
    <div className="connectForm view" key="connect">
      <h1>连接设备</h1>
      <p>连接后按键唤醒，也可以开启语音唤醒。</p>
      <div className="row editLabel">
        <label htmlFor="url">服务端 OTA 地址</label>
        <button
          className="smallLink"
          onClick={() => {
            setSearch('')
            go('list')
          }}
        >
          <BookOpen />
          地址簿
        </button>
      </div>
      <div className="field urlField">
        <Link2 />
        <input
          id="url"
          ref={address}
          type="url"
          value={url}
          spellCheck={false}
          autoComplete="off"
          onKeyDown={(e) => {
            if (e.key === 'Enter' && !e.nativeEvent.isComposing && !e.repeat) start(false)
          }}
          onChange={(e) => fill(e.target.value)}
          placeholder="https://example.com/xiaozhi/ota/"
        />
        {url && (
          <button
            aria-label="清空地址"
            className="clearUrl"
            onClick={() => {
              fill('')
              address.current?.focus()
            }}
          >
            <X />
          </button>
        )}
      </div>
      <div className="presets">
        {(['huiling', 'official'] as const).map((id) => {
          const title = id === 'huiling' ? '回聆平台' : '小智 AI',
            v = platforms[id]
          return (
            <button
              key={id}
              aria-label={'填入' + title + '地址'}
              disabled={!v}
              aria-pressed={!!mac && book.url === v}
              onClick={() => fill(v)}
            >
              {!!mac && book.url === v && <Check />}
              {title}
            </button>
          )
        })}
        <button
          className="bookmark"
          title={name ? '编辑 ' + name : '保存地址'}
          onClick={() => edit(name ? book.url : mac && !preset ? url : '')}
        >
          {name ? <BookmarkCheck /> : <BookmarkPlus />}
          <span>{name || '保存地址'}</span>
        </button>
      </div>
      {picker}
      <button
        className="bargeSetting voiceSwitch"
        role="switch"
        aria-label="实时打断"
        aria-checked={interrupt}
        onClick={() => setInterrupt(!interrupt)}
      >
        <span>
          <strong>实时打断</strong>
          <small>{interrupt ? '回复时可直接插话' : '可按键打断，开启语音唤醒后也可喊唤醒词'}</small>
        </span>
        <i />
      </button>
      <button className="primary connect" disabled={pending} onClick={() => start(false)}>
        连接设备
        <ArrowRight />
      </button>
      <button className="secondary try" onClick={() => start(true)}>
        <AudioLines />
        本地试机 · 录音回放
      </button>
    </div>
  )
}
