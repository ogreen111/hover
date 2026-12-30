import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { consoleView, overlay } from '../public/layout.js'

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
        setAttribute(name, value) {
          this[name] = value
        },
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

test('active is one-based and moves or clears without hiding any numbers', () => {
  const { layer, event } = setup()
  const rects = [rect, { ...rect, y: 30 }, { ...rect, y: 60 }]
  for (const active of [2, 3, 1, null, undefined, 0, -1, 4, 1.5, '2', true]) {
    event('field_markers', { rects, active })
    assert.deepEqual(layer.nodes.map((node) => node.child.textContent), ['1', '2', '3'])
    const current = layer.nodes.filter((node) => node['aria-current'] === 'true')
    assert.deepEqual(current.map((node) => node.child.textContent), [1, 2, 3].includes(active) ? [String(active)] : [])
  }
})

test('numbering starter explains follow-ups and only fills an empty composer', () => {
  const starter = 'Number the controls in this window'
  const button = consoleView().match(/<button data-starter="Number the controls in this window".*?<\/button>/)?.[0]
  for (const command of ['Highlight number 2', 'Next marker', 'Previous marker', 'Show markers again']) {
    assert.ok(button?.includes(command), command)
  }
  const source = readFileSync('public/console.js', 'utf8')
  const branch = source.slice(source.indexOf('const starter = b.dataset.starter'), source.indexOf('if (kind) return chooseLog(kind)'))
  const input = { value: '', focus() {}, setSelectionRange() {} }
  const click = runInNewContext('(b) => {' + branch + '}', {
    $: (selector) => selector === '#goal' && input,
  })
  click({ dataset: { starter } })
  assert.equal(input.value, starter)
  input.value = 'My draft'
  click({ dataset: { starter } })
  assert.equal(input.value, 'My draft')
})
