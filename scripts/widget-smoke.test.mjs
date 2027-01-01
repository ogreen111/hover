import test from 'node:test'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import assert from 'node:assert/strict'
import { probeWidget } from '../public/startup-probe.js'
import { outcome } from './widget-smoke.mjs'

function fixture() {
  const node = {
    matches: () => false,
    closest: () => null,
    checkVisibility: () => true,
    getBoundingClientRect: () => ({ x: 10, y: 8, width: 32, height: 32 }),
    contains: hit => hit === node,
  }
  const doc = {
    visibilityState: 'visible',
    body: { dataset: { ready: 'true' } },
    documentElement: { clientWidth: 424, clientHeight: 52 },
    querySelectorAll: () => [node],
    elementFromPoint: (x, y) => x === 26 && y === 24 ? node : null,
  }
  return { doc, node }
}

test('the widget needs two stable reads and two responsive native checks', async () => {
  const { doc } = fixture()
  let pings = 0
  assert.equal(await probeWidget(doc, async () => ++pings <= 2), 'ready')
  assert.equal(pings, 2)
  pings = 0
  assert.equal(await probeWidget(doc, async () => ++pings === 1), 'unavailable')
  const { doc: moved, node } = fixture()
  let x = 0
  moved.elementFromPoint = () => node
  node.getBoundingClientRect = () => ({ x: ++x, y: 4, width: 40, height: 32 })
  assert.equal(await probeWidget(moved, async () => true), 'failed')
})

test('hidden desktop is unavailable and incomplete or obstructed controls fail', async () => {
  const { doc } = fixture()
  doc.visibilityState = 'hidden'
  assert.equal(await probeWidget(doc, async () => true), 'unavailable')
  for (const change of [
    d => { d.querySelectorAll = () => [] },
    (d, n) => { d.querySelectorAll = () => [n, n] },
    d => { d.elementFromPoint = () => ({}) },
    d => { d.body.dataset.ready = 'failed' },
    (_, n) => { n.checkVisibility = () => false },
    (_, n) => { n.matches = () => true },
    (_, n) => { n.readOnly = true },
    (_, n) => { n.closest = () => ({}) },
    (_, n) => { n.getBoundingClientRect = () => ({ x: 25, y: 23, width: 2, height: 2 }) },
    d => { d.documentElement.clientHeight = 30 },
  ]) {
    const { doc, node } = fixture()
    change(doc, node)
    assert.equal(await probeWidget(doc, async () => true), 'failed')
  }
})

test('a stale, absent, early or wrong-surface receipt cannot pass even on exit zero', () => {
  const receipt = { id: 'now', surface: 'widget-probe', status: 'ready', elapsed_ms: 500 }
  assert.equal(outcome({ status: 0 }, receipt, 'now'), 'ready')
  for (const bad of [null, { ...receipt, id: 'old' }, { ...receipt, surface: 'console' },
    { ...receipt, elapsed_ms: 20 }, { ...receipt, status: 'failed' }]) {
    assert.equal(outcome({ status: 0 }, bad, 'now'), 'failed')
  }
  assert.equal(outcome({ status: 3 }, receipt, 'now'), 'failed')
  assert.equal(outcome({ status: 3 }, { ...receipt, status: 'unavailable' }, 'now'), 'unavailable')
  assert.equal(outcome({ error: { code: 'ETIMEDOUT' } }, receipt, 'now'), 'timeout')
})

test('the document guard cancels edits and submissions before any page handler', () => {
  const listeners = new Map()
  const window = {
    addEventListener(type, block, options) {
      assert.equal(options.capture, true)
      assert.equal(options.passive, false)
      listeners.set(type, block)
    },
  }
  runInNewContext(readFileSync(new URL('../src-rust/src/shell/widget_probe.js', import.meta.url), 'utf8'), { window })
  assert.equal(window.__HOVER_PROBE_BLOCKED__, true)
  for (const type of ['beforeinput', 'keydown', 'compositionstart', 'paste', 'copy', 'cut', 'drop',
    'pointerdown', 'click', 'contextmenu', 'submit', 'reset']) {
    let prevented = false, stopped = false
    listeners.get(type)({
      preventDefault() { prevented = true },
      stopImmediatePropagation() { stopped = true },
    })
    assert(prevented && stopped, type)
  }
})
