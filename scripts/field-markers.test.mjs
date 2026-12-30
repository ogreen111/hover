import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { overlay } from '../public/layout.js'

const app = readFileSync('public/app.js', 'utf8')
const handler = app.slice(
  app.indexOf('function renderOverlay('),
  app.indexOf('function event(kind, payload)'),
)
const rect = { x: 0, y: 0, w: 100.5, h: 24 }

function setup() {
  const layer = {
    replaceChildren(...nodes) {
      this.nodes = nodes
    },
  }
  const reticle = { dataset: {} },
    label = {},
    step = {}
  const elements = {
    '.field-markers': layer,
    '.reticle': reticle,
    '.label': label,
    '.reticle span': step,
  }
  const event = runInNewContext(handler + 'renderOverlay', {
    $: (selector) => elements[selector],
    plain: String,
    document: {
      createElement: () => ({
        style: {},
        append(child) {
          this.child = child
        },
      }),
    },
  })
  return { layer, reticle, label, step, event }
}

test('overlay draws ordered numbers at logical coordinates without field content', () => {
  assert.match(overlay(), /class="field-markers" role="status"/)
  const { layer, reticle, label, event } = setup()
  const rects = Array.from({ length: 8 }, (_, i) => ({
    ...rect,
    y: i * 25.5,
    text: '<img>',
  }))
  event('field_markers', { rects })
  assert.equal(reticle.hidden && label.hidden, true)
  assert.deepEqual(
    layer.nodes.map((node) => node.child.textContent),
    ['1', '2', '3', '4', '5', '6', '7', '8'],
  )
  assert.deepEqual(layer.nodes[7].style, {
    left: '0px',
    top: '178.5px',
    width: '100.5px',
    height: '24px',
  })
  assert.doesNotMatch(JSON.stringify(layer.nodes), /img/)
  event('field_markers', { rects: [rect] })
  assert.equal(layer.nodes.length, 1)
})

test('invalid batches clear all markers without leaving a partial result', () => {
  const { layer, event } = setup()
  for (const rects of [
    undefined,
    {},
    [],
    Array(9).fill(rect),
    [null],
    [rect, {}],
    ...[{ x: -1 }, { y: Infinity }, { w: NaN }, { h: 0 }, { w: -1 }, { x: '1' }].map((bad) => [
      rect,
      { ...rect, ...bad },
    ]),
  ]) {
    event('field_markers', { rects: [rect] })
    event('field_markers', { rects })
    assert.equal(layer.nodes.length, 0)
  }
})

test('label, focus and unknown events remove stale numbers', () => {
  const { layer, event, label, reticle, step } = setup()
  for (const kind of ['label', 'focus_target', 'unknown']) {
    event('field_markers', { rects: [rect] })
    event(kind, { message: 'Ready', step: 2, phase: 'point' })
    assert.equal(layer.nodes.length, 0)
    assert.equal(label.hidden, kind !== 'label')
    assert.equal(reticle.hidden, kind !== 'focus_target')
  }
  assert.equal(label.textContent, 'Ready')
  assert.equal(step.textContent, '02')
  assert.equal(reticle.dataset.phase, 'point')
})
