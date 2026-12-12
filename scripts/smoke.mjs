// Exercise the packaged CLI on loopback only. Node 22+, no other test dependencies.
import assert from 'node:assert/strict'
import { execFile, spawn } from 'node:child_process'
import { once } from 'node:events'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { promisify } from 'node:util'

const exe = resolve(process.argv[2] ?? ('target/release/hvd' + (process.platform === 'win32' ? '.exe' : '')))
const run = promisify(execFile)
const dir = await mkdtemp(join(tmpdir(), 'hvd-test-'))
async function command(action, ...args) {
  const { stdout } = await run(exe, [action, '--dir', dir, '--json', ...args], { timeout: 20000 })
  assert.doesNotMatch(stdout, /test-credential|local-demo|012345|Bearer |127\.0\.0\.1|02:([a-f0-9]{2}:){4}/i)
  const report = JSON.parse(stdout)
  assert.equal(report.ok, true)
  return report
}
async function withLab(activation, test) {
  const lab = spawn(exe, ['lab', '--port', '0', ...(activation ? ['--activation'] : [])],
    { stdio: ['ignore', 'pipe', 'inherit'] })
  const exit = once(lab, 'exit')
  try {
    const [banner] = await once(lab.stdout, 'data', { signal: AbortSignal.timeout(8000) })
    const url = banner.toString().trim().split(/\s+/).at(-1)
    assert.match(url, /^http:\/\/127\.0\.0\.1:\d+\/$/)
    await test(url)
  } finally {
    lab.kill()
    await exit
  }
}
try {
  await withLab(true, async url => {
    const p = await command('probe', '--profile', 'pending', '--ota', url)
    assert.equal(p.binding_required, true)
    assert.ok(p.events.every(e => e.module === 'OTA'))
    await assert.rejects(command('doctor', '--profile', 'pending'), e => {
      const r = JSON.parse(e.stdout)
      return e.code === 2 && r.binding_required && r.events.every(event => event.module === 'OTA')
    })
    console.log('PASS pending device stops before activation and handshake')
  })
  await withLab(false, async url => {
    const p = await command('probe', '--ota', url)
    assert.equal(p.binding_required, false)
    assert.equal(p.route, 'mqtt')
    assert.equal((await command('probe', '--legacy')).route, 'ws')
    for (const mode of ['ws', 'mqtt']) {
      const opts = ['--transport', mode]
      assert.equal((await command('doctor', ...opts)).handshake, true)
      const listening = mode === 'ws' ? ['--listen', 'realtime'] : []
      const result = await command('test', ...opts, ...listening, '--sample', 'tone')
      const expected = mode === 'ws' ? 'realtime' : 'manual'
      assert.ok(result.events.some(e => e.module === 'LISTEN' && e.detail === 'mode=' + expected))
      assert.equal(result.audio.tx_frames, 20)
      assert.equal(result.audio.rx_frames, 20)
      assert.equal(result.audio.decoded_samples, 19200)
      assert.ok(result.audio.peak > 0)
      assert.deepEqual(await command('report', '--last', '--format', 'json'), result)
      console.log('PASS', mode, 'handshake, 20 frames, report, redaction')
    }
  })
} finally {
  await rm(dir, { recursive: true, force: true })
}
