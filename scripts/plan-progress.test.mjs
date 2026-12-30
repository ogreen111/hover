import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { planProgress } from '../public/plan-progress.js'

const event = { req_id: 'a', completed: 1, total: 2, status: 'running', detail: 'Checking' }

test('console shows only verified steps and escapes plan and progress text', () => {
  const box = {}
  const plan = planProgress(box)
  plan.start('a')
  plan.update('plan', { req_id: 'a', steps: ['<img onerror=x>', 'Next'] })
  assert.match(box.innerHTML, /01<\/b>&lt;img onerror=x&gt;/)
  plan.update('plan_progress', { ...event, detail: '<script>alert(1)</script>' })
  assert.match(box.innerHTML, /✓<\/b>&lt;img/)
  assert.match(box.innerHTML, /02<\/b>Next/)
  assert.match(box.innerHTML, /value="1" max="2"/)
  assert.match(box.innerHTML, /&lt;script&gt;/)
  assert.doesNotMatch(box.innerHTML, /<script|<img/)
  assert.equal(box.hidden, false)
})

test('widget reports recovery, pause and resume without advancing the count', () => {
  const plan = planProgress(null)
  plan.start('a')
  for (const status of ['recovering', 'paused', 'running']) {
    plan.update('plan_progress', { ...event, status })
    assert.equal(plan.summary().toLowerCase(), status + ' · 1/2')
  }
})

test('late events cannot replace a newer task or reopen a finished one', () => {
  const box = {}
  const plan = planProgress(box)
  plan.start('a')
  plan.update('plan_progress', event)
  plan.start('b')
  assert.equal(box.hidden, true)
  plan.update('plan_progress', { ...event, req_id: 'b', completed: 0 })
  assert.equal(plan.finish('a'), false)
  assert.equal(plan.update('plan', { req_id: 'a', steps: ['Old'] }), false)
  assert.equal(plan.update('plan_progress', event), false)
  assert.equal(plan.summary(), 'Running · 0/2')
  plan.finish('b')
  assert.equal(plan.update('plan_progress', { ...event, req_id: 'b' }), false)
  assert.equal(box.innerHTML, '')
  assert.equal(box.hidden, true)
})

test('terminal updates remain final until settlement', () => {
  for (const status of ['complete', 'stopped']) {
    const plan = planProgress(null)
    plan.start('a')
    assert.ok(plan.update('plan_progress', { ...event, status, completed: status === 'complete' ? 2 : 1 }))
    assert.equal(plan.update('plan_progress', event), false)
    assert.ok(plan.finish('a'))
    assert.equal(plan.summary(), null)
  }
})

test('reject invalid and regressing counts and unknown states', () => {
  const plan = planProgress(null)
  plan.start('a')
  plan.update('plan_progress', event)
  for (const bad of [{ completed: 0 }, { completed: 3 }, { completed: 1.5 }, { total: 0 },
    { total: '2' }, { status: 'constructor' }, { status: '<svg>' }]) {
    assert.equal(plan.update('plan_progress', { ...event, ...bad }), false)
  }
  assert.equal(plan.summary(), 'Running · 1/2')
})

test('a standalone plan can open the panel only until its request settles', () => {
  const box = {}
  const plan = planProgress(box)
  const payload = { req_id: 'a', steps: ['First', 'Second'] }
  assert.ok(plan.update('plan', payload))
  assert.ok(plan.update('plan_progress', event))
  plan.finish('a')
  assert.equal(plan.update('plan', payload), false)
  assert.equal(box.hidden, true)
})

test('a local window watch is visible in the widget and clears when stopped', () => {
  const plan = planProgress(null)
  plan.start('a')
  assert.ok(plan.update('plan_progress', { ...event, status: 'watching' }))
  assert.equal(plan.summary(), 'Watching · 1/2')
  assert.ok(plan.finish('a'))
  assert.equal(plan.summary(), null)
  assert.equal(plan.update('plan_progress', { ...event, status: 'watching' }), false)
})

const watch = { ...event, status: 'watching', steerable: true, detail: 'Watching for Preview' }

test('steering requires an explicit flag on the current watch and a valid request id', () => {
  const plan = planProgress(null)
  for (const req_id of [42, ' ', ' a', 'x'.repeat(101), 'a']) {
    plan.start(req_id)
    plan.update('plan_progress', { ...watch, req_id })
    assert.equal(plan.watchId(), req_id === 'a' ? 'a' : null)
  }
  assert.equal(plan.watchDetail(), watch.detail)
  plan.update('plan_progress', { ...watch, req_id: 'other' })
  assert.equal(plan.watchId(), 'a')
  for (const steerable of [undefined, false, 'true']) {
    plan.update('plan_progress', { ...watch, steerable })
    assert.equal(plan.watchId(), null)
  }
  plan.update('plan_progress', { ...watch, status: 'paused' })
  assert.equal(plan.watchId(), null)
  assert.equal(plan.watchDetail(), '')
  plan.update('plan_progress', watch)
  plan.finish('a')
  assert.equal(plan.watchId(), null)
})

const app = readFileSync(new URL('../public/app.js', import.meta.url), 'utf8')
const composer = app.slice(app.indexOf('function activeWatch()'), app.indexOf('function renderStatus()')) +
  app.slice(app.indexOf('let draftWatch'), app.indexOf('function renderClocks('))

function watching(goal = 'Watch for the Preview button instead') {
  const plan = planProgress(null)
  plan.start('a')
  plan.update('plan_progress', watch)
  const input = { value: goal }
  const calls = []
  const ui = {
    plan, input, calls, main: true, currentReq: 'a', state: { state: 'running' },
    $: () => input, notify() {}, fitDraft() {}, dictation: null, learningSession: 0, learnedDraft: null,
    preferenceChange: null, send: (op, data) => calls.push([op, data?.id, data?.goal]),
  }
  runInNewContext(composer, ui)
  ui.trackWatchDraft()
  return ui
}

test('typed steering sends only the trimmed correction for each supported control', async () => {
  for (const role of ['button', 'link', 'checkbox', 'switch', 'tab', 'menu item']) {
    const goal = 'Watch for the Print Preview ' + role + ' instead'
    const ui = watching('  ' + goal + ' ')
    ui.updatePrompt()
    assert.match(ui.input.placeholder, /Preview button instead/)
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
    assert.equal(ui.input.value, '')
  }
})

test('stale drafts, reviews and invalid corrections never start another request', async () => {
  for (const change of [
    ui => { ui.state.state = 'review' },
    ui => { ui.currentReq = 'b' },
    ui => { ui.plan.update('plan_progress', event) },
    ui => { ui.plan.finish('a'); ui.currentReq = ''; ui.state.state = 'idle' },
    ui => {
      ui.currentReq = 'b'
      ui.plan.start('b')
      ui.plan.update('plan_progress', { ...watch, req_id: 'b' })
    },
    ui => { ui.input.value = 'Watch for the Preview button then Save link instead' },
    ui => { ui.input.value = 'Watch for the button instead' },
  ]) {
    const ui = watching()
    change(ui)
    const draft = ui.input.value
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [])
    assert.equal(ui.input.value, draft)
  }
})

test('a rejected correction or an edit during submission keeps the draft', async () => {
  const ui = watching()
  const draft = ui.input.value
  ui.send = async () => { throw Error('Watch ended') }
  await assert.rejects(ui.submitComposer(), /Watch ended/)
  assert.equal(ui.input.value, draft)
  ui.send = async () => {}
  const pending = ui.submitComposer()
  ui.input.value += ' '
  await pending
  assert.equal(ui.input.value, draft + ' ')
})

test('typed stop still uses the normal stop operation during a watch', async () => {
  const ui = watching('stop')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['stop', undefined, undefined]])
})

test('compact steering keeps compose reachable only while a watch can take a correction', () => {
  const ui = watching()
  const button = { setAttribute(key, value) { this[key] = value } }
  ui.updateWatchButton(button, true)
  assert.equal(button.hidden, false)
  assert.equal(button['aria-label'], 'Change watch target')
  ui.plan.update('plan_progress', { ...watch, steerable: false })
  ui.updateWatchButton(button, false)
  assert.equal(button.hidden, true)
  ui.state.state = 'idle'
  ui.updateWatchButton(button, false)
  assert.equal(button.title, 'New request')
  assert.equal(button.hidden, false)
})
