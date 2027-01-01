import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import test from 'node:test'
import { outcome } from './vision-smoke.mjs'

test('offscreen Vision requires a complete, fresh receipt and clean exit', () => {
  const run = { status: 0 }
  const receipt = {
    id: 'fresh', surface: 'offscreen-vision', status: 'ready', elapsed_ms: 50,
    text_matched: true, box_in_expected_quadrant: true, colour_ok: true, window_onscreen: false,
    square_ok: true, layout_counts_ok: true, plus_ok: true,
  }
  assert.equal(outcome(run, receipt, 'fresh'), 'ready')
  for (const key of Object.keys(receipt)) {
    const incomplete = { ...receipt }
    delete incomplete[key]
    assert.equal(outcome(run, incomplete, 'fresh'), 'failed')
  }
  for (const change of [{ id: 'old' }, { text: 'extra' }, { elapsed_ms: -1 }, { window_onscreen: true },
    { square_ok: false }, { plus_ok: false }, { layout_counts_ok: false }, { text_matched: false }, { colour_ok: false }, { box_in_expected_quadrant: false }]) {
    assert.equal(outcome(run, { ...receipt, ...change }, 'fresh'), 'failed')
  }
  assert.equal(outcome(run, undefined, 'fresh'), 'failed')
  assert.equal(outcome({ status: 3 }, receipt, 'fresh'), 'failed')
  assert.equal(outcome({ ...run, signal: 'SIGKILL' }, receipt, 'fresh'), 'failed')
  assert.equal(outcome({ error: { code: 'ETIMEDOUT' } }, receipt, 'fresh'), 'timeout')
})

test('Vision fixture uses only offscreen drawing and exits before desktop startup', () => {
  const source = path => readFileSync(new URL('../src-rust/' + path, import.meta.url), 'utf8')
  const native = source('native/desktop.m').match(/char \*rd_self_vision_probe\(void\) \{[^]*?\n\}/)[0]
  assert.match(native, /NSBitmapImageRep/)
  assert.match(native, /pointWords\(sample,/)
  assert.match(native, /visionWords\(image,/)
  assert.doesNotMatch(native, /SCShareable|SCScreenshot|CGWindow|CGDisplay|CGRequest|CGPreflight|CGEvent|AXIs|AXUI|NSWorkspace|NSWindow|NSPanel|NSApp|activate|rd_capture/)
  const probe = source('src/shell/vision_probe.rs')
  assert.match(probe, /synthetic_vision\(\)/)
  assert.doesNotMatch(probe, /Runtime|Desktop|Keys|reqwest|TcpStream|tauri::|Command::|bridge::/)
  const start = source('src/shell.rs').split('pub fn run() {')[1]
  assert.match(start, /^\s*let _ = \*STARTED;\s*if std::env::var_os\("HOVER_SMOKE_VISION"\)[^]*?vision_probe::run\(\).is_ok\(\) \{\s*return;\s*\}\s*std::process::exit\(3\);/)
})
