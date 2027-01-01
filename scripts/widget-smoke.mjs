// node scripts/widget-smoke.mjs "/path/to/Hover.app/Contents/MacOS/reflexdesk"
// Start and restart the real widget on the same disposable, offline profile.
import { spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

export function outcome(run, receipt, id) {
  if (run.error?.code === 'ETIMEDOUT') return 'timeout'
  if (run.error || run.signal || receipt?.id !== id || receipt.surface !== 'widget-probe' ||
      !Number.isSafeInteger(receipt.elapsed_ms) || receipt.elapsed_ms < 0) return 'failed'
  if (run.status === 3 && receipt.status === 'unavailable') return 'unavailable'
  return run.status === 0 && receipt.elapsed_ms >= 250 && receipt.status === 'ready' ? 'ready' : 'failed'
}

function launch(binary, dir) {
  // Do not bring a test window forward over another running Hover.
  const idle = spawnSync('/usr/bin/pgrep', ['-x', 'reflexdesk'], { stdio: 'ignore', timeout: 2000 })
  if (idle.status !== 1) return { status: 'unavailable' }
  const id = randomUUID()
  const file = join(dir, id + '.json')
  const env = { HOVER_DATA_DIR: dir, HOVER_SMOKE_WIDGET: id, HOVER_SMOKE_FILE: file, HOVER_SMOKE_EXIT: '1' }
  for (const name of ['PATH', 'HOME', 'TMPDIR', 'LANG']) if (process.env[name]) env[name] = process.env[name]
  const run = spawnSync(binary, [], { env, timeout: 15000, killSignal: 'SIGKILL', stdio: 'ignore' })
  let receipt
  try { receipt = JSON.parse(readFileSync(file, 'utf8')) } catch {}
  const status = outcome(run, receipt, id)
  return { status, elapsed_ms: status === 'ready' ? receipt.elapsed_ms : undefined }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.platform !== 'darwin' || process.argv.length !== 3) throw Error('Expected a macOS executable')
  const dir = mkdtempSync(join(tmpdir(), 'hover-widget-'))
  try {
    writeFileSync(join(dir, 'settings.json'), JSON.stringify({
      local_only: true, vessel: 'local', voice: 'text', reflex: false, onboarded: true,
      screen: false, pixels: false, control_mode: 'drive',
    }))
    for (const stage of ['fresh', 'restart']) {
      const result = launch(resolve(process.argv[2]), dir)
      console.log(JSON.stringify({ stage, ...result }))
      if (result.status !== 'ready') {
        process.exitCode = result.status === 'unavailable' ? 2 : 1
        break
      }
    }
  } finally {
    rmSync(dir, { recursive: true, force: true, maxRetries: 5 })
  }
}
