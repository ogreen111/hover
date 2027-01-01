// Run the installed binary's offscreen fixture on a disposable offline profile.
import { spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { isDeepStrictEqual } from 'node:util'

export function outcome(run, receipt, id) {
  if (run.error?.code === 'ETIMEDOUT') return 'timeout'
  if (run.error || run.signal || run.status !== 0 ||
      !Number.isSafeInteger(receipt?.elapsed_ms) || receipt.elapsed_ms < 0) return 'failed'
  return isDeepStrictEqual(receipt, {
    id, surface: 'offscreen-vision', status: 'ready', elapsed_ms: receipt.elapsed_ms,
    text_matched: true, box_in_expected_quadrant: true, colour_ok: true, window_onscreen: false,
    square_ok: true, layout_counts_ok: true, plus_ok: true,
  }) ? 'ready' : 'failed'
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  if (process.platform !== 'darwin' || process.argv.length !== 3) throw Error('Expected a macOS executable')
  const binary = resolve(process.argv[2])
  // Older builds would ignore the switch and launch the ordinary desktop.
  if (!readFileSync(binary).includes('HOVER_SMOKE_VISION')) throw Error('Vision probe missing')
  const dir = mkdtempSync(join(tmpdir(), 'hover-vision-'))
  try {
    writeFileSync(join(dir, 'settings.json'), JSON.stringify({
      local_only: true, vessel: 'local', voice: 'text', reflex: false, onboarded: true,
      screen: false, pixels: false, control_mode: 'drive',
    }))
    const id = randomUUID()
    const file = join(dir, id + '.json')
    const env = { HOVER_DATA_DIR: dir, HOVER_SMOKE_VISION: id, HOVER_SMOKE_FILE: file, HOVER_SMOKE_EXIT: '1' }
    for (const name of ['PATH', 'HOME', 'TMPDIR', 'LANG']) if (process.env[name]) env[name] = process.env[name]
    const run = spawnSync(binary, [], { env, timeout: 75000, killSignal: 'SIGKILL', stdio: 'ignore' })
    let receipt
    try { receipt = JSON.parse(readFileSync(file, 'utf8')) } catch {}
    const status = outcome(run, receipt, id)
    console.log(JSON.stringify({ surface: 'offscreen-vision', status, elapsed_ms: status === 'ready' ? receipt.elapsed_ms : undefined }))
    if (status !== 'ready') process.exitCode = 1
  } finally {
    rmSync(dir, { recursive: true, force: true, maxRetries: 5 })
  }
}
