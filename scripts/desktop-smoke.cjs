// Run from the repo root after building the frontend, with Playwright available to Node.
// All URLs and Tauri commands are fulfilled in memory. No device or account is used.
const { chromium } = require('playwright')
const fs = require('node:fs')
;(async () => {
  const browser = await chromium.launch({
    executablePath: process.env.CHROME_BIN,
    headless: true,
    args: ['--enable-unsafe-swiftshader'],
  })
  try {
    const page = await browser.newPage()
    await page.route('**/*', (r) => {
      let path = new URL(r.request().url()).pathname
      if (path === '/') path = '/index.html'
      return r.fulfill({ path: 'apps/desktop/dist' + path })
    })

    const assert = require('node:assert/strict')
    fs.mkdirSync('.local', { recursive: true })
    page.setDefaultTimeout(5000)
    const failures = []
    const overflows = []
    page.on('console', (m) => {
      if (['warning', 'error'].includes(m.type())) failures.push(m.text())
    })
    page.on('pageerror', (e) => failures.push(e.message))
    await page.addInitScript(() => {
      window.isTauri = true
      window.devList = ['MacBook Air麦克风', 'Wireless Mic Rx']
      window.acts = []
      window.inputRequests = []
      window.starts = []
      let cb, run
      window.emit = (key, value) => cb({ payload: { key, value, run } })
      window.__TAURI_INTERNALS__ = {
        transformCallback(fn) {
          cb = fn
          return 1
        },
        async invoke(cmd, args) {
          if (cmd === 'platforms')
            return {
              official: 'https://official.example.com/ota/',
              huiling: 'https://example.com/ota/',
            }
          if (cmd === 'library') {
            const { action, url = 'https://example.com/ota/', mac, name, previous } = args.request
            const n = new URL(url).href
            const names = (window.names ??= {}),
              devices = (window.devices ??= {})
            const current =
              n === 'https://example.com/ota/' ? '02:12:34:56:78:90' : '02:21:43:65:87:09'
            if (action === 'save') {
              if (previous) delete names[previous]
              names[n] = name
            }
            if (action === 'delete') delete names[n]
            if (action === 'select')
              devices[n] = [mac, ...(devices[n] || [current]).filter((m) => m !== mac)]
            return {
              url: n,
              mac: devices[n]?.[0] || current,
              history: devices[n] || [current],
              names: { ...names },
              recent: [],
            }
          }
          if (cmd === 'random_mac') return '02:ab:ca:12:34:56'
          if (cmd === 'capture') {
            if (args.action === 'start') window.privateRecord = { active: true, run }
            if (args.action === 'clear') window.privateRecord = null
            if (args.action === 'stop' && window.privateRecord) window.privateRecord.active = false
            const data = window.privateRecord
            return {
              active: false,
              run: null,
              full: false,
              lines: data
                ? [
                    { ms: 1840, kind: '识别', text: '今天杭州的天气怎么样？' },
                    { ms: 2550, kind: '回复', text: '今天杭州多云，出门记得带把伞。' },
                  ]
                : [],
              up: { ms: 2880, hz: 16000, frames: 48 },
              down: { ms: 2040, hz: 24000, frames: 34 },
              ...data,
            }
          }
          if (cmd === 'recording') {
            if (args.save) return new TextEncoder().encode('HVD-test-' + args.kind + '.wav').buffer
            const buffer = new ArrayBuffer(64044)
            const view = new DataView(buffer)
            const tag = (at, s) => new Uint8Array(buffer).set(new TextEncoder().encode(s), at)
            tag(0, 'RIFF')
            tag(8, 'WAVEfmt ')
            tag(36, 'data')
            for (const [a, v] of [
              [4, 64036],
              [16, 16],
              [24, 16000],
              [28, 32000],
              [40, 64000],
            ])
              view.setUint32(a, v, true)
            for (const [a, v] of [
              [20, 1],
              [22, 1],
              [32, 2],
              [34, 16],
            ])
              view.setUint16(a, v, true)
            return buffer
          }
          if (cmd === 'audio_inputs') {
            window.inputRequests.push(args.explicit)
            if (new URL(location.href).searchParams.has('locked')) {
              if (args.explicit) throw '麦克风权限未开启，请检查系统设置。'
              return null
            }
            return {
              devices: window.devList,
              default: 'MacBook Air麦克风',
              output: 'MacBook Air扬声器',
            }
          }
          if (cmd === 'start') {
            window.starts.push(args.options)
            run = args.options.run
            if (args.options.url) {
              if (args.options.record) window.privateRecord = { active: true, run }
              emit('wake', { word: '你好回聆', provided: true, sensitivity: 70 })
              emit('dialogue', { mode: 'realtime', source: '回聆兼容' })
              emit('state', 'standby')
            } else window.emit('state', 'ready')
          }
          if (cmd === 'control') {
            window.acts.push(args)
            if (args.action === 'stop' && window.privateRecord) window.privateRecord.active = false
            if (args.action === 'arm') emit('state', 'armed')
            if (args.action === 'disarm' || args.action === 'end') emit('state', 'standby')
            if (args.action === 'wake' || args.action === 'interrupt') {
              emit('state', 'listening')
              emit('source', args.input)
              emit('meter', { peak: 8400, max: 13288, frames: 35 })
            }
            if (args.action === 'down') {
              emit('state', 'listening')
              emit('source', args.input)
              emit('meter', { peak: 8400, max: 13288, frames: 35 })
            } else if (args.action === 'up') {
              emit('state', 'playing')
            }
          }
          return 1
        },
      }
    })
    const check = async (name) => {
      await page.waitForTimeout(460)
      const overflow = await page.evaluate(() =>
        [...document.querySelectorAll('main,aside,body,.tools,.logFilters')].map((el) => [
          el.tagName,
          el.scrollWidth - el.clientWidth,
          el.scrollHeight - el.clientHeight,
        ]),
      )
      console.log(name, JSON.stringify(overflow.filter(([tag, w, h]) => w > 0 || h > 0)))
      await page.screenshot({ path: '.local/ui40-' + name + '.png' })
      if (!overflow.every(([, w, h]) => w <= 1 && h <= 1)) overflows.push(name)
    }
    for (const [width, height] of [
      [1152, 735],
      [880, 598],
    ]) {
      await page.setViewportSize({ width, height })
      await page.goto('http://localhost/')
      const mic = page.getByLabel('麦克风', { exact: true })
      await mic.selectOption('Wireless Mic Rx')
      await check('home' + width)
      const button = (name) => page.getByRole('button', { name, exact: true })
      const shell = page.locator('.instrument')
      assert.equal(await shell.evaluate((e) => e.classList.contains('flat')), false)
      await button('雾蓝').click()
      const box = await shell.boundingBox()
      await page.mouse.move(box.x + box.width * 0.4, box.y + box.height * 0.32)
      await page.mouse.down()
      await page.mouse.move(box.x + box.width * 0.82, box.y + box.height * 0.55, { steps: 12 })
      await page.mouse.up()
      await button('视角复位').waitFor()
      await check('turn' + width)
      await button('视角复位').click()
      await page.waitForFunction(
        () => document.querySelector('.instrument').style.getPropertyValue('--yaw') === '-19deg',
      )
      await shell.press('ArrowRight')
      await button('视角复位').waitFor()
      await shell.press('Home')
      await button('瓷白').click()
      await button('减小音量').click()
      await button('静音').click()
      const level = page.getByRole('slider', { name: '音量' })
      assert.equal(await level.inputValue(), '0')
      await button('取消静音').click()
      assert.equal(await level.inputValue(), '70')
      await button('增大音量').click()
      assert.equal(await level.inputValue(), '75')
      await button('填入小智 AI地址').click()
      assert.ok((await page.locator('#url').inputValue()).includes('official.example'))
      assert.deepEqual(await page.evaluate(() => window.starts), [])
      await button('清空地址').click()
      await button('连接设备').click()
      await page.getByRole('alert').waitFor()
      await check('validation' + width)
      await page.locator('#url').fill('http://localhost:8080/xiaozhi/ota/')
      await button('保存地址').click()
      await page.locator('#serverName').fill('实验室开发环境')
      await button('保存并选用').click()
      await button('地址簿').click()
      await check('book' + width)
      await page.getByTitle('编辑 实验室开发环境').click()
      await page.locator('#serverName').fill('本地测试')
      await page.locator('#serverUrl').fill('http://localhost:9080/xiaozhi/ota/')
      await button('保存并选用').click()
      await button('填入小智 AI地址').click()
      await button('地址簿').click()
      await page.getByLabel('搜索地址').fill('9080')
      await page.getByText('本地测试').click()
      assert.match(await page.locator('#url').inputValue(), /9080/)
      await button('管理 MAC 地址').click()
      await button('随机生成').click()
      await button('使用此地址').click()
      await button('管理 MAC 地址').click()
      await check('identity' + width)
      await page.getByText('02:21:43:65:87:09', { exact: true }).click()
      await button('使用此地址').click()
      assert.equal(await page.locator('.macTools code').textContent(), '02:21:43:65:87:09')
      await button('本地测试').click()
      await button('移除收藏').click()
      await button('确认移除收藏').click()
      await page.getByText('新增地址').waitFor()
      await page.keyboard.press('Escape')
      const barge = page.getByRole('switch', { name: '实时打断' })
      await barge.click()
      assert.equal(await barge.getAttribute('aria-checked'), 'false')
      await barge.click()
      assert.deepEqual(await page.evaluate(() => window.starts), [])
      await page.getByText('本地试机 · 录音回放').click()
      const ptt = page.locator('.talk')
      await ptt.waitFor()
      await check('ready' + width)
      await ptt.hover()
      await page.mouse.down()
      await page.keyboard.press('Space')
      await check('live' + width)
      assert.equal(await mic.isDisabled(), true)
      await page.mouse.move(50, 55)
      await page.mouse.up()
      await page.waitForFunction(() => window.acts.length === 2)
      const cmds = await page.evaluate(() => window.acts)
      assert.equal(cmds[0].input, 'Wireless Mic Rx')
      assert.equal(cmds[1].action, 'up')
      await page.evaluate(() => {
        emit('state', 'ready')
        window.devList = []
      })
      await page.getByRole('button', { name: '刷新' }).click()
      await page.getByText(/所选麦克风已断开/).waitFor()
      assert.equal(await mic.inputValue(), 'Wireless Mic Rx')
      await check('missing' + width)
      assert.ok(await ptt.isDisabled())
      await page.evaluate(() => {
        window.devList = ['Wireless Mic Rx']
      })
      await page.getByRole('button', { name: '刷新' }).click()
      await page.locator('h1').click()
      await page.keyboard.down('Space')
      await page.waitForFunction(() => window.acts.length === 3)
      await page.evaluate(() => window.dispatchEvent(new Event('blur')))
      await page.keyboard.up('Space')
      await page.waitForTimeout(130)
      assert.deepEqual(await page.evaluate(() => window.acts.map((a) => a.action)), [
        'down',
        'up',
        'down',
        'up',
      ])
      await page.getByText('调试台').click()
      await page.getByText('设备日志').waitFor()
      await page.evaluate(() => {
        for (const [ms, module, detail] of [
          [15, 'MIC', '指定输入'],
          [300, 'PLAY', '模拟播放'],
          [320, 'WARN', '测试警告'],
        ])
          emit('log', { ms, module, detail })
      })
      await check('debug' + width)
      await button('音频').click()
      assert.equal(await page.locator('.logs>div').count(), 2)
      await button('异常').click()
      await page.getByText('测试警告').waitFor()
      await button('全部').click()
      await page.getByText('设备体验').click()
      await page.getByText('结束试机').click()
      await page.getByRole('heading', { name: '连接设备' }).waitFor()
      await button('填入回聆平台地址').click()
      await page.getByRole('button', { name: '连接设备', exact: true }).click()
      await page.getByRole('heading', { name: '待唤醒' }).waitFor()
      await check('standby' + width)
      const opts = await page.evaluate(() => window.starts.at(-1))
      assert.equal(opts.record, false)
      assert.equal(opts.interrupt, true)
      assert.equal(opts.mac, '02:12:34:56:78:90')
      assert.ok(!('listen' in opts || 'legacy' in opts || 'mode' in opts))
      await button('调试台').click()
      await button('对话与音频').click()
      await button('开始记录').click()
      await button('停止记录').waitFor()
      await check('private' + width)
      assert.equal(await button('回放上行').isDisabled(), true)
      await button('设备日志').click()
      assert.equal(await page.getByText('今天杭州的天气怎么样？').count(), 0)
      await button('设备体验').click()
      assert.equal(await page.locator('#wakeWord').inputValue(), '你好回聆')
      await page.locator('#wakeWord').fill('你好小智')
      await page.getByRole('switch').click()
      await check('armed' + width)
      assert.ok(await mic.isDisabled())
      assert.equal(await page.evaluate(() => window.acts.at(-1).word), '你好小智')
      await page.getByRole('switch').click()
      await page.locator('.keys .mic').click()
      await check('listen' + width)
      await page.evaluate(() => {
        emit('state', 'playing')
        emit('speaker', 42)
        emit('text', '早上好，今天想聊点什么？')
      })
      await check('duplex' + width)
      const opening = () =>
        page.locator('.speaking').evaluate((el) => Number(el.style.getPropertyValue('--mouth')))
      const loud = await opening()
      await page.evaluate(() => emit('speaker', 0))
      await page.waitForFunction(
        () => Number(document.querySelector('.speaking').style.getPropertyValue('--mouth')) < 0.3,
      )
      assert.ok(loud > (await opening()))
      await page.evaluate(() => emit('duck', true))
      await page.getByText(/听到你在说话/).waitFor()
      await check('duck' + width)
      await page.evaluate(() => emit('duck', false))
      await page.getByText(/听到你在说话/).waitFor({ state: 'hidden' })
      assert.equal(await page.locator('.monitor.live').count(), 1)
      await page.getByRole('button', { name: '打断回复', exact: true }).click()
      await page.getByRole('heading', { name: '聆听中' }).waitFor()
      await page.evaluate(() => {
        emit('dialogue', { mode: 'auto', source: '平台下发' })
        emit('state', 'playing')
      })
      await check('half' + width)
      assert.equal(await page.locator('.monitor.live').count(), 1)
      await page.locator('.keys .mic').click()
      await page.getByRole('heading', { name: '聆听中' }).waitFor()
      assert.equal(await page.evaluate(() => window.acts.at(-1).action), 'interrupt')
      await page.locator('.talk').click()
      await page.getByRole('heading', { name: '待唤醒' }).waitFor()
      await page.evaluate(() =>
        emit('notice', '所选麦克风已断开。已退出对话，可重新唤醒或检查连接设置。'),
      )
      await check('notice' + width)
      assert.deepEqual(await page.evaluate(() => window.acts.slice(-6).map((a) => a.action)), [
        'arm',
        'disarm',
        'wake',
        'interrupt',
        'interrupt',
        'end',
      ])
      await page.getByText('断开设备').click()
      await button('调试台').click()
      await button('对话与音频').click()
      await button('导出时间线').waitFor()
      await button('回放下行').click()
      await page.waitForFunction(() => document.querySelector('audio')?.currentTime > 0)
      await button('回放下行').click()
      await button('导出上行 WAV').click()
      await page.getByText(/已保存到下载目录/).waitFor()
      await check('privateDone' + width)
      await button('清除记录').click()
      await button('确认清除').click()
      await button('下次连接时记录').click()
      await button('返回设备体验').click()
      await barge.click()
      await button('连接设备').click()
      assert.equal(await page.evaluate(() => window.starts.at(-1).interrupt), false)
      assert.equal(await page.evaluate(() => window.starts.at(-1).record), true)
      await page.locator('.keys .mic').click()
      await page.evaluate(() => emit('state', 'playing'))
      await page.getByText(/可按键打断，播完自动聆听/).waitFor()
      assert.equal(await page.locator('.monitor.live').count(), 0)
      await button('断开设备').click()
      await barge.click()
      await page.reload()
      await page.waitForFunction(
        () => document.querySelector('#microphone')?.value === 'Wireless Mic Rx',
      )
    }
    await page.goto('http://localhost/?locked')
    await page.getByText('授权查看设备').waitFor()
    await page.evaluate(() => {
      for (let i = 0; i < 5; i++) window.dispatchEvent(new Event('focus'))
    })
    await page.waitForTimeout(5200)
    assert.deepEqual(await page.evaluate(() => window.inputRequests), [false])
    await page.getByText('授权查看设备').click()
    await page.getByText(/麦克风权限未开启/).waitFor()
    await page.evaluate(() => window.dispatchEvent(new Event('focus')))
    assert.deepEqual(await page.evaluate(() => window.inputRequests), [false, true])
    await check('denied880')
    await page.emulateMedia({ reducedMotion: 'reduce' })
    await page.addInitScript(() => {
      const original = HTMLCanvasElement.prototype.getContext
      HTMLCanvasElement.prototype.getContext = function (type, ...args) {
        return type === 'webgl' ? null : original.call(this, type, ...args)
      }
    })
    await page.goto('http://localhost/')
    await page.locator('.instrument.flat').waitFor()
    await page.getByRole('button', { name: '石墨灰' }).click()
    await check('fallback880')
    await page.getByText('本地试机 · 录音回放').click()
    await page.locator('.keys .mic').click()
    await page.waitForFunction(() => window.acts.length === 2)
    assert.deepEqual(await page.evaluate(() => window.acts.map((a) => a.action)), ['down', 'up'])
    await page.reload()
    await page.locator('.stage[data-finish=graphite]').waitFor()
    console.log({ overflows, failures })
    assert.deepEqual(overflows, [])
    assert.deepEqual(failures, [])
    console.log(
      'PASS wake, mode switch, interruption, standby, input choice, drag release, hot unplug, blur, keyboard, restore',
    )
  } finally {
    await browser.close()
  }
})()
