import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { consoleView, widget } from '../public/layout.js'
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

function watching(goal = 'Watch for the Preview button instead', progress = watch) {
  const plan = planProgress(null, () => ui.renderStatus())
  plan.start('a')
  plan.update('plan_progress', progress)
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

function runningConsole(text, checkpoint = true) {
  const ui = watching('', { req_id: 'a', status: 'running' })
  ui.lastRequest = { id: 'a' }
  ui.consoleControlEvent('request', { req_id: 'a', controlTicket: '5' })
  if (checkpoint) ui.consoleControlEvent('agent_checkpoint', { req_id: 'a', nonce: 'one' })
  ui.input.value = text
  ui.trackWatchDraft()
  ui.send = (op, data) => {
    ui.calls.push([op, data.req_id, data.ticket, data.nonce, data.text])
    return ui.reply
  }
  return ui
}

test('phase184 console form sends the typed control wire format exactly once', async () => {
  const send = app.slice(app.indexOf('const send ='), app.indexOf('if (!main && !floating) send'))
  const start = app.indexOf("  $('#goal').addEventListener('input', trackWatchDraft)")
  const form = app.slice(start, app.indexOf("  document.addEventListener('click'", start))
  for (const [text, nonce, reply] of [
    ['Please stop', null, { stopped: true }],
    ['Pause the desktop task.', null, { paused: true }],
    ['Actually, use the Downloads folder', 'one', { acked: true, paused: true }],
    ['Stop by the store', null, {}],
  ]) {
    const ui = runningConsole('')
    const composer = {}
    ui.$ = selector => selector === '#composer' ? composer : ui.input
    ui.input.addEventListener = (key, handler) => { ui.input[key] = handler }
    let pending
    ui.protect = (_, action) => { pending = action() }
    ui.invoke = (command, payload) => {
      ui.calls.push([command, JSON.parse(JSON.stringify(payload))])
      return reply
    }
    runInNewContext(send + form, ui)
    ui.input.value = text
    ui.input.input({ inputType: 'insertText' })
    composer.onsubmit({ preventDefault() {} })
    await pending
    assert.deepEqual(ui.calls, [['control', {
      op: 'typed_control', data: { req_id: 'a', ticket: '5', nonce, text },
    }]])
    assert.equal(ui.input.value, Object.keys(reply).length ? '' : text)
  }
})

test('phase181 console submits one bound control and never runs a busy draft', async () => {
  for (const text of ['Stop.', 'Stop!', 'please stop', 'Hover, stop the task', 'cancel that', '  STOP  ', 'pause', 'Pause the desktop task.']) {
    const ui = runningConsole(text)
    ui.reply = text === 'Pause the desktop task.' ? { paused: true } : { stopped: true }
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['typed_control', 'a', '5', null, text]])
    assert.equal(ui.input.value, '')
  }
  for (const text of ["don't stop", 'Stop by the store', 'Stop talking and send it', 'pause the music', 'Use Downloads']) {
    const ui = runningConsole(text)
    ui.reply = {}
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['typed_control', 'a', '5', null, text]])
    assert.equal(ui.input.value, text)
  }
})

test('phase181 corrections need the original checkpoint and acknowledgement', async () => {
  const text = 'Actually, use the Downloads folder'
  const ui = runningConsole(text)
  assert.match(ui.input.placeholder, /Actually,/)
  ui.reply = { acked: true, paused: true }
  const pending = ui.submitComposer()
  assert.equal(ui.input.value, text)
  await pending
  assert.deepEqual(ui.calls, [['typed_control', 'a', '5', 'one', text]])
  assert.equal(ui.input.value, '')
  for (const change of ['expired', 'closed', 'new nonce', 'settled', 'replacement', 'late opening']) {
    const view = runningConsole(text, change !== 'late opening')
    if (change === 'closed') view.consoleControlEvent('agent_checkpoint', { req_id: 'a', nonce: 'one', closed: true })
    if (change === 'new nonce' || change === 'late opening') view.consoleControlEvent('agent_checkpoint', { req_id: 'a', nonce: 'two' })
    if (change === 'settled') view.consoleControlEvent('settled', { req_id: 'a' })
    if (change === 'replacement') {
      view.lastRequest = { id: 'b' }
      view.currentReq = 'b'
      view.consoleControlEvent('request', { req_id: 'b', controlTicket: '9' })
    }
    if (change !== 'expired') {
      await view.submitComposer()
      assert.deepEqual(view.calls, [])
    } else {
      view.reply = Promise.reject(Error('Checkpoint expired.'))
      await assert.rejects(view.submitComposer(), /expired/)
      assert.deepEqual(view.calls, [['typed_control', 'a', '5', 'one', text]])
    }
    assert.equal(view.input.value, text)
  }
})

function haltConsole(ui) {
  Object.assign(ui, { kind: 'halt', payload: { end_voice: false }, seenResults: new Set(),
    failed() {}, renderStatus() {}, ui: { halt() {}, config: { stopPreview() {} } } })
  runInNewContext("switch (kind) {" + app.slice(app.indexOf("case 'halt':"), app.indexOf("case 'widget_blur':")) + '}', ui)
  ui.consoleControlEvent('agent_checkpoint', { req_id: 'a', nonce: 'one', closed: true })
  ui.consoleControlEvent('settled', { req_id: 'a' })
}

test('phase181 halt leaves a busy draft inert until the user clears the field', async () => {
  for (const text of ['Actually, use Downloads', 'Use Downloads']) {
    const ui = runningConsole(text)
    ui.run = () => ui.calls.push(['run', ui.input.value])
    haltConsole(ui)
    assert.equal(ui.state.state, 'idle')
    assert.equal(ui.input.value, text)
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [])
    ui.input.value = ''
    ui.trackWatchDraft()
    ui.input.value = 'Open Notes'
    ui.trackWatchDraft()
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['run', 'Open Notes']])
  }
})

test('phase181 halt before Stop reply clears only the unchanged Stop draft', async () => {
  for (const replacement of [null, 'Open Notes', 'Stop']) {
    const ui = runningConsole('Stop')
    ui.reply = { stopped: true }
    const pending = ui.submitComposer()
    haltConsole(ui)
    assert.equal(ui.input.value, 'Stop')
    if (replacement !== null) {
      ui.input.value = replacement
      ui.trackWatchDraft()
    }
    await pending
    assert.equal(ui.input.value, replacement ?? '')
    assert.deepEqual(ui.calls, [['typed_control', 'a', '5', null, 'Stop']])
  }
})

test('phase181 replacement Stop targets B while a settled draft cannot start an idle run', async () => {
  const ui = runningConsole('Use Downloads')
  ui.consoleControlEvent('settled', { req_id: 'a' })
  ui.currentReq = ''
  ui.state.state = 'idle'
  ui.run = () => assert.fail('stale busy draft ran')
  await ui.submitComposer()
  ui.currentReq = 'b'
  ui.lastRequest = { id: 'b' }
  ui.consoleControlEvent('request', { req_id: 'b', controlTicket: '9' })
  ui.input.value = 'Stop'
  ui.trackWatchDraft()
  ui.reply = { stopped: true }
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['typed_control', 'b', '9', null, 'Stop']])
})

test('phase181 chat switch clears the binding and history cannot restore a live nonce', async () => {
  const ui = runningConsole('Actually, use Downloads')
  Object.assign(ui, { lessons: null, renderMonitor() {}, feedVersion: 0, ui: { resetConversation() {} },
    seenPrompts: new Set(), seenResults: new Set(), showChats() {}, protect() {}, floating: false,
    payload: { action: 'switch_chat' } })
  runInNewContext(app.slice(app.indexOf("case 'chat_changed':") + "case 'chat_changed':".length,
    app.indexOf("      break", app.indexOf("case 'chat_changed':"))), ui)
  assert.equal(ui.input.value, '')
  ui.currentReq = 'b'
  ui.lastRequest = { id: 'b' }
  ui.consoleControlEvent('request', { req_id: 'b', controlTicket: '9' })
  ui.consoleControlEvent('agent_checkpoint', { req_id: 'b', nonce: 'two' })
  ui.input.value = 'Actually, use Documents'
  ui.trackWatchDraft()
  ui.reply = { acked: true }
  await ui.submitComposer()
  ui.consoleControlEvent('agent_checkpoint', { req_id: 'b', nonce: 'three' })
  for (const inputType of ['historyUndo', 'historyRedo']) {
    ui.input.value = 'Actually, use Downloads'
    ui.trackWatchDraft({ inputType })
    ui.input.value += ' instead'
    ui.trackWatchDraft()
    await ui.submitComposer()
  }
  assert.deepEqual(ui.calls, [['typed_control', 'b', '9', 'two', 'Actually, use Documents']])
})

test('phase181 failed pause explains why and a bare Stop survives a missing request', async () => {
  const ui = runningConsole('Pause the desktop task')
  ui.notify = message => { ui.message = message }
  ui.reply = { paused: false }
  await ui.submitComposer()
  assert.match(ui.message, /No running desktop task/)
  ui.consoleControlEvent('halt', {})
  ui.input.value = 'Stop'
  ui.trackWatchDraft()
  ui.stopTask = () => ui.calls.push(['stop'])
  await ui.submitComposer()
  assert.deepEqual(ui.calls.at(-1), ['stop'])
})

test('phase181 late acknowledgement cannot clear a newer draft or task', async () => {
  for (const replace of [false, true]) {
    const ui = runningConsole('Actually, use Downloads')
    ui.reply = { acked: true }
    const pending = ui.submitComposer()
    if (replace) {
      ui.lastRequest = { id: 'b' }
      ui.consoleControlEvent('request', { req_id: 'b', controlTicket: '9' })
    } else ui.input.value += ' instead'
    await pending
    assert.ok(ui.input.value)
    assert.equal(ui.calls.length, 1)
  }
})

test('explicit desktop pause reaches the control before the busy check', async () => {
  const ui = watching(' Pause the desktop task. ')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['pause_desktop', undefined, undefined]])
  assert.equal(ui.input.value, '')
})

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

const textWatch = { ...watch, textWatch: true }

test('OCR watches accept a single text target with an optional area', async () => {
  for (const target of ['Ready', 'Ready for step one', 'Orçamento', 'cafélink', 'Terms & Conditions', 'Test complete in the top right', 'Ready in the center', 'Ready in the whole window']) {
    const goal = 'Watch for the text ' + target + ' instead'
    const ui = watching('  ' + goal + ' ', textWatch)
    ui.updatePrompt()
    assert.equal(ui.input.placeholder, 'Watch for the text Ready instead')
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
    assert.equal(ui.input.value, '')
  }
})

test('wrong watch types, compound text and stale OCR drafts stay unsent', async () => {
  const goal = 'Watch for the text Ready instead'
  const stale = watching(goal, textWatch)
  stale.currentReq = 'b'
  stale.plan.start('b')
  stale.plan.update('plan_progress', { ...textWatch, req_id: 'b' })
  for (const ui of [
    stale, watching(goal),
    watching('Watch for the Preview button instead', textWatch),
    ...['Ready button', 'Ready in the corner', 'Ready in the top right in the whole window',
      'Ready via Mail', 'Ready then Save', 'Ready or Busy', 'Ready and Busy'].map(target =>
      watching('Watch for the text ' + target + ' instead', textWatch)),
  ]) {
    const draft = ui.input.value
    ui.run = () => assert.fail('correction started another request')
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [])
    assert.equal(ui.input.value, draft)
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

const monitor = { ...event, status: 'watching', monitor: true, overview: 'Two buttons.', lastChange: 'One added.' }

function monitoring(goal = 'What changed?') {
  const ui = watching(goal)
  const recent = { dataset: { monitor: 'recentChanges' }, setAttribute(_, value) { this.pressed = value } }
  const panel = {}, answer = {}, timer = {}, compact = [{}, {}], picker = {}
  const areas = [...widget().matchAll(/data-area="([^"]+)"/g)].map(([, area]) => ({
    dataset: { area }, setAttribute(_, value) { this.pressed = value },
  }))
  ui.plan.update('plan_progress', monitor)
  ui.$ = selector => ({ '#goal': ui.input, '#monitor': panel, '#monitor-area': picker, '#monitor-answer': answer, '#follow-time': timer })[selector]
  ui.all = selector => ({
    '.monitor-action': compact, '#monitor [data-monitor]': [recent], '#monitor-area button': areas,
  })[selector] || []
  ui.renderStatus = ui.renderMonitor
  ui.floating = false
  ui.trackWatchDraft()
  ui.renderMonitor()
  return Object.assign(ui, { panel, answer, timer, compact, recent, picker, areas })
}

test('window questions use only local progress, never steering, requests or chat', async () => {
  for (const [goal, answer] of [['  WHAT am I looking at? ', monitor.overview], ['What changed', monitor.lastChange]]) {
    const ui = monitoring(goal)
    assert.equal(ui.activeWatch(), null)
    assert.equal(ui.panel.hidden, false)
    assert.ok(ui.compact.every(b => !b.hidden))
    ui.run = () => assert.fail('started a request')
    await ui.submitComposer()
    assert.equal(ui.input.value, '')
    assert.equal(ui.answer.textContent, answer)
    assert.deepEqual(ui.calls, [])
  }
})

test('answers follow only verified fields on the current monitor and clear on recovery', () => {
  const ui = monitoring()
  ui.showMonitor('overview')
  assert.equal(ui.answer.textContent, monitor.overview)
  ui.showMonitor('lastChange')
  assert.equal(ui.answer.textContent, monitor.lastChange)
  ui.plan.update('plan_progress', { ...monitor, lastChange: undefined, overview: undefined })
  ui.renderMonitor()
  assert.match(ui.answer.textContent, /Waiting/)
  ui.plan.update('plan_progress', { ...monitor, lastChange: '<b>Added</b>' })
  ui.renderMonitor()
  assert.equal(ui.answer.textContent, '<b>Added</b>')
  ui.plan.update('plan_progress', { ...monitor, status: 'recovering' })
  ui.renderMonitor()
  assert.equal(ui.answer.textContent, '')
  assert.equal(ui.panel.hidden, true)
  assert.ok(ui.compact.every(b => b.hidden))
  ui.plan.update('plan_progress', monitor)
  ui.renderMonitor()
  assert.equal(ui.answer.textContent, '')
})

test('finished, superseded and stale monitor drafts cannot escape to another job', async () => {
  for (const change of [
    ui => { ui.plan.finish('a'); ui.state.state = 'idle'; ui.currentReq = '' },
    ui => { ui.currentReq = 'b' },
    ui => { ui.plan.start('b'); ui.currentReq = 'b'; ui.plan.update('plan_progress', { ...monitor, req_id: 'b' }) },
    ui => { ui.plan.update('plan_progress', { ...monitor, status: 'stopped' }) },
    ui => { ui.state.state = 'idle' },
  ]) {
    const ui = monitoring()
    ui.showMonitor('overview')
    change(ui)
    ui.renderMonitor()
    assert.equal(ui.answer.textContent, '')
    assert.equal(ui.plan.update('plan_progress', monitor), false)
    ui.run = () => assert.fail('stale draft started a request')
    await ui.submitComposer()
    assert.equal(ui.input.value, 'What changed?')
    assert.deepEqual(ui.calls, [])
  }
})

test('Stop retires even a recovering monitor before late progress arrives', async () => {
  for (const status of ['watching', 'recovering']) {
    const ui = monitoring('stop')
    ui.showMonitor('overview')
    ui.plan.update('plan_progress', { ...monitor, status })
    await ui.submitComposer()
    assert.equal(ui.answer.textContent, '')
    assert.equal(ui.plan.update('plan_progress', monitor), false)
    assert.deepEqual(ui.calls, [['stop', undefined, undefined]])
  }
})

test('only explicit window monitors expose summaries', () => {
  const plan = planProgress(null)
  plan.start('a')
  for (const change of [{ monitor: 'true' }, { monitor: false }, { steerable: true }, { status: 'running' }]) {
    plan.update('plan_progress', { ...monitor, ...change })
    assert.equal(plan.monitor(), null)
  }
})

test('window watch is opt-in with named compact and expanded actions and a separate status', () => {
  assert.match(consoleView(), /data-starter="Watch this window for changes"/)
  for (const html of [widget(), consoleView()]) {
    assert.match(html, /id="monitor-answer" role="status"/)
    assert.match(html, /data-monitor="overview">What am I looking at\?/)
    assert.match(html, /data-monitor="lastChange">What changed\?/)
    assert.match(html, /data-monitor="recentChanges" hidden>Recent changes/)
    assert.match(html, /data-action="stop"/)
  }
  assert.match(widget(), /mini-only monitor-action" data-monitor="overview"[^>]*aria-label="Overview · What am I looking at\?"/)
  assert.match(widget(), /mini-only monitor-action" data-monitor="lastChange"[^>]*aria-label="Changes · What changed\?"/)
})

test('a different request leaves the current monitor running and visible', async () => {
  const ui = monitoring('Open Notes')
  await ui.submitComposer()
  assert.equal(ui.plan.monitorId(), 'a')
  assert.equal(ui.panel.hidden, false)
  assert.equal(ui.input.value, 'Open Notes')
  assert.deepEqual(ui.calls, [])
})

test('questions during recovery wait for the same watch to resume', async () => {
  const ui = monitoring()
  let notice
  ui.notify = message => { notice = message }
  ui.plan.update('plan_progress', { ...monitor, status: 'recovering' })
  await ui.submitComposer()
  assert.match(notice, /Rechecking/)
  assert.equal(ui.input.value, 'What changed?')
  ui.plan.update('plan_progress', monitor)
  await ui.submitComposer()
  assert.equal(ui.answer.textContent, monitor.lastChange)
  assert.deepEqual(ui.calls, [])
})

const follow = { ...monitor, following: true, windowNumber: 1, remainingSeconds: 60 }

function heartbeat(ui, changes = {}) {
  assert.ok(ui.plan.update('plan_progress', { ...follow, ...changes }))
  ui.renderMonitor()
}

test('follow starter explains scope, default duration and local operation', () => {
  const starter = consoleView().match(/<button data-starter="Follow windows in this app".*?<\/button>/)?.[0]
  assert.match(starter, /active window until you switch apps/)
  assert.match(starter, /Local only · 1 minute by default/)
  for (const html of [consoleView(), widget()]) assert.match(html, /id="follow-time" role="timer"/)
})

test('follow shows the live overview, keeps local questions and resets selection on window switches', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  heartbeat(ui)
  assert.equal(ui.answer.textContent, follow.overview)
  assert.match(ui.timer.textContent, /Following · Window 1 · 60s left/)
  assert.match(ui.plan.watchDetail(), /Following #1 · 60s · Two buttons/)
  heartbeat(ui, { overview: 'Three buttons.', remainingSeconds: 59 })
  assert.equal(ui.answer.textContent, 'Three buttons.')
  await ui.submitComposer()
  assert.equal(ui.answer.textContent, follow.lastChange)
  assert.deepEqual(ui.calls, [])
  heartbeat(ui, { lastChange: 'Two added.' })
  assert.equal(ui.answer.textContent, 'Two added.')
  heartbeat(ui, { windowNumber: 2, overview: undefined, lastChange: undefined })
  assert.match(ui.answer.textContent, /Waiting for a verified/)
  assert.doesNotMatch(ui.plan.watchDetail(), /buttons/)
  heartbeat(ui, { windowNumber: 2, overview: 'One link.', remainingSeconds: 56 })
  assert.equal(ui.answer.textContent, 'One link.')
  assert.match(ui.timer.textContent, /Window 2 · 56s/)
  ui.showMonitor('lastChange')
  heartbeat(ui, { windowNumber: 3, overview: 'One tab.' })
  assert.equal(ui.answer.textContent, 'One tab.')
  ui.stopTask()
  assert.equal(ui.answer.textContent, '')
  assert.equal(ui.timer.hidden, true)
  assert.equal(ui.plan.update('plan_progress', follow), false)
})

test('only accepted heartbeats renew follow context and expiry allows fresh verification', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  heartbeat(ui)
  t.mock.timers.tick(1000)
  heartbeat(ui)
  t.mock.timers.tick(2000)
  assert.equal(ui.answer.textContent, follow.overview)
  ui.showMonitor('lastChange')
  assert.equal(ui.plan.update('plan_progress', { ...follow, req_id: 'other' }), false)
  t.mock.timers.tick(1000)
  assert.equal(ui.panel.hidden, true)
  assert.equal(ui.answer.textContent, '')
  assert.equal(ui.timer.textContent, '')
  assert.equal(ui.plan.watchDetail(), '')
  assert.equal(ui.plan.monitorId(), 'a')
  heartbeat(ui, { overview: 'One link.' })
  assert.equal(ui.answer.textContent, 'One link.')
  ui.plan.start('b')
  ui.currentReq = 'b'
  ui.plan.update('plan_progress', { ...monitor, req_id: 'b' })
  ui.showMonitor('overview')
  t.mock.timers.tick(4000)
  assert.equal(ui.answer.textContent, monitor.overview)
  assert.equal(ui.timer.hidden, true)
})

test('follow keeps the floating composer clear while typing and shows the answer on submission', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring('What am I looking at?')
  ui.floating = true
  ui.widgetView = 'compose'
  heartbeat(ui)
  assert.equal(ui.answer.textContent, '')
  await ui.submitComposer()
  assert.equal(ui.answer.textContent, follow.overview)
  assert.deepEqual(ui.calls, [])
  ui.input.value = 'What changed?'
  ui.trackWatchDraft()
  assert.equal(ui.answer.textContent, '')
  ui.widgetView = 'expanded'
  ui.renderMonitor()
  assert.equal(ui.answer.textContent, follow.overview)
})

const visual = { ...monitor, visual: true, remainingSeconds: 60, detail: 'Checking window images.' }

test('visual starter states the default duration and required settings', () => {
  const starter = consoleView().match(/<button data-starter="Watch this window for visual changes".*?<\/button>/)?.[0]
  assert.match(starter, /Safety.*Include window images.*required/)
  assert.match(starter, /Local only · 1 minute by default/)
})

test('visual watch shows changes automatically, answers locally and clears on Stop', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  ui.plan.update('plan_progress', { ...visual, overview: undefined, lastChange: undefined })
  ui.renderMonitor()
  assert.equal(ui.answer.textContent, visual.detail)
  assert.match(ui.timer.textContent, /Local visual watch · 60s left/)
  ui.plan.update('plan_progress', { ...visual, remainingSeconds: 59 })
  ui.renderMonitor()
  assert.equal(ui.answer.textContent, visual.lastChange)
  assert.match(ui.plan.watchDetail(), /Local visual watch · 59s · One added/)
  ui.showMonitor('overview')
  assert.equal(ui.answer.textContent, visual.overview)
  ui.plan.update('plan_progress', { ...visual, lastChange: 'Image changed.' })
  ui.renderMonitor()
  assert.equal(ui.answer.textContent, 'Image changed.')
  ui.showMonitor('overview')
  ui.showMonitor('lastChange')
  assert.equal(ui.answer.textContent, 'Image changed.')
  assert.deepEqual(ui.calls, [])
  ui.stopTask()
  assert.equal(ui.panel.hidden, true)
  assert.equal(ui.timer.textContent, '')
  assert.equal(ui.answer.textContent, '')
  assert.equal(ui.plan.update('plan_progress', visual), false)
})

test('phase179 keeps a selected view on ticks and surfaces a verified return', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  const first = 'Change 1. Visual change in top left. Verified 0:02 into the watch. Total added 0, removed 0.'
  const back = 'Change 2. Visual change in top left, matching its appearance before change 1. Verified 0:04 into the watch. Total added 0, removed 0.'
  const tick = (remainingSeconds, lastChange, recentChanges) => {
    ui.plan.update('plan_progress', { ...visual, remainingSeconds, lastChange, recentChanges })
    ui.renderMonitor()
  }
  tick(58, first, first)
  ui.showMonitor('overview')
  tick(57, first, first)
  assert.equal(ui.answer.textContent, visual.overview)
  const history = [back, first].join('\n')
  tick(56, back, history)
  assert.equal(ui.answer.textContent, back)
  ui.showMonitor('recentChanges')
  tick(55, back, history)
  assert.equal(ui.answer.textContent, history)
  ui.stopTask()
})

test('visual watch expires three seconds after its latest valid update', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  ui.plan.update('plan_progress', visual)
  t.mock.timers.tick(2000)
  ui.plan.update('plan_progress', { ...visual, remainingSeconds: 58 })
  ui.renderMonitor()
  t.mock.timers.tick(2999)
  assert.equal(ui.answer.textContent, visual.lastChange)
  t.mock.timers.tick(1)
  assert.equal(ui.panel.hidden, true)
  assert.equal(ui.answer.textContent, '')
  assert.equal(ui.plan.watchDetail(), '')
  assert.equal(ui.timer.hidden, true)
})

test('visual watch requires a positive countdown and cannot follow windows', () => {
  const ui = monitoring()
  for (const change of [{ remainingSeconds: 0 }, { remainingSeconds: '60' }, { following: true, windowNumber: 1 }]) {
    ui.plan.update('plan_progress', { ...visual, ...change })
    ui.renderMonitor()
    assert.equal(ui.plan.monitor(), null)
    assert.equal(ui.timer.hidden, true)
    assert.equal(ui.answer.textContent, '')
  }
})

test('recent visual changes stay local, display verbatim and refresh while selected', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring('  WHAT changed   recently? ')
  ui.run = () => assert.fail('started a request')
  const recentChanges = '<img src=x onerror=alert(1)>\nSecond & third\n' + 'Older '.repeat(100)
  const update = changes => {
    ui.plan.update('plan_progress', { ...visual, ...changes })
    ui.renderMonitor()
  }
  assert.equal(ui.recent.hidden, true)
  update({ recentChanges })
  assert.equal(ui.recent.hidden, false)
  assert.equal(ui.answer.textContent, visual.lastChange)
  await ui.submitComposer()
  assert.equal(ui.input.value, '')
  assert.equal(ui.recent.pressed, 'true')
  assert.equal(ui.answer.textContent, recentChanges)
  assert.equal(ui.answer.innerHTML, undefined)
  assert.ok(!ui.plan.watchDetail().includes(recentChanges))
  update({ lastChange: 'New', recentChanges: 'New · Previous' })
  assert.equal(ui.answer.textContent, 'New · Previous')
  update({ lastChange: undefined, detail: 'Rechecking.' })
  assert.equal(ui.answer.textContent, 'Rechecking.')
  update({ recentChanges: 'Fresh' })
  assert.equal(ui.answer.textContent, 'Fresh')
  t.mock.timers.tick(3000)
  assert.equal(ui.answer.textContent, '')
  assert.equal(ui.recent.hidden, true)
  assert.deepEqual(ui.calls, [])
})

test('recent changes cannot leak into another monitor or dispatch after Stop', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring('What changed recently?')
  ui.run = () => assert.fail('started a request')
  ui.plan.update('plan_progress', { ...visual, recentChanges: 'Private' })
  ui.showMonitor('recentChanges')
  assert.equal(ui.answer.textContent, 'Private')
  ui.plan.update('plan_progress', { ...monitor, recentChanges: 'Private' })
  ui.renderMonitor()
  assert.equal(ui.answer.textContent, '')
  assert.equal(ui.recent.hidden, true)
  await ui.submitComposer()
  assert.equal(ui.input.value, 'What changed recently?')
  assert.equal(ui.answer.textContent, '')
  ui.plan.update('plan_progress', { ...visual, recentChanges: 'Fresh' })
  ui.input.value = 'What changed recently?'
  ui.trackWatchDraft()
  ui.showMonitor('recentChanges')
  ui.stopTask()
  await ui.submitComposer()
  assert.equal(ui.answer.textContent, '')
  assert.equal(ui.input.value, 'What changed recently?')
  assert.deepEqual(ui.calls, [['stop', undefined, undefined]])
})

test('recent question waits through recovery and reads only the resumed visual watch', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring('What changed recently?')
  ui.run = () => assert.fail('started a request')
  ui.plan.update('plan_progress', { ...visual, status: 'recovering', recentChanges: 'Old' })
  ui.renderMonitor()
  await ui.submitComposer()
  assert.equal(ui.input.value, 'What changed recently?')
  assert.equal(ui.answer.textContent, '')
  ui.plan.update('plan_progress', { ...visual, recentChanges: 'New' })
  await ui.submitComposer()
  assert.equal(ui.answer.textContent, 'New')
  assert.deepEqual(ui.calls, [])
})

test('recent changes without a watch stays local and starts no task', async () => {
  const ui = monitoring('')
  ui.plan.finish('a')
  ui.state.state = 'idle'
  ui.currentReq = ''
  ui.input.value = 'What changed recently?'
  ui.run = () => assert.fail('started a request')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [])
})

test('regional watches identify the reporting area without refocusing the command box', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  ui.plan.update('plan_progress', { ...visual, visualRegion: 'top right' })
  ui.renderMonitor()
  assert.match(ui.timer.textContent, /top right.*60s left/)
  assert.match(ui.plan.watchDetail(), /top right.*60s/)
  const focus = app.slice(app.indexOf('function focusCommand()'), app.indexOf('function idleWidget()'))
  const compose = app.slice(app.indexOf('function compose('), app.indexOf('async function dismissIntro'))
  let focused = 0
  const context = {
    plan: ui.plan, widgetView: 'expanded', floating: true, state: { prefs: {}, native_glass: true },
    $: () => ({ focus() { focused++ } }), document: { hasFocus: () => false },
    send: async () => { focused++ }, requestAnimationFrame() {}, setWidgetView() {},
  }
  runInNewContext(focus + compose, context)
  context.focusCommand()
  context.compose()
  assert.equal(focused, 0)
  ui.stopTask()
  context.compose()
  assert.equal(focused, 2)
})

const verified = { ...visual, areaRevision: 'rev/9' }

test('watch area disclosure requires a verified visual watch in the expanded panel', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  const names = ['top left', 'top center', 'top right', 'middle left', 'center', 'middle right',
    'bottom left', 'bottom center', 'bottom right', 'whole window']
  for (const html of [consoleView(), widget()]) {
    assert.match(html, /<details id="monitor-area" hidden>\s*<summary>Watch area<\/summary>/)
    assert.deepEqual([...html.matchAll(/data-area="([^"]+)"/g)].map(m => m[1]), names)
  }
  for (const data of [monitor, follow, visual, { ...visual, areaRevision: '' }, { ...visual, areaRevision: 1 }]) {
    ui.updatePlan('plan_progress', data)
    assert.equal(ui.picker.hidden, true)
  }
  ui.floating = true
  ui.widgetView = 'compact'
  ui.updatePlan('plan_progress', verified)
  assert.equal(ui.picker.hidden, true)
  ui.widgetView = 'expanded'
  ui.renderMonitor()
  assert.equal(ui.picker.hidden, false)
  assert.equal(ui.areas.at(-1).pressed, 'true')
})

test('area steering waits for a fresh revision through heartbeats, expiry and recovery', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  ui.send = (op, data) => ui.calls.push([op, { ...data }])
  ui.updatePlan('plan_progress', { ...verified, recentChanges: 'Old' })
  ui.showMonitor('recentChanges')
  await ui.steerVisualArea('top right')
  ui.updatePlan('plan_progress', verified)
  assert.match(ui.answer.textContent, /Updating/)
  assert.ok(ui.areas.every(b => b.disabled))
  t.mock.timers.tick(3000)
  assert.equal(ui.picker.hidden, true)
  assert.equal(ui.answer.textContent, '')
  ui.updatePlan('plan_progress', verified)
  await ui.steerVisualArea('center')
  assert.equal(ui.showMonitor('overview'), false)
  assert.deepEqual(ui.calls, [['steer_visual_area', { id: 'a', revision: 'rev/9', area: 'top right' }]])
  ui.updatePlan('plan_progress', { ...verified, areaRevision: 'rev/1', visualRegion: 'top right', lastChange: 'Fresh' })
  ui.updatePlan('plan_progress', verified)
  assert.equal(ui.answer.textContent, 'Fresh')
  assert.equal(ui.areas[2].pressed, 'true')
  await ui.steerVisualArea('whole window')
  assert.deepEqual(ui.calls[1], ['steer_visual_area', { id: 'a', revision: 'rev/1', area: 'whole window' }])
  ui.stopTask()
  ui.updatePlan('plan_progress', verified)
  assert.equal(ui.picker.hidden, true)
  assert.equal(ui.answer.textContent, '')
})

test('only a current rejection restores the picker and reports an error', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  const notices = []
  ui.notify = error => notices.push(error)
  ui.updatePlan('plan_progress', verified)
  ui.send = async () => { throw 'Rejected' }
  await ui.steerVisualArea('center')
  assert.equal(ui.areas[4].disabled, false)
  assert.equal(ui.answer.textContent, visual.lastChange)
  let reject
  ui.send = () => new Promise((_, fail) => { reject = fail })
  const first = ui.steerVisualArea('center')
  ui.updatePlan('plan_progress', { ...verified, status: 'recovering' })
  assert.equal(ui.picker.hidden, true)
  ui.currentReq = 'b'
  ui.plan.start('b')
  ui.updatePlan('plan_progress', { ...verified, req_id: 'b' })
  ui.send = async () => {}
  await ui.steerVisualArea('bottom left')
  reject('Late')
  await first
  assert.deepEqual(notices, ['Rejected'])
  assert.ok(ui.areas.every(b => b.disabled))
})

test('same-area rechecks keep recent history selected without showing stale answers', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  ui.updatePlan('plan_progress', { ...verified, recentChanges: 'Old' })
  ui.showMonitor('recentChanges')
  ui.picker.open = true
  ui.updatePlan('plan_progress', { ...visual, recentChanges: undefined, detail: 'Checking' })
  assert.equal(ui.answer.textContent, 'Checking')
  ui.updatePlan('plan_progress', { ...verified, areaRevision: 'new', recentChanges: 'New history' })
  assert.equal(ui.answer.textContent, 'New history')
  assert.equal(ui.picker.open, true)
  assert.equal(ui.areas.at(-1).disabled, false)
})

function areaComposer(t) {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring('')
  ui.run = () => assert.fail('area command started a request')
  ui.send = (op, data) => ui.calls.push([op, { ...data }])
  ui.type = goal => {
    ui.input.value = goal
    ui.trackWatchDraft()
  }
  return ui
}

test('typed area changes share picker pending state and use only the current watch and revision', async t => {
  const ui = areaComposer(t)
  ui.currentReq = 'b'
  ui.plan.start('b')
  const current = { ...verified, req_id: 'b' }
  ui.updatePlan('plan_progress', current)
  ui.type('Watch the top right instead')
  await ui.submitComposer()
  assert.equal(ui.input.value, '')
  assert.ok(ui.areas.every(b => b.disabled))
  ui.updatePlan('plan_progress', current)
  ui.type('Watch the center instead')
  await ui.submitComposer()
  await ui.steerVisualArea('bottom left')
  const first = ['steer_visual_area', { id: 'b', revision: 'rev/9', area: 'top right' }]
  assert.deepEqual(ui.calls, [first])
  ui.updatePlan('plan_progress', { ...current, areaRevision: 'rev/1', visualRegion: 'top right' })
  assert.ok(ui.areas.every(b => !b.disabled))
  ui.type('Watch the top right instead')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [first])
  ui.type('Watch the whole window instead')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [first, ['steer_visual_area', { id: 'b', revision: 'rev/1', area: 'whole window' }]])
  assert.equal(ui.input.value, '')
})

test('typed area draft cannot steer a replacement monitor', async t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', verified)
  ui.type('Watch the top right instead')
  ui.currentReq = 'b'
  ui.plan.start('b')
  ui.updatePlan('plan_progress', { ...verified, req_id: 'b' })
  assert.equal(ui.picker.hidden, false)
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [])
})

test('typed area commands stay local without a verified visual monitor', async t => {
  const ui = areaComposer(t)
  ui.plan.finish('a')
  ui.state.state = 'idle'
  ui.currentReq = ''
  ui.renderMonitor()
  ui.type('Watch the top right instead')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [])
})

test('typed area changes reject malformed areas and missing revisions locally', async t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', verified)
  ui.type('Watch the top right corner instead')
  await ui.submitComposer()
  ui.updatePlan('plan_progress', visual)
  ui.type('Watch the top right instead')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [])
})

test('a late area reply preserves edits made while steering', async t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', verified)
  let resolve
  const reply = new Promise(done => { resolve = done })
  const send = ui.send
  ui.send = (op, data) => {
    send(op, data)
    return reply
  }
  ui.type('Watch the top right instead')
  const pending = ui.submitComposer()
  ui.type('What changed?')
  resolve()
  await pending
  assert.deepEqual(ui.calls, [['steer_visual_area', { id: 'a', revision: 'rev/9', area: 'top right' }]])
  assert.equal(ui.input.value, 'What changed?')
})

test('typed watch area cannot replace a newer area selected on the same watch', async t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', verified)
  ui.type('Watch the bottom left instead')
  ui.updatePlan('plan_progress', { ...verified, areaRevision: 'new', visualRegion: 'center' })
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [])
  assert.equal(ui.input.value, 'Watch the bottom left instead')
})

test('area rejection keeps the typed request for retry', async t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', verified)
  ui.type('Watch the bottom left instead')
  ui.send = async () => { throw new Error('Area unavailable') }
  await ui.submitComposer()
  assert.equal(ui.input.value, 'Watch the bottom left instead')
  assert.ok(ui.areas.every(b => !b.disabled))
})

test('ordinary watch requests outside a monitor retain their route', async t => {
  const ui = areaComposer(t)
  ui.plan.finish('a')
  ui.state.state = 'idle'
  ui.currentReq = ''
  ui.renderMonitor()
  ui.run = () => ui.calls.push(ui.input.value)
  const goals = ['Watch the build log instead of the terminal', 'Watch the top of the build log instead of the terminal', 'Watch the center stage instead']
  for (const goal of goals) {
    ui.type(goal)
    await ui.submitComposer()
  }
  assert.deepEqual(ui.calls, goals)
})

test('an unrelated draft can run after the monitor ends', async t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', verified)
  const goal = 'Watch the build log instead of the terminal'
  ui.type(goal)
  ui.plan.finish('a')
  ui.currentReq = ''
  ui.state.state = 'idle'
  ui.renderMonitor()
  ui.run = () => ui.calls.push(ui.input.value)
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [goal])
})

test('an active watch accepts a replacement control with one window area', async () => {
  for (const area of ['top left', 'middle-right', 'center', 'bottom center', 'whole window']) {
    const goal = 'Watch for the Preferences link in the ' + area + ' instead'
    const ui = watching(goal)
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
  }
  const ui = watching('Watch for the Preferences link in the middle center instead')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [])
})

const layout = { ...monitor, layout: true, remainingSeconds: 60, recentChanges: 'One added. Two moved.' }

test('regional layout watch answers recent changes locally without visual area controls', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring('What changed recently?')
  ui.run = () => assert.fail('started a request')
  ui.updatePlan('plan_progress', { ...layout, layoutRegion: 'top right' })
  assert.equal(ui.timer.textContent, 'Local layout watch · top right · 60s left')
  assert.equal(ui.picker.hidden, true)
  assert.equal(ui.answer.textContent, layout.lastChange)
  assert.equal(ui.recent.hidden, false)
  await ui.submitComposer()
  assert.equal(ui.input.value, '')
  assert.equal(ui.answer.textContent, layout.recentChanges)
  assert.deepEqual(ui.calls, [])
})

test('whole-window layout watch expires three seconds after its last update', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  ui.updatePlan('plan_progress', layout)
  t.mock.timers.tick(2999)
  assert.equal(ui.panel.hidden, false)
  assert.equal(ui.timer.textContent, 'Local layout watch · 60s left')
  t.mock.timers.tick(1)
  assert.equal(ui.panel.hidden, true)
  assert.equal(ui.timer.hidden, true)
  assert.equal(ui.answer.textContent, '')
})

test('layout watch rejects mixed modes and invalid countdowns', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring()
  const invalid = [undefined, 0, -1, 1.5, '60'].map(remainingSeconds => ({ remainingSeconds }))
  for (const change of [{ visual: true }, { following: true, windowNumber: 1 }, ...invalid]) {
    ui.updatePlan('plan_progress', { ...layout, ...change })
    assert.equal(ui.plan.monitor(), null)
    assert.equal(ui.timer.hidden, true)
  }
})

test('a complete regional layout request retains its normal route during a watch', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const goal = 'Watch this window for changes in the bottom left'
  const ui = monitoring(goal)
  ui.run = () => ui.calls.push(ui.input.value)
  ui.updatePlan('plan_progress', layout)
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [goal])
})

test('verified layout watches steer locally and discard history across areas', async t => {
  const ui = areaComposer(t)
  const current = { ...layout, layoutRegion: 'bottom left', areaRevision: 'layout1' }
  ui.updatePlan('plan_progress', current)
  assert.equal(ui.picker.hidden, false)
  ui.showMonitor('recentChanges')
  ui.type('Watch the top right instead')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['steer_visual_area', { id: 'a', revision: 'layout1', area: 'top right' }]])
  assert.equal(ui.answer.textContent, 'Updating watch area…')
  ui.updatePlan('plan_progress', { ...layout, detail: 'Checking' })
  assert.equal(ui.picker.hidden, true)
  assert.equal(ui.answer.textContent, 'Updating watch area…')
  ui.updatePlan('plan_progress', { ...current, layoutRegion: 'top right', areaRevision: 'layout2', lastChange: 'New area' })
  ui.updatePlan('plan_progress', current)
  assert.equal(ui.answer.textContent, 'New area')
  assert.equal(ui.timer.textContent, 'Local layout watch · top right · 60s left')
  await ui.steerVisualArea('whole window')
  assert.deepEqual(ui.calls[1], ['steer_visual_area', { id: 'a', revision: 'layout2', area: 'whole window' }])
})

test('an edit after a same-area recheck uses the latest verified layout revision', async t => {
  const ui = areaComposer(t)
  const current = { ...layout, areaRevision: 'before' }
  ui.updatePlan('plan_progress', current)
  ui.type('Watch the top')
  ui.updatePlan('plan_progress', { ...layout, detail: 'Checking' })
  ui.updatePlan('plan_progress', { ...current, areaRevision: 'after' })
  ui.type('Watch the top right instead')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['steer_visual_area', { id: 'a', revision: 'after', area: 'top right' }]])
})

test('a draft cannot follow a layout watch away and back to its previous area', async t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', { ...layout, areaRevision: 'one' })
  ui.type('Watch the top')
  ui.updatePlan('plan_progress', { ...layout, areaRevision: 'two', layoutRegion: 'center' })
  ui.updatePlan('plan_progress', { ...layout, areaRevision: 'three' })
  ui.type('Watch the top right instead')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [])
})

test('typed control and text watch questions use elapsed time without extending the deadline', async t => {
  let now = 1000
  t.mock.method(performance, 'now', () => now)
  for (const [progress, goal] of [[watch, 'How long is left?'], [textWatch, 'How much time is left?']]) {
    const timed = { ...progress, remainingSeconds: 300 }
    const ui = watching(goal, timed)
    ui.run = () => assert.fail('time question started a request')
    const answers = []
    ui.notify = message => answers.push(message)
    now += 2500
    ui.plan.update('plan_progress', timed)
    await ui.submitComposer()
    assert.equal(ui.input.value, '')
    ui.input.value = goal
    ui.trackWatchDraft()
    ui.plan.update('plan_progress', { ...timed, remainingSeconds: 1 })
    await ui.submitComposer()
    assert.deepEqual(answers, ['298 seconds left.', '1 second left.'])
    now += 1000
    assert.equal(ui.plan.watchSeconds(), 0)
    assert.deepEqual(ui.calls, [])
  }
})

test('unavailable, recovering and replaced watch timers stay local and retain the draft', async () => {
  const goal = 'How long is left?'
  const timed = { ...watch, remainingSeconds: 10 }
  for (const change of [
    ui => { ui.state.state = 'idle' },
    ui => ui.plan.finish('a'),
    ui => ui.plan.update('plan_progress', { ...timed, status: 'recovering' }),
    ui => {
      ui.currentReq = 'b'
      ui.plan.start('b')
      ui.plan.update('plan_progress', { ...timed, req_id: 'b' })
    },
    ...[undefined, '10', 0, -1, 1.5, 301].map(remainingSeconds =>
      ui => ui.plan.update('plan_progress', { ...timed, remainingSeconds })),
  ]) {
    const ui = watching(goal, timed)
    change(ui)
    ui.run = () => assert.fail('unavailable timer started a request')
    let message
    ui.notify = value => { message = value }
    await ui.submitComposer()
    assert.match(message, /unavailable|no longer available/)
    assert.equal(ui.input.value, goal)
    assert.deepEqual(ui.calls, [])
  }
})

test('unrelated time questions follow normal submission', async () => {
  const idle = watching('')
  idle.plan.finish('a')
  idle.input.value = 'How long is left?'
  idle.run = () => idle.calls.push('run')
  await idle.submitComposer()
  assert.deepEqual(idle.calls, ['run'])
  const ui = watching('How much time is left in the game?')
  ui.run = () => ui.calls.push('run')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, ['run'])
})

test('pair watches only accept a complete replacement pair and one optional area', async () => {
  const pair = { ...watch, pairWatch: true, remainingSeconds: 45 }
  const goal = 'Watch for the Ready button or the Retry link in the middle right instead'
  const ui = watching(goal, pair)
  ui.updatePrompt()
  assert.match(ui.input.placeholder, /or the Retry link/)
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
  for (const label of [
    'Watch for the View in the browser button or the Retry link instead',
    'Watch for the Ready button or the View in the browser link in the top right instead',
  ]) {
    const named = watching(label, pair)
    await named.submitComposer()
    assert.deepEqual(named.calls, [['steer_watch', 'a', label]])
  }
  for (const bad of [
    watching(goal),
    watching('Watch for the Ready button instead', pair),
    watching('Watch for the text Ready or the Retry link instead', pair),
    watching('Watch for the Ready button or the Ready button instead', pair),
    watching('Watch for the Ready button or the Retry link then Save button instead', pair),
  ]) {
    await bad.submitComposer()
    assert.deepEqual(bad.calls, [])
    assert.ok(bad.input.value)
  }
})

test('text pairs can only switch to two different phrases', async () => {
  const pair = { ...textWatch, pairWatch: true }
  const goal = 'Watch for the text Ready or the text Failed in the top left instead'
  const ui = watching(goal, pair)
  ui.updatePrompt()
  assert.match(ui.input.placeholder, /or the text/)
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
  for (const bad of [watching(goal, textWatch), watching(goal.replace(' or the text Failed', ''), pair),
    watching(goal.replace('Failed', 'ready'), pair), watching(goal.replace('text Failed', 'Retry link'), pair)]) {
    await bad.submitComposer()
    assert.deepEqual(bad.calls, [])
    assert.ok(bad.input.value)
  }
})

test('timed monitor questions stay local and cannot extend or switch timers', async t => {
  let now = 1000
  t.mock.method(performance, 'now', () => now)
  for (const progress of [visual, layout, { ...monitor, following: true, windowNumber: 1, remainingSeconds: 60 }]) {
    const goal = 'How long is left?'
    const ui = watching(goal, progress)
    ui.run = () => assert.fail('timer query reached the planner')
    const answers = []
    ui.notify = message => answers.push(message)
    now += 2500
    ui.plan.update('plan_progress', progress)
    await ui.submitComposer()
    assert.deepEqual(answers, ['58 seconds left.'])
    assert.equal(ui.input.value, '')
    ui.input.value = goal
    ui.trackWatchDraft()
    ui.plan.start('b')
    ui.currentReq = 'b'
    ui.plan.update('plan_progress', { ...progress, req_id: 'b' })
    await ui.submitComposer()
    assert.match(answers[1], /no longer available/)
    assert.equal(ui.input.value, goal)
    await ui.submitComposer()
    assert.equal(answers[2], '60 seconds left.')
    assert.deepEqual(ui.calls, [])
    ui.plan.finish('b')
  }
})

test('recovering and untimed monitors retain time questions locally', async () => {
  const goal = 'How long is left?'
  const ui = watching(goal, layout)
  ui.run = () => assert.fail('timer query reached the planner')
  const answers = []
  ui.notify = message => answers.push(message)
  ui.plan.update('plan_progress', { ...layout, status: 'recovering' })
  await ui.submitComposer()
  assert.match(answers[0], /Rechecking/)
  ui.plan.update('plan_progress', monitor)
  await ui.submitComposer()
  assert.equal(answers[1], 'Watch time is unavailable.')
  assert.equal(ui.input.value, goal)
  assert.deepEqual(ui.calls, [])
})

test('area-only corrections preserve the active watch and reject stale drafts', async () => {
  for (const progress of [watch, textWatch, { ...watch, pairWatch: true }, { ...textWatch, pairWatch: true }]) {
    const goal = 'Watch the top-right instead.'
    const ui = watching(goal, progress)
    ui.run = () => assert.fail('area change reached planner')
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
    assert.equal(ui.input.value, '')
    ui.input.value = goal
    ui.trackWatchDraft()
    ui.plan.start('b')
    ui.currentReq = 'b'
    ui.plan.update('plan_progress', { ...progress, req_id: 'b' })
    await ui.submitComposer()
    assert.equal(ui.input.value, goal)
    assert.equal(ui.calls.length, 1)
    await ui.submitComposer()
    assert.deepEqual(ui.calls[1], ['steer_watch', 'b', goal])
  }
})

test('watch questions report only the active mode, area and live time locally', async t => {
  let now = 1000
  t.mock.method(performance, 'now', () => now)
  for (const [progress, mode, area] of [
    [{ ...watch, watchRegion: '' }, /Watching for a control/i, /whole window/i],
    [{ ...watch, pairWatch: true, watchRegion: 'middle right' }, /Watching for either of two controls/i, /middle right/i],
    [{ ...textWatch, watchRegion: 'top left' }, /Watching for text/i, /top left/i],
    [{ ...textWatch, pairWatch: true, watchRegion: '' }, /Watching for either of two phrases/i, /whole window/i],
    [{ ...layout, layoutRegion: 'bottom left', areaRevision: 'rev1' }, /Local layout watch/i, /bottom left/i],
    [{ ...visual, visualRegion: 'top right', areaRevision: 'rev2' }, /Local visual watch/i, /top right/i],
    [{ ...follow, windowNumber: 2 }, /Following window 2/i],
  ]) {
    const goal = progress.pairWatch ? 'Where are you watching?' : 'What are you watching?'
    const data = {
      ...progress, remainingSeconds: 32, detail: 'Private target', overview: 'Private title',
      lastChange: 'Private change', recentChanges: 'Private history',
    }
    const ui = progress.monitor ? monitoring(goal) : watching(goal, data)
    if (progress.monitor) {
      ui.plan.update('plan_progress', data)
      ui.trackWatchDraft()
    }
    ui.run = () => assert.fail('watch question reached the planner')
    const answers = []
    ui.notify = message => answers.push(message)
    now += 2000
    await ui.submitComposer()
    assert.equal(answers.length, 1)
    assert.match(answers[0], mode)
    if (area) assert.match(answers[0], area)
    assert.match(answers[0], /30 seconds left/i)
    assert.doesNotMatch(answers[0], /private/i)
    assert.equal(ui.input.value, '')
    assert.equal(progress.monitor ? ui.plan.monitorId() : ui.plan.watchId(), 'a')
    assert.deepEqual(ui.calls, [])
    ui.plan.finish('a')
  }
})

test('expired and replaced watches keep the question without answering for another request', async t => {
  let now = 1000
  t.mock.method(performance, 'now', () => now)
  for (const progress of [{ ...watch, watchRegion: 'center' }, layout]) {
    for (const replace of [false, true]) {
      const goal = 'What are you watching?'
      const timed = { ...progress, remainingSeconds: 1 }
      const ui = watching(goal, timed)
      ui.run = () => assert.fail('stale question reached the planner')
      let answer
      ui.notify = message => { answer = message }
      if (replace) {
        ui.plan.start('b')
        ui.currentReq = 'b'
        ui.plan.update('plan_progress', { ...timed, req_id: 'b' })
      } else {
        now += 1000
      }
      await ui.submitComposer()
      assert.equal(ui.input.value, goal)
      assert.doesNotMatch(answer, /seconds? left|watching for|local layout watch/i)
      assert.deepEqual(ui.calls, [])
      ui.plan.finish(ui.currentReq)
    }
  }
})

test('watch scope waits for the requested region and stays local without a watch', async () => {
  const data = { ...watch, remainingSeconds: 60, watchRegion: 'top left' }
  const ui = watching('Watch the middle-right instead.', data)
  ui.run = () => assert.fail('scope reached planner')
  let answer
  ui.notify = text => { answer = text }
  await ui.submitComposer()
  ui.input.value = 'What are you watching?'
  ui.trackWatchDraft()
  ui.plan.update('plan_progress', data)
  await ui.submitComposer()
  assert.match(answer, /Rechecking/)
  ui.plan.update('plan_progress', { ...data, watchRegion: 'middle right' })
  await ui.submitComposer()
  assert.match(answer, /middle right/)
  ui.plan.finish('a')
  ui.input.value = 'Where are you watching?'
  ui.trackWatchDraft()
  await ui.submitComposer()
  assert.equal(answer, 'No active watch.')
  assert.equal(ui.calls.length, 1)
})

test('guided watches report the current control and warn when steering drops later steps', async () => {
  const progress = { ...watch, completed: 2, total: 4, remainingSeconds: 50, watchRegion: '', guided: true }
  const ui = watching('What are you watching?', progress)
  const answers = []
  ui.notify = message => answers.push(message)
  await ui.submitComposer()
  assert.match(answers[0], /Step 2 of 3/)
  assert.equal(ui.calls.length, 0)
  for (const goal of ['Watch the top right instead', 'Watch for the Options button instead']) {
    const change = watching(goal, progress)
    change.notify = message => answers.push(message)
    const sendChange = change.send
    change.send = (...args) => {
      sendChange(...args)
      return { dropsSteps: true }
    }
    await change.submitComposer()
    assert.equal(change.plan.watchScope(), null)
    change.plan.update('plan_progress', { ...progress, guided: false })
    assert.doesNotMatch(change.plan.watchScope(), /Step/)
    assert.match(answers.at(-1), /remaining steps/)
    assert.deepEqual(change.calls, [['steer_watch', 'a', goal]])
  }
  for (const override of [{ completed: 4 }, { total: 7 }, { completed: 0 }, { pairWatch: true }]) {
    assert.doesNotMatch(watching('', { ...progress, ...override }).plan.watchScope(), /Step|Private/)
  }
})

test('a numbered area correction keeps the guide and waits for confirmed progress', async () => {
  const progress = { ...watch, completed: 2, total: 4, remainingSeconds: 50, watchRegion: '', guided: true }
  for (const step of ['two', '2']) {
    const goal = `Watch the top right for step ${step} instead`
    const ui = watching(goal, progress)
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
    assert.equal(ui.plan.watchScope(), null)
    ui.plan.update('plan_progress', { ...progress, watchRegion: 'top right' })
    assert.match(ui.plan.watchScope(), /Step 2 of 3.*top right/)
  }
  for (const change of [{ guided: false }, { completed: 1 }]) {
    const ui = watching('Watch the top right for step two instead', { ...progress, ...change })
    await ui.submitComposer()
    assert.equal(ui.calls.length, 0)
  }
})

test('visual guidance shows the text step and the later control separately', () => {
  const progress = { ...textWatch, completed: 1, total: 3, remainingSeconds: 50, watchRegion: 'top right', guided: true }
  const ui = watching('', progress)
  assert.match(ui.plan.watchScope(), /Step 1 of 2.*Watching for text.*top right/)
  ui.plan.update('plan_progress', { ...watch, completed: 2, total: 3, remainingSeconds: 45, watchRegion: '', guided: true })
  assert.match(ui.plan.watchScope(), /Step 2 of 2.*Watching for a control.*whole window/)
})

test('conditional text guidance numbers the pair only for a two-step handoff', () => {
  const progress = { ...textWatch, completed: 1, total: 3, remainingSeconds: 50, watchRegion: 'top right', guided: true, pairWatch: true }
  assert.match(watching('', progress).plan.watchScope(), /Step 1 of 2.*either of two phrases.*top right/)
  for (const change of [{ completed: 2 }, { total: 4 }, { guided: false }]) {
    assert.doesNotMatch(watching('', { ...progress, ...change }).plan.watchScope(), /Step/)
  }
})

test('replace a control for the active guide step and keep later steps', async () => {
  const progress = { ...watch, completed: 2, total: 4, remainingSeconds: 30, watchRegion: 'center', guided: true }
  for (const area of ['', ' in the top right', ' in the whole window']) {
    const goal = 'Watch for the Tools button' + area + ' for step two instead'
    const ui = watching(goal, progress)
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
    ui.plan.update('plan_progress', { ...progress, watchRegion: area === '' ? 'center' : area.includes('whole') ? '' : 'top right' })
    assert.match(ui.plan.watchScope(), /Step 2 of 3/)
    for (const override of [{ completed: 1 }, { guided: false }, { textWatch: true }, { pairWatch: true }]) {
      const rejected = watching(goal, { ...progress, ...override })
      await rejected.submitComposer()
      assert.equal(rejected.calls.length, 0)
    }
  }
})

test('a rejected duplicate keeps the correction draft and restores the active scope', async () => {
  const goal = 'Watch for the Preview button in the top right for step one instead'
  const ui = watching(goal, { ...watch, completed: 1, total: 3, remainingSeconds: 30, watchRegion: 'center', guided: true })
  ui.send = async () => { throw Error('That control is already a later step.') }
  await assert.rejects(ui.submitComposer(), /later step/)
  assert.equal(ui.input.value, goal)
  assert.match(ui.plan.watchScope(), /Step 1 of 2.*center/)
})

test('skip only the current nonfinal native guide step', async () => {
  const progress = { ...watch, completed: 1, total: 3, remainingSeconds: 30, watchRegion: 'center', guided: true }
  for (const goal of ['Skip step one', 'Skip step 1.']) {
    const ui = watching(goal, progress)
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
    ui.plan.update('plan_progress', { ...progress, completed: 2 })
    assert.match(ui.plan.watchScope(), /Step 2 of 2/)
  }
  for (const [goal, change] of [['Skip step two', {}], ['Skip step two', { completed: 2 }],
    ['Skip step one', { guided: false }], ['Skip step one', { textWatch: true }],
    ['Skip step one then click Save', {}]]) {
    const ui = watching(goal, { ...progress, ...change })
    await ui.submitComposer()
    assert.equal(ui.calls.length, 0)
    assert.equal(ui.input.value, goal)
  }
})

test('pause and resume stay bound to the active native guide', async () => {
  const progress = { ...watch, completed: 1, total: 3, remainingSeconds: 30, watchRegion: 'center', guided: true }
  for (const [goal, guidePaused] of [['Pause the guide', false], ['Pause the guide please', false], ['Resume the guide.', true]]) {
    const ui = watching(goal, { ...progress, guidePaused })
    if (guidePaused) assert.match(ui.plan.watchScope(), /Guide paused/)
    assert.equal(ui.plan.summary(), guidePaused ? "Guide paused · 1/3" : "Watching · 1/3")
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [['steer_watch', 'a', goal]])
    for (const change of [{ guided: false }, { textWatch: true }, { guidePaused: !guidePaused }]) {
      const rejected = watching(goal, { ...progress, guidePaused, ...change })
      await rejected.submitComposer()
      assert.equal(rejected.calls.length, 0)
    }
  }
})

test('skipped guide steps advance the cursor without verification credit', () => {
  const box = {}
  const plan = planProgress(box)
  plan.start('a')
  const steps = ['Window', 'First skipped', 'Verified', 'Second skipped', 'Next']
  plan.update('plan', { req_id: 'a', steps, skippedSteps: [1, 3] })
  plan.update('plan_progress', { ...event, guided: true, steerable: true, status: 'watching', completed: 4, total: 5 })
  assert.equal(plan.guideStep().step, 4)
  assert.equal(plan.summary(), 'Watching · 2/5')
  assert.match(box.innerHTML, /value="2" max="5"/)
  assert.doesNotMatch(box.innerHTML, /✓<\/b>(First|Second)/)
  assert.match(box.innerHTML, /✓<\/b>Verified/)
  plan.update('plan_progress', { ...event, status: 'complete', completed: 5, total: 5 })
  assert.equal(plan.summary(), 'Complete · 3/5')
  plan.start('b')
  plan.update('plan_progress', { ...event, req_id: 'b', completed: 2 })
  assert.equal(plan.summary(), 'Running · 2/2')
})

test('state starter and timer use the local layout watch without images', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  assert.match(consoleView(), /data-starter="Tell me when the progress bar reaches 100%".*Mac · Safety mode with screen access/)
  const ui = monitoring()
  ui.updatePlan('plan_progress', { ...layout, watchState: 'Saved', layoutRegion: 'top right', areaRevision: '1-0' })
  assert.equal(ui.timer.textContent, 'Watching · Saved · top right · 60s left')
  assert.equal(ui.plan.watchScope(), 'Watching · Saved · top right')
  ui.plan.finish('a')
  assert.equal(ui.plan.monitor(), null)
})

const stateWatch = { ...layout, watchState: 'Saved', layoutRegion: 'top left', areaRevision: 'state1' }

test('state corrections share the area revision and keep waiting questions local', async t => {
  const ui = areaComposer(t)
  const notices = []
  ui.notify = message => notices.push(message)
  ui.updatePlan('plan_progress', stateWatch)
  ui.type('What are you waiting for?')
  await ui.submitComposer()
  assert.match(notices.at(-1), /Saved · top left · 60 seconds left/)
  assert.deepEqual(ui.calls, [])
  ui.type('Watch for sync failure instead')
  await ui.submitComposer()
  assert.equal(ui.input.value, '')
  assert.deepEqual(ui.calls, [['steer_watch', { id: 'a', revision: 'state1', goal: 'tell me when a sync failure appears' }]])
  ui.type('What are you waiting for?')
  await ui.submitComposer()
  assert.match(notices.at(-1), /Rechecking/)
  ui.type('Watch the center instead')
  await ui.submitComposer()
  assert.equal(ui.calls.length, 1)
  ui.updatePlan('plan_progress', { ...stateWatch, watchState: 'Sync failure', areaRevision: 'state2', remainingSeconds: 44 })
  ui.updatePlan('plan_progress', stateWatch)
  assert.match(ui.timer.textContent, /Sync failure · top left · 44s/)
  ui.type('')
  ui.type('Actually, tell me when it says saved.')
  await ui.submitComposer()
  assert.deepEqual(ui.calls[1], ['steer_watch', { id: 'a', revision: 'state2', goal: 'tell me when it says saved' }])
})

test('state corrections reject unknown targets, extra actions and stale drafts', async t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', stateWatch)
  for (const goal of ['Watch for private text instead', 'Actually, tell me when it says saved then click OK',
    'Watch for sync failure instead and click', 'Actually, tell me when it says saved for two minutes']) {
    ui.type(goal)
    await ui.submitComposer()
    assert.equal(ui.input.value, goal)
  }
  ui.type('Watch for sync failure instead')
  ui.updatePlan('plan_progress', { ...stateWatch, areaRevision: 'state2', layoutRegion: 'center' })
  await ui.submitComposer()
  ui.stopTask()
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['stop', {}]])
})

test('state watch correction in compact compose preserves edits and rejects expired revisions', async t => {
  const ui = areaComposer(t)
  ui.floating = true
  ui.widgetView = 'compose'
  ui.updatePlan('plan_progress', stateWatch)
  const button = { setAttribute() {} }
  ui.updateWatchButton(button, false)
  assert.equal(button.hidden, false)
  let done
  ui.send = () => new Promise(resolve => { done = resolve })
  ui.type('Watch for loading to stop instead')
  const submitted = ui.submitComposer()
  ui.type('new draft')
  done()
  await submitted
  assert.equal(ui.input.value, 'new draft')
  ui.updatePlan('plan_progress', { ...stateWatch, areaRevision: 'state3', remainingSeconds: 1 })
  ui.plan.watchSeconds = () => 0
  ui.send = () => assert.fail('expired correction sent')
  ui.type('Watch for sync failure instead')
  await ui.submitComposer()
  assert.equal(ui.input.value, 'Watch for sync failure instead')
})

test('plain layout and visual watches explain why state corrections are unavailable', async () => {
  for (const monitor of [layout, visual]) {
    for (const goal of ['Watch for sync failure instead', 'Actually, tell me when it says saved']) {
      const ui = watching(goal, monitor)
      const notices = []
      ui.notify = message => notices.push(message)
      ui.run = () => assert.fail('correction reached the planner')
      await ui.submitComposer()
      assert.equal(notices.at(-1), 'State changes only work during a screen state watch.')
      assert.equal(ui.input.value, goal)
      assert.deepEqual(ui.calls, [])
      ui.plan.finish('a')
    }
  }
})

test('state corrections give local guidance during control watches and after they end', async () => {
  for (const goal of ['Watch for an error instead', 'Actually, tell me when it says saved']) {
    const ui = watching(goal)
    const notices = []
    ui.notify = message => notices.push(message)
    ui.run = () => assert.fail('correction reached the planner')
    await ui.submitComposer()
    assert.match(notices.at(-1), /^Name one control/)
    ui.plan.finish('a')
    ui.state.state = 'idle'
    ui.currentReq = ''
    await ui.submitComposer()
    assert.equal(notices.at(-1), 'That watch is no longer available.')
    assert.equal(ui.input.value, goal)
    assert.deepEqual(ui.calls, [])
  }
})

test('state redirects replace the old plan goal and keep the earliest deadline', t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const box = {}
  const plan = planProgress(box)
  const original = 'Watch the top left locally for up to 1 minute. Check twice for this state: Saved. No images or input.'
  plan.update('plan', { req_id: 'a', steps: ['Inspect', original] })
  plan.update('plan_progress', stateWatch)
  assert.ok(box.innerHTML.includes(original))
  plan.update('plan_progress', { ...stateWatch, remainingSeconds: 8 })
  assert.ok(box.innerHTML.includes(original))
  plan.update('plan_progress', { ...stateWatch, watchState: 'Sync failure', areaRevision: 'state2' })
  assert.match(box.innerHTML, /Sync failure · top left/)
  assert.doesNotMatch(box.innerHTML, /Saved/)
  assert.match(box.innerHTML, /Check twice.*No images or input/)
  plan.update('plan_progress', { ...stateWatch, areaRevision: 'state3' })
  assert.ok(box.innerHTML.includes(original))
  assert.ok(plan.watchSeconds() <= 8)
})

test('Local Voice links only to the verified console watch in Device-only Safety', t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', prefs: { local_only: true, screen: true } })
  ui.updatePlan('plan_progress', layout)
  assert.equal(ui.localVoiceWatch(), null)
  ui.updatePlan('plan_progress', stateWatch)
  const watch = ui.localVoiceWatch()
  assert.equal(watch.revision, 'state1')
  for (const [obj, key, value] of [
    [ui, 'connected', true], [ui, 'voiceStarting', true], [ui, 'currentReq', 'other'],
    [ui.state, 'mode', 'yolo'], [ui.state.prefs, 'local_only', false],
    [ui.state.prefs, 'screen', false], [watch, 'pending', true],
  ]) {
    const old = obj[key]
    obj[key] = value
    assert.equal(ui.localVoiceWatch(), null)
    obj[key] = old
  }
  ui.updatePlan('plan_progress', { ...stateWatch, areaRevision: 'state2' })
  assert.notEqual(ui.localVoiceWatch(), watch)
  ui.plan.watchSeconds = () => 0
  assert.equal(ui.localVoiceWatch(), null)
})

test('accepted Local Voice changes disable steering until verified and ignore late replies', async t => {
  const { localVoice } = await import('../public/local-voice.js')
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', prefs: { local_only: true, screen: true } })
  ui.updatePlan('plan_progress', stateWatch)
  const fields = {}, notices = []
  const field = id => fields[id] ??= { value: '', showModal() { this.open = true }, close() { this.open = false } }
  globalThis.document = { getElementById: field, addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  let finish
  localVoice({
    ready: () => ({ watch: ui.localVoiceWatch(), settings: 'device', label: 'This watch only' }),
    queued: watch => ui.markMonitorPending(watch, 'state'),
    notify: value => notices.push(value),
    send: () => new Promise(resolve => { finish = resolve }),
  })
  function submit(goal) {
    field('local-open').onclick()
    field('local-transcript').value = goal
    return field('local-submit').onclick()
  }
  const first = submit('Watch for sync failure instead')
  finish({ queued: true, answer: 'Queued' })
  await first
  assert.equal(ui.answer.textContent, 'Updating watch target…')
  assert.equal(ui.localVoiceWatch(), null)
  assert.ok(ui.areas.every(button => button.disabled))
  const next = { ...stateWatch, areaRevision: 'state2', watchState: 'Sync failure' }
  ui.updatePlan('plan_progress', next)
  assert.equal(ui.localVoiceWatch().target, 'Sync failure')
  assert.ok(ui.areas.every(button => !button.disabled))
  const late = submit('Watch for saving instead')
  ui.updatePlan('plan_progress', { ...next, areaRevision: 'state3', watchState: 'Saving' })
  finish({ queued: true, answer: 'Late' })
  await late
  assert.equal(ui.localVoiceWatch().target, 'Saving')
  assert.ok(ui.areas.every(button => !button.disabled))
  assert.deepEqual(notices, ['Queued'])
})

test('phase147_ui_button requires fresh trusted text and the matching checkpoint', async () => {
  assert.match(widget(), /id="agent-edit"[^>]*maxlength="128"/)
  const sent = []
  const nodes = {}
  const ui = {
    $: key => nodes[key] ??= {},
    lastRequest: { id: 'task' }, fitPill() {}, TextEncoder, state: { state: 'paused' },
    send: (op, data) => sent.push([op, { ...data }]),
  }
  runInNewContext(app.match(/^function agentCheckpoint\(payload\) \{\n[\s\S]*?\n\}$/m)[0], ui)
  const trusted = { isTrusted: true }
  const point = { req_id: 'task', nonce: 'first' }
  ui.agentCheckpoint(point)
  const edit = nodes['#agent-edit'], button = nodes['#agent-correct']
  const late = button.onclick
  edit.value = 'Screen text'
  edit.oninput({ isTrusted: false })
  await button.onclick(trusted)
  edit.value = 'Lowest price'
  edit.oninput(trusted)
  await button.onclick({ isTrusted: false })
  ui.agentCheckpoint({ ...point, nonce: 'next' })
  await late(trusted)
  assert.equal(edit.value, '')
  ui.agentCheckpoint({ ...point, closed: true })
  assert.equal(button.hidden, false)
  assert.deepEqual(sent, [])
  edit.value = 'é'.repeat(65)
  edit.oninput(trusted)
  assert.equal(button.disabled, true)
  edit.value = 'é'.repeat(64)
  edit.oninput(trusted)
  assert.equal(button.disabled, false)
  edit.value = 'Sort by price'
  edit.oninput(trusted)
  const enter = { ...trusted, key: 'Enter', preventDefault() {} }
  await edit.onkeydown({ ...enter, isComposing: true })
  await edit.onkeydown({ ...enter, repeat: true })
  assert.deepEqual(sent, [])
  await edit.onkeydown(enter)
  assert.match(edit.placeholder, /Resume/)
  assert.equal(edit.value, '')
  await button.onclick(trusted)
  assert.deepEqual(sent, [['correct_agent', { req_id: 'task', nonce: 'next', text: 'Sort by price' }]])
  ui.agentCheckpoint({ ...point, nonce: 'next', closed: true })
  assert.equal(edit.hidden, true)
  assert.equal(edit.value, '')
})

test('phase147 paused widget does not open the command composer after submitting or closing', () => {
  const button = { taskId: 'paused' }
  let composed = 0
  const ui = {
    floating: true, widgetView: 'compact', $: () => button, compose() { composed++ },
    document: { addEventListener(_, handler) { ui.keydown = handler } },
  }
  runInNewContext(app.slice(app.indexOf('  let lastEsc ='), app.indexOf('\n}', app.indexOf('  let lastEsc ='))), ui)
  const event = { key: 'Enter', isTrusted: true, target: { closest: () => null }, preventDefault() {} }
  ui.keydown(event)
  ui.keydown({ ...event, key: 's' })
  assert.equal(composed, 0)
  button.taskId = null
  ui.keydown(event)
  assert.equal(composed, 1)
})

test('phase147 Resume waits for Change acknowledgement and never runs automatically', async () => {
  const nodes = {}
  const calls = []
  let reply
  const ui = {
    $: key => nodes[key] ??= { focus() {} },
    lastRequest: { id: 'task' }, fitPill() {}, TextEncoder, floating: true,
    state: { state: 'paused' },
    send(op) {
      calls.push(op)
      if (op === 'correct_agent') return new Promise((resolve, reject) => { reply = { resolve, reject } })
    },
  }
  runInNewContext(composer, ui)
  const point = { req_id: 'task', nonce: 'one' }
  const trusted = { isTrusted: true }
  const resume = ui.$('.resume')
  const stop = ui.$('.stop')
  const input = ui.$('#agent-edit')
  const change = ui.$('#agent-correct')
  function submit() {
    input.value = 'Lowest price'
    input.oninput(trusted)
    return change.onclick(trusted)
  }
  ui.agentCheckpoint(point)
  const rejected = submit()
  ui.agentCheckpoint(point)
  assert.equal(resume.disabled, true)
  assert.ok(!stop.disabled)
  await ui.resumeTask()
  reply.reject(new Error('denied'))
  await rejected
  assert.equal(resume.disabled, false)
  assert.equal(input.disabled, false)
  assert.equal(input.value, 'Lowest price')
  assert.deepEqual(calls, ['correct_agent'])

  const late = submit()
  const stale = reply
  ui.agentCheckpoint({ ...point, closed: true })
  assert.equal(resume.disabled, false)
  ui.lastRequest.id = 'new'
  ui.agentCheckpoint({ req_id: 'new', nonce: 'two' })
  const accepted = submit()
  stale.resolve()
  await late
  assert.equal(resume.disabled, true)
  await ui.resumeTask()
  reply.resolve()
  await accepted
  assert.equal(resume.disabled, false)
  assert.match(input.placeholder, /Resume/)
  assert.deepEqual(calls, ['correct_agent', 'correct_agent', 'correct_agent'])
  await ui.resumeTask()
  assert.equal(calls.at(-1), 'resume')
  assert.doesNotMatch(input.placeholder, /Resume/)
  assert.equal(input.disabled, true)
})

test('phase148 Finder Back hint needs an eligible checkpoint and explicit typed input', async () => {
  const nodes = {}, sent = []
  const ui = {
    $: key => nodes[key] ??= {},
    state: { state: 'paused' }, lastRequest: { id: 'task' }, fitPill() {}, TextEncoder,
    send: (op, data) => sent.push([op, { ...data }]),
  }
  runInNewContext(composer, ui)
  const timers = []
  ui.Date = { now: () => 100 }
  ui.setTimeout = (fn, delay) => timers.push({ fn, delay })
  const point = { req_id: 'task', nonce: 'a', finderBack: true, finderBackExpires: 150 }
  ui.agentCheckpoint(point)
  const edit = nodes['#agent-edit']
  assert.match(edit.placeholder, /Go back/)
  assert.equal(timers[0].delay, 50)
  ui.agentCheckpoint({ ...point, nonce: 'later', finderBackExpires: 200 })
  ui.Date.now = () => 150
  timers[0].fn()
  assert.match(edit.placeholder, /Go back/)
  ui.Date.now = () => 200
  timers[1].fn()
  assert.doesNotMatch(edit.placeholder, /Go back/)
  assert.deepEqual(sent, [])
  ui.agentCheckpoint(point)
  assert.doesNotMatch(edit.placeholder, /Go back/)
  assert.equal(edit.value, '')
  const enter = { isTrusted: true, key: 'Enter', preventDefault() {} }
  edit.value = 'Undo that step'
  edit.oninput({ isTrusted: false })
  await edit.onkeydown(enter)
  assert.deepEqual(sent, [])
  edit.oninput(enter)
  await edit.onkeydown(enter)
  assert.deepEqual(sent, [['correct_agent', { req_id: 'task', nonce: 'a', text: 'Undo that step' }]])
  ui.agentCheckpoint({ ...point, nonce: 'b', finderBack: false })
  assert.doesNotMatch(edit.placeholder, /Go back/)
  assert.equal(edit.value, '')
})

test('reviewed visual and quiet commands require a verified current watch with images enabled', t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', prefs: { local_only: true, screen: true, pixels: true } })
  ui.updatePlan('plan_progress', verified)
  assert.equal(ui.localVoiceWatch(), null)
  for (const watchMode of ['Visual changes', 'First visual change', 'Quiet']) {
    const offer = { ...verified, watchMode, areaRevision: watchMode }
    ui.updatePlan('plan_progress', offer)
    const link = ui.localVoiceWatch()
    assert.equal(link.revision, watchMode)
    assert.equal(link.watchMode, watchMode)
    ui.state.prefs.pixels = false
    assert.equal(ui.localVoiceWatch(), null)
    ui.state.prefs.pixels = true
    ui.markMonitorPending(link, 'area')
    assert.equal(ui.localVoiceWatch(), null)
    assert.equal(ui.localVoiceWatch(true), link)
    ui.updatePlan('plan_progress', { ...offer, watchMode: undefined, areaRevision: undefined })
    assert.equal(ui.localVoiceWatch(true), link)
    assert.equal(ui.answer.textContent, 'Updating watch area…')
  }
})

test('reviewed quiet area edits stay on their captured watch and cannot start a new task', async t => {
  const { localVoice } = await import('../public/local-voice.js')
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', prefs: { local_only: true, screen: true, pixels: true } })
  const offer = { ...verified, watchMode: 'Quiet' }
  ui.updatePlan('plan_progress', offer)
  const fields = {}, calls = []
  const field = id => fields[id] ??= { value: '', showModal() { this.open = true }, close() { this.open = false } }
  globalThis.document = { getElementById: field, addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  localVoice({
    ready: () => ({ watch: ui.localVoiceWatch(), settings: 'device', label: 'Quiet' }),
    queued: (watch, kind) => ui.markMonitorPending(watch, kind),
    notify() {},
    run: () => assert.fail('watch command started a task'),
    send: async (op, data) => {
      calls.push([op, data])
      return { queued: true, areaChanged: true, answer: 'Queued' }
    },
  })
  field('local-open').onclick()
  assert.equal(field('local-auto').disabled, true)
  const goal = 'Watch the center instead'
  field('local-transcript').value = goal
  await field('local-submit').onclick()
  assert.deepEqual(calls, [['local_voice_watch', { id: offer.req_id, revision: offer.areaRevision, settings: 'device', goal }]])
  assert.equal(ui.answer.textContent, 'Updating watch area…')
  assert.equal(ui.localVoiceWatch(), null)
  ui.updatePlan('plan_progress', { ...offer, areaRevision: 'center', visualRegion: 'center' })
  field('local-open').onclick()
  field('local-transcript').value = 'Stop'
  ui.updatePlan('plan_progress', { ...offer, areaRevision: 'next' })
  await field('local-submit').onclick()
  assert.equal(calls.length, 1)
  assert.match(field('local-status').textContent, /Watch changed/)
})

test('phase157 reviewed visual point uses Local Voice once and leaves no editable or learned label', async () => {
  const { localVoice } = await import('../public/local-voice.js')
  const fields = {}, calls = [], learned = []
  const field = id => fields[id] ??= { value: '', showModal() { this.open = true }, close() { this.open = false } }
  globalThis.document = { getElementById: field, addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  const ui = {
    crypto: { randomUUID: () => 'hint' }, $: field, state: { state: 'idle', mode: 'drive' },
    currentReq: '', submitted: null, learningSession: 0, preferenceChange: null, floating: false,
    main: true, plan: { start() {} }, renderMonitor() {}, clearTimeout, noticeTimer: null,
    seenResults: new Set(), seenPrompts: new Set(), seen: () => false, ui: { answer() {} },
    failed: (_, err) => assert.fail(String(err)), protect() {}, refresh() {}, answer() {},
    lessons: { observe: goal => learned.push(goal) },
    send: async (op, data) => {
      calls.push([op, { ...data }])
      ui.started({ req_id: data.id, goal: 'Point to a visible button', desktop: true, pointOnly: true })
      return { answer: 'Look in the center.', executed: false, located: true, pointOnly: true }
    },
  }
  runInNewContext(app.slice(app.indexOf('function started('), app.indexOf('function failed(')) +
    app.slice(app.indexOf('async function run('), app.indexOf('function renderClocks(')), ui)
  let task
  ui.dictation = localVoice({
    ready: () => ({ settings: 'device', label: 'Local answers only' }),
    run: (goal, aloud, options) => { task = ui.run('', '', { goal, aloud, ...options }) },
    send: () => assert.fail('unexpected tool call'),
    notify: message => assert.fail(message),
  })
  field('local-open').onclick()
  const goal = 'Point to Refresh visually'
  field('local-transcript').value = goal
  field('local-transcript').oninput()
  assert.equal(calls.length, 0)
  field('local-submit').onclick()
  await task
  assert.deepEqual(calls, [['local_voice_run', { id: 'hint', goal }]])
  assert.equal(field('local-transcript').value, '')
  assert.deepEqual({ ...ui.lastRequest }, { id: 'hint', pointOnly: true })
  assert.equal(ui.pendingPreview, null)
  assert.equal(ui.submitted, null)
  assert.deepEqual(learned, [])
  field('local-open').onclick()
  assert.equal(field('local-context').hidden, true)
  field('local-cancel').onclick()
})

test('phase157 halting a visual point shows Stopped once without Edit or replay', () => {
  const answers = []
  const ui = {
    $: () => ({}), main: true, floating: false, seenPrompts: new Set(), seenResults: new Set(),
    submitted: { id: 'hint', goal: 'Point to Refresh visually' }, currentReq: 'hint',
    plan: { start() {}, finish() {} }, renderMonitor() {}, clearTimeout, noticeTimer: null,
    ui: { answer: (...args) => answers.push(args), halt() {}, config: { stopPreview() {} } },
    dictation: null, state: null, payload: { end_voice: false }, kind: 'halt', consoleControlEvent() {},
  }
  runInNewContext(app.slice(app.indexOf('const plain ='), app.indexOf('// Size to the actual')) +
    app.slice(app.indexOf('function editButton('), app.indexOf('// A sign-in')) +
    app.slice(app.indexOf('function started('), app.indexOf('const productPage')) +
    "function halt() { switch ('halt') {" + app.slice(app.indexOf("case 'halt':"), app.indexOf("case 'widget_blur':")) + '}}', ui)
  ui.started({ req_id: 'hint', goal: 'Point to a visible button', desktop: true, pointOnly: true })
  ui.halt()
  ui.failed('hint', 'Stopped')
  assert.deepEqual(answers.map(([text]) => text), ['', 'Stopped'])
  assert.equal(ui.editButton('hint'), '')
  assert.equal(ui.pendingPreview, null)
  assert.equal(ui.lastRequest?.goal, undefined)
  assert.equal(ui.submitted, null)
})

test('phase158 only reviewed Stop keeps the original watch revision through a change', async t => {
  const { localVoice } = await import('../public/local-voice.js')
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', prefs: { local_only: true, screen: true } })
  const fields = {}, calls = []
  const field = id => fields[id] ??= { value: '', showModal() { this.open = true }, close() { this.open = false } }
  globalThis.document = { getElementById: field, addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  let settings = 'device'
  localVoice({
    ready: () => {
      const watch = ui.localVoiceWatch(true)
      return { watch, settings, label: watch?.pending ? 'Updating' : watch?.target }
    },
    run: () => assert.fail('watch transcript reached the planner'),
    notify() {},
    send: async (op, data) => { calls.push([op, data]); return { answer: 'Watch stopped.' } },
  })
  const open = () => field('local-open').onclick()
  const submit = goal => {
    field('local-transcript').value = goal
    return field('local-submit').onclick()
  }
  const offer = revision => ui.updatePlan('plan_progress', { ...stateWatch, areaRevision: revision, watchState: revision })
  offer('9-0')
  open()
  ui.markMonitorPending(ui.localVoiceWatch(), 'state')
  await submit('Stop then click')
  await submit('What are you watching?')
  assert.equal(calls.length, 0)
  await submit('Stop')
  assert.deepEqual(calls.pop(), ['local_voice_watch', { id: stateWatch.req_id, revision: '9-0', settings, goal: 'Stop' }])
  open()
  offer('9-1')
  await submit('Watch the center instead')
  settings = 'changed'
  await submit('Stop')
  settings = 'device'
  assert.equal(calls.length, 0)
  await submit('Stop the watch.')
  assert.deepEqual(calls.pop(), ['local_voice_watch', { id: stateWatch.req_id, revision: '9-0', settings, goal: 'Stop the watch.' }])
  open()
  offer('13-0')
  await submit('Stop')
  assert.equal(calls.length, 0)
  const layout = areaRevision => ui.updatePlan('plan_progress', {
    ...stateWatch, watchState: undefined, watchMode: 'Layout changes', areaRevision,
  })
  layout('14-0')
  open()
  await submit('Stop')
  assert.deepEqual(calls.pop(), ['local_voice_watch', { id: stateWatch.req_id, revision: '14-0', settings, goal: 'Stop' }])
  open()
  layout('14-1')
  await submit('What disappeared?')
  assert.equal(calls.length, 0)
  await submit('Stop watching')
  assert.deepEqual(calls.pop(), ['local_voice_watch', { id: stateWatch.req_id, revision: '14-0', settings, goal: 'Stop watching' }])
  open()
  ui.markMonitorPending(ui.localVoiceWatch(), 'area')
  assert.equal(ui.localVoiceWatch(true), null)
  await submit('Stop')
  assert.equal(calls.length, 0)
  layout('14-2')
  open()
  ui.plan.watchSeconds = () => 0
  await submit('Stop')
  assert.equal(calls.length, 0)
})

test('phase176 learning requires more than a verified final effect', async () => {
  const goal = 'Scroll down and click Pricing'
  for (const partial of [true, false]) {
    const learned = []
    const input = { value: goal }
    const ui = {
      $: () => input, state: { state: 'idle', mode: 'drive' }, crypto: { randomUUID: () => 'task' },
      pendingPreview: null, learningSession: 0, learnedDraft: null, preferenceChange: null,
      currentReq: '', submitted: null, dictation: null, main: false, floating: false, fitDraft() {},
      answer() {}, failed: (_, err) => assert.fail(String(err)), lessons: { observe: text => learned.push(text) },
      send: async () => ({ answer: 'Result', verified: true, ...(partial && { final_effect_only: true }) }),
    }
    runInNewContext(app.slice(app.indexOf('async function run('), app.indexOf('function renderClocks(')), ui)
    await ui.run()
    assert.deepEqual(learned, partial ? [] : [goal])
  }
})

test('phase185 comparisons only use the idle typed console operation', async () => {
  const goal = 'Compare window totals in Atlas and Cedar'
  const ui = watching(goal, { req_id: 'a', status: 'running' })
  ui.run = () => assert.fail('planner')
  ui.send = (op, data) => {
    ui.calls.push([op, data.goal])
    return { message: 'Comparison unavailable.' }
  }
  await ui.submitComposer()
  ui.currentReq = ''
  ui.state.state = 'idle'
  ui.learnedDraft = goal
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [])
  ui.learnedDraft = null
  ui.notify = message => ui.calls.push(message)
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['compare_totals', goal], 'Comparison unavailable.'])
})

test('phase186 typed count questions stay bound to the verified layout revision', async t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', settings_id: 'device', prefs: { local_only: true, screen: true } })
  const offer = { ...verified, visual: false, layout: true, watchMode: 'Layout changes' }
  ui.updatePlan('plan_progress', offer)
  const notices = []
  ui.notify = text => notices.push(text)
  ui.send = (op, data) => {
    ui.calls.push([op, data.revision, data.goal])
    return { answer: 'One fewer button.' }
  }
  for (const goal of ['What disappeared?', 'What was replaced?', 'What came back?']) {
    ui.type(goal)
    await ui.submitComposer()
    assert.deepEqual(ui.calls.at(-1), ['local_voice_watch', offer.areaRevision, goal])
    assert.equal(notices.at(-1), 'One fewer button.')
  }
  ui.type('What disappeared?')
  const pending = ui.submitComposer()
  ui.updatePlan('plan_progress', { ...offer, areaRevision: 'new', layoutRegion: 'center' })
  await pending
  assert.equal(notices.length, 3)
  await ui.submitComposer()
  assert.equal(ui.calls.length, 4)
  assert.match(notices.at(-1), /verified layout watch/)
})

function watchForm(ui) {
  const form = {}
  const select = ui.$
  ui.$ = selector => selector === '#composer' ? form : select(selector)
  ui.input.addEventListener = (key, handler) => { ui.input[key] = handler }
  let pending
  ui.protect = (_, action) => { pending = action() }
  const start = app.indexOf("  $('#goal').addEventListener('input', trackWatchDraft)")
  runInNewContext(app.slice(start, app.indexOf("  document.addEventListener('click'", start)), ui)
  return text => {
    ui.input.value = text
    ui.input.input({ inputType: 'insertText' })
    form.onsubmit({ preventDefault() {} })
    return pending
  }
}

test('watch form answers bounded summary questions and scopes help to available controls', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  for (const progress of [monitor, follow, layout, { ...visual, areaRevision: 'one' }]) {
    const ui = monitoring('')
    const submit = watchForm(ui)
    ui.plan.update('plan_progress', { ...progress, recentChanges: 'Recent only.' })
    ui.renderMonitor()
    const seconds = ui.plan.watchSeconds()
    const tracked = !!(progress.layout || progress.visual)
    ui.run = () => assert.fail('started a request')
    await submit('What can I ask?')
    assert.match(ui.answer.textContent, /What changed\?/)
    assert.equal(ui.answer.textContent.includes('What changed recently?'), tracked)
    assert.equal(ui.answer.textContent.includes('Watch the top right instead'), !ui.picker.hidden)
    assert.equal(ui.answer.textContent.includes('How long is left?'), !!seconds)
    await submit(' ANY changes? ')
    assert.equal(ui.answer.textContent, monitor.lastChange)
    assert.equal(ui.input.value, '')
    for (const question of ["What's changed so far?", 'What’s changed so far?', 'What has changed so far?']) {
      await submit(question)
      assert.equal(ui.input.value, tracked ? '' : question)
      assert.equal(ui.answer.textContent, tracked ? 'Recent only.' : monitor.lastChange)
    }
    assert.equal(ui.plan.watchSeconds(), seconds)
    assert.deepEqual(ui.calls, [])
    ui.stopTask()
  }
})

test('watch form clears help on expiry and binds summaries to the original request', async t => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const ui = monitoring('')
  const submit = watchForm(ui)
  ui.run = () => assert.fail('started a request')
  ui.notify = text => { ui.notice = text }
  ui.plan.update('plan_progress', visual)
  await submit('What can I ask?')
  t.mock.timers.tick(3000)
  assert.equal(ui.answer.textContent, '')
  await submit('Any changes?')
  assert.match(ui.notice, /Rechecking/)
  assert.equal(ui.input.value, 'Any changes?')
  ui.plan.update('plan_progress', { ...visual, lastChange: 'Resumed.' })
  await ui.submitComposer()
  assert.equal(ui.answer.textContent, 'Resumed.')
  ui.input.value = 'Any changes?'
  ui.trackWatchDraft()
  ui.plan.start('b')
  ui.currentReq = 'b'
  ui.plan.update('plan_progress', { ...monitor, req_id: 'b', lastChange: 'Other.' })
  ui.renderMonitor()
  await ui.submitComposer()
  assert.match(ui.notice, /watch ended/)
  assert.equal(ui.answer.textContent, '')
  assert.deepEqual(ui.calls, [])
})

test('watch form preserves Stop, busy controls and unrelated drafts', async () => {
  for (const text of ['Stop', 'stop.', 'cancel']) {
    const ui = monitoring('')
    await watchForm(ui)(text)
    assert.deepEqual(ui.calls, [['stop', undefined, undefined]])
    assert.equal(ui.panel.hidden, true)
  }
  for (const text of ['Any changes? Then stop', 'What can I ask? Open Notes', 'Any changes to the plan?']) {
    const ui = monitoring('')
    await watchForm(ui)(text)
    assert.equal(ui.input.value, text)
    assert.equal(ui.answer.textContent, '')
    assert.deepEqual(ui.calls, [])
  }
  for (const text of ['Any changes?', "What's changed so far?", 'What can I ask?']) {
    const ui = runningConsole('')
    ui.reply = {}
    await watchForm(ui)(text)
    assert.deepEqual(ui.calls, [['typed_control', 'a', '5', null, text]])
    const idle = monitoring('')
    idle.plan.finish('a')
    idle.currentReq = ''
    idle.state.state = 'idle'
    idle.run = () => idle.calls.push(idle.input.value)
    await watchForm(idle)(text)
    assert.deepEqual(idle.calls, [text])
  }
})

test('watch form keeps area and state corrections ahead of local answers', async t => {
  const ui = areaComposer(t)
  const submit = watchForm(ui)
  ui.notify = text => { ui.notice = text }
  ui.updatePlan('plan_progress', verified)
  await submit('What can I ask?')
  await submit('Actually, tell me when it says saved')
  assert.match(ui.notice, /State changes only/)
  await submit('Watch the far side instead')
  assert.match(ui.notice, /Choose one area/)
  await submit('Watch the top right instead')
  assert.deepEqual(ui.calls, [['steer_visual_area', { id: 'a', revision: verified.areaRevision, area: 'top right' }]])
  await submit('Any changes?')
  assert.equal(ui.input.value, 'Any changes?')
  assert.equal(ui.answer.textContent, 'Updating watch area…')
  assert.equal(ui.calls.length, 1)
})

test('phase198 Find drafts bind to one request, ticket and correction token', async () => {
  const text = 'Actually, look for Search instead'
  const card = { req_id: 'a', ticket: '5', findToken: 'f1', closed: false }
  const draft = (ui, value) => { ui.input.value = value; ui.trackWatchDraft() }
  for (const change of ['success', 'closed', 'replaced', 'settled', 'halt', 'wrong request', 'wrong ticket',
    'late opening', 'new task', 'planner', 'history', 'unacknowledged', 'new draft']) {
    const ui = runningConsole('', false)
    ui.send = (op, data) => {
      ui.calls.push([op, JSON.parse(JSON.stringify(data))])
      if (change === 'new draft') draft(ui, 'Actually, find Notes instead')
      return { acked: true, redirected: change !== 'unacknowledged' }
    }
    if (change === 'late opening') draft(ui, text)
    ui.consoleControlEvent('find_target', {
      ...card, req_id: change === 'wrong request' ? 'b' : 'a', ticket: change === 'wrong ticket' ? '4' : '5',
    })
    if (change === 'success') assert.match(ui.input.placeholder, /look for/)
    draft(ui, text)
    if (change === 'closed') ui.consoleControlEvent('find_target', { ...card, closed: true })
    if (change === 'replaced') ui.consoleControlEvent('find_target', { ...card, findToken: 'f2' })
    if (change === 'settled' || change === 'halt') ui.consoleControlEvent(change, card)
    if (change === 'planner') ui.consoleControlEvent('agent_checkpoint', { req_id: 'a', nonce: 'one' })
    if (change === 'history') ui.trackWatchDraft({ inputType: 'historyUndo' })
    if (change === 'new task') {
      ui.lastRequest = { id: 'b' }
      ui.currentReq = 'b'
      ui.consoleControlEvent('request', { req_id: 'b', controlTicket: '6' })
    }
    await ui.submitComposer()
    const sent = ['success', 'new draft', 'unacknowledged'].includes(change)
    assert.deepEqual(ui.calls, sent ? [['typed_control', { req_id: 'a', ticket: '5', findToken: 'f1', text }]] : [], change)
    assert.equal(ui.input.value, change === 'success' ? '' : change === 'new draft' ? 'Actually, find Notes instead' : text, change)
  }
})

test('phase198 Find accepts only explicit corrections and never borrows a planner draft', async () => {
  const card = { req_id: 'a', ticket: '5', findToken: 'f1' }
  for (const text of ['Actually, use Documents', 'Actually, Search instead', 'Actually, find Search',
    'Actually, find Search instead!!', 'Actually, find Search\n instead', 'Actually, find ' + 's'.repeat(81) + ' instead']) {
    const ui = runningConsole('', false)
    ui.consoleControlEvent('find_target', card)
    ui.input.value = text
    ui.trackWatchDraft()
    await ui.submitComposer()
    assert.deepEqual(ui.calls, [])
    assert.equal(ui.input.value, text)
  }
  const text = 'Actually, find Search instead!'
  const planner = runningConsole(text)
  planner.reply = { acked: true }
  await planner.submitComposer()
  assert.deepEqual(planner.calls, [['typed_control', 'a', '5', 'one', text]])
  const stale = runningConsole(text)
  stale.consoleControlEvent('find_target', card)
  await stale.submitComposer()
  assert.deepEqual(stale.calls, [])
})

test('phase199 location questions require the original visual revision and latest change', async t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', settings_id: 'device', prefs: { local_only: true, screen: true, pixels: true } })
  const offer = { ...verified, canLocateChange: true, watchMode: 'Visual changes', lastChange: 'Change 3. Visual change in top left.' }
  ui.updatePlan('plan_progress', offer)
  const notices = []
  ui.notify = text => notices.push(text)
  ui.send = (op, data) => {
    ui.calls.push([op, { ...data }])
    return { answer: 'Local area reply' }
  }
  assert.match(ui.monitorHelp(true), /Where did it change/)
  ui.type('Where did it change?')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['watch_location', { id: 'a', revision: offer.areaRevision, settings: 'device', change: 3 }]])
  assert.equal(notices.at(-1), 'Local area reply')
  assert.equal(ui.input.value, '')
  ui.type('Show me where')
  const pending = ui.submitComposer()
  ui.updatePlan('plan_progress', { ...offer, lastChange: 'Change 4. Visual change in center.' })
  await pending
  assert.equal(notices.length, 2)
  assert.match(notices.at(-1), /Clear the question and retype/)
  assert.equal(ui.input.value, 'Show me where')
  await ui.submitComposer()
  assert.equal(ui.calls.length, 2)
  assert.match(notices.at(-1), /Clear the question and retype/)
  ui.type('')
  ui.type('Show me where')
  await ui.submitComposer()
  assert.equal(ui.calls.at(-1)[1].change, 4)
  const sent = ui.calls.length
  const send = ui.send
  ui.send = async () => { throw Error('Old watch') }
  ui.type('Where did it change?')
  await ui.submitComposer()
  assert.match(notices.at(-1), /Clear the question and retype/)
  assert.equal(ui.input.value, 'Where did it change?')
  ui.send = send
  ui.type('')
  ui.type('Where did that change?')
  ui.updatePlan('plan_progress', { ...offer, areaRevision: 'fresh' })
  await ui.submitComposer()
  assert.equal(ui.calls.length, sent)
  ui.type('')
  ui.updatePlan('plan_progress', { ...offer, visual: false, layout: true, watchMode: 'Layout changes', areaRevision: 'layout' })
  ui.type('Show me where')
  await ui.submitComposer()
  assert.equal(ui.calls.length, sent)
  assert.equal(notices.at(-1), 'This watch cannot locate changes. Start a local visual watch on the current window.')
})

test('phase199 launched watches omit location help and late replies cannot reach a replacement', async t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', settings_id: 'device', prefs: { local_only: true, screen: true, pixels: true } })
  const offer = { ...verified, watchMode: 'Visual changes', lastChange: 'Change 1. Visual change in center.' }
  ui.updatePlan('plan_progress', offer)
  assert.doesNotMatch(ui.monitorHelp(true), /Where did it change/)
  const notices = []
  ui.notify = text => notices.push(text)
  ui.type('Where did it change?')
  await ui.submitComposer()
  assert.equal(notices.pop(), 'This watch cannot locate changes. Start a local visual watch on the current window.')
  ui.type('')
  ui.updatePlan('plan_progress', { ...offer, canLocateChange: true, areaRevision: 'eligible', lastChange: 'No verified changes yet.' })
  ui.type('Where did it change?')
  await ui.submitComposer()
  assert.match(notices.pop(), /Wait for a stable visual change/)
  assert.deepEqual(ui.calls, [])
  for (const failure of [false, true]) {
    ui.type('')
    ui.updatePlan('plan_progress', { ...offer, canLocateChange: true, areaRevision: 'watch' + failure })
    ui.type('Show me where')
    let finish
    ui.send = () => new Promise((resolve, reject) => {
      finish = () => failure ? reject(Error('Old watch')) : resolve({ answer: 'Old location' })
    })
    const pending = ui.submitComposer()
    ui.updatePlan('plan_progress', { ...offer, canLocateChange: true, areaRevision: 'replacement' + failure })
    finish()
    await pending
    assert.equal(ui.input.value, 'Show me where')
    assert.deepEqual(notices, [])
  }
})

test('phase199 rechecking waits and duplicate Enter sends one question until the reply settles', async t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', settings_id: 'device', prefs: { local_only: true, screen: true, pixels: true } })
  const notices = []
  ui.notify = text => notices.push(text)
  ui.updatePlan('plan_progress', { ...visual, watchMode: undefined, areaRevision: undefined })
  ui.type('Where did it change?')
  await ui.submitComposer()
  assert.match(notices.pop(), /Wait for a stable visual change/)
  assert.deepEqual(ui.calls, [])
  ui.type('')
  ui.updatePlan('plan_progress', { ...verified, watchMode: 'Visual changes', canLocateChange: true, lastChange: 'Change 1. Visual change in center.' })
  ui.type('Show me where')
  let reject
  ui.send = op => {
    ui.calls.push(op)
    return new Promise((_, fail) => { reject = fail })
  }
  const first = ui.submitComposer()
  await ui.submitComposer()
  assert.deepEqual(ui.calls, ['watch_location'])
  assert.deepEqual(notices, [])
  reject(Error('Timed out'))
  await first
  assert.match(notices.pop(), /Clear the question and retype/)
  ui.send = op => { ui.calls.push(op); return { answer: 'Current location' } }
  await ui.submitComposer()
  assert.deepEqual(ui.calls, ['watch_location', 'watch_location'])
  assert.equal(notices.pop(), 'Current location')
})

test('phase202 narrowing binds the typed draft to the latest whole-window change', async t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', settings_id: 'device', prefs: { local_only: true, screen: true, pixels: true } })
  const offer = { ...verified, canLocateChange: true, focusable: true, watchMode: 'Visual changes', lastChange: 'Change 3. Visual change in top right.' }
  const notices = []
  ui.notify = text => notices.push(text)
  ui.send = (op, data) => {
    ui.calls.push([op, { ...data }])
    return { answer: 'Queued', queued: true, areaChanged: true }
  }
  ui.updatePlan('plan_progress', offer)
  assert.match(ui.monitorHelp(true), /Watch only there/)
  for (const goal of ['Watch there instead of the top left', 'Watch there and click', 'Just watch there for step 2']) {
    ui.type(goal)
    await ui.submitComposer()
    assert.match(notices.at(-1), /by itself/)
    ui.type('')
  }
  ui.type('Just watch there')
  const next = { ...offer, lastChange: 'Change 4. Visual change in center.' }
  ui.updatePlan('plan_progress', next)
  await ui.submitComposer()
  assert.match(notices.at(-1), /Clear the question and retype/)
  assert.equal(ui.calls.length, 0)
  ui.type('')
  ui.type('Watch only that area.')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['watch_focus_latest', { id: 'a', revision: offer.areaRevision, settings: 'device', change: 4 }]])
  assert.equal(ui.input.value, '')
  assert.ok(ui.areas.every(b => b.disabled))
  ui.updatePlan('plan_progress', { ...next, focusable: false, visualRegion: 'center', areaRevision: 'narrowed' })
  assert.doesNotMatch(ui.monitorHelp(true), /Watch only there/)
  ui.type('only watch there')
  await ui.submitComposer()
  assert.match(notices.at(-1), /whole-window/)
  ui.type('')
  ui.updatePlan('plan_progress', { ...stateWatch, areaRevision: 'state' })
  ui.type('Where did it change?')
  await ui.submitComposer()
  assert.match(notices.at(-1), /cannot locate/)
  assert.equal(ui.calls.length, 1)
})

test('phase202 pending focus excludes competing edits and retires only its own revision', async t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', settings_id: 'device', prefs: { local_only: true, screen: true, pixels: true } })
  const offer = { ...verified, canLocateChange: true, focusable: true, watchMode: 'Visual changes', lastChange: 'Change 3. Visual change in top right.' }
  const notices = []
  ui.notify = text => notices.push(text)
  let settle, fail
  ui.send = op => {
    ui.calls.push(op)
    return new Promise((resolve, reject) => { settle = resolve; fail = reject })
  }
  for (const outcome of ['accepted', 'error', 'withheld', 'edited', 'replaced']) {
    ui.type('')
    ui.updatePlan('plan_progress', { ...offer, areaRevision: outcome })
    ui.type('Just watch there')
    const pending = ui.submitComposer()
    assert.ok(ui.areas.every(b => b.disabled))
    assert.equal(ui.localVoiceWatch(), null)
    assert.equal(ui.localVoiceWatch(true).revision, outcome)
    assert.ok(ui.localVoiceWatch(true).pending)
    ui.updatePlan('plan_progress', { ...offer, areaRevision: outcome })
    assert.ok(ui.areas.every(b => b.disabled))
    await ui.steerVisualArea('center')
    assert.deepEqual(ui.calls.splice(0), ['watch_focus_latest'])
    if (outcome === 'edited') ui.type('A new draft')
    if (outcome === 'replaced') ui.updatePlan('plan_progress', { ...offer, areaRevision: 'fresh' })
    notices.length = 0
    if (outcome === 'error') fail(Error('stale'))
    else if (outcome === 'withheld') settle({ answer: 'Choose one area', queued: false, areaChanged: false })
    else settle({ answer: 'Queued', queued: true, areaChanged: true })
    await pending
    const queued = ['accepted', 'edited'].includes(outcome)
    assert.ok(ui.areas.every(b => Boolean(b.disabled) === queued), outcome)
    if (outcome === 'edited' || outcome === 'replaced') {
      assert.equal(notices.length, 0)
      assert.equal(ui.input.value, outcome === 'edited' ? 'A new draft' : 'Just watch there')
    } else if (outcome === 'error') {
      assert.match(notices.at(-1), /recheck/)
      assert.equal(ui.input.value, 'Just watch there')
    } else {
      assert.equal(notices.at(-1), queued ? 'Queued' : 'Choose one area')
      assert.equal(ui.input.value, '')
    }
  }
})

test('phase202 dictation keeps Stop during a pending typed focus', async t => {
  const { localVoice } = await import('../public/local-voice.js')
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', settings_id: 'device', prefs: { local_only: true, screen: true, pixels: true } })
  const fields = {}, calls = []
  const field = id => fields[id] ??= { value: '', showModal() { this.open = true }, close() { this.open = false } }
  globalThis.document = { getElementById: field, addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  localVoice({
    ready: () => ({ watch: ui.localVoiceWatch(true), settings: 'device', label: 'This watch' }),
    run: () => assert.fail('watch transcript reached the planner'),
    notify() {},
    send: async (op, data) => { calls.push([op, data]); return { answer: 'Watch stopped.' } },
  })
  ui.updatePlan('plan_progress', { ...verified, areaRevision: '9-0', canLocateChange: true, focusable: true,
    watchMode: 'Visual changes', lastChange: 'Change 3. Visual change in top right.' })
  let settle
  ui.send = () => new Promise(resolve => { settle = resolve })
  ui.notify = () => {}
  field('local-open').onclick()
  ui.type('Watch only there')
  const pending = ui.submitComposer()
  field('local-transcript').value = 'Watch the center instead'
  await field('local-submit').onclick()
  assert.equal(calls.length, 0)
  field('local-open').onclick()
  field('local-transcript').value = 'Stop'
  await field('local-submit').onclick()
  assert.deepEqual(calls, [['local_voice_watch', { id: 'a', revision: '9-0', settings: 'device', goal: 'Stop' }]])
  settle({ queued: false, answer: 'Ended' })
  await pending
})

test('phase205 whole-window return stays bound to the focused visual revision', async t => {
  const ui = areaComposer(t)
  Object.assign(ui, { connected: false, voiceStarting: false, preferenceChange: null })
  Object.assign(ui.state, { mode: 'drive', settings_id: 'device', prefs: { local_only: true, screen: true, pixels: true } })
  const manual = { ...verified, visualRegion: 'top left', watchMode: 'Visual changes', canRestoreWindow: false }
  const focused = { ...manual, areaRevision: 'focused', canRestoreWindow: true }
  ui.notify = () => {}
  ui.updatePlan('plan_progress', manual)
  assert.equal(ui.areas.at(-1).disabled, false)
  assert.doesNotMatch(ui.monitorHelp(true), /whole window again/)
  ui.type('Watch the whole window again')
  await ui.submitComposer()
  ui.updatePlan('plan_progress', focused)
  await ui.submitComposer()
  assert.equal(ui.calls.length, 0)
  assert.equal(ui.areas.at(-1).disabled, false)
  assert.match(ui.monitorHelp(true), /Watch the whole window again/)
  ui.type('')
  ui.type('Watch the whole window again and click')
  await ui.submitComposer()
  assert.equal(ui.calls.length, 0)
  ui.type('Watch the whole window again.')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, [['watch_restore_window', { id: 'a', revision: 'focused', settings: 'device' }]])
  assert.ok(ui.areas.every(button => button.disabled))
  assert.equal(ui.input.value, '')
  ui.type('Watch the whole window again')
  ui.plan.finish('a')
  await ui.submitComposer()
  assert.equal(ui.calls.length, 1)
})

test('phase231 pending restore keeps the countdown without announcing a scope or enabling steering', t => {
  const ui = areaComposer(t)
  ui.updatePlan('plan_progress', { ...visual, visualRegion: 'top left', areaRevision: 'focused' })
  for (const remainingSeconds of [58, 57, 56, 55]) {
    ui.updatePlan('plan_progress', { ...event, status: 'watching', monitor: true, visual: true,
      restorePending: true, remainingSeconds, detail: 'Waiting for a stable view.' })
    assert.equal(ui.timer.textContent, `Updating watch area · ${remainingSeconds}s left`)
    assert.equal(ui.plan.watchScope(), null)
    assert.ok(ui.areas.every(button => button.disabled))
    t.mock.timers.tick(1000)
  }
  ui.updatePlan('plan_progress', { ...visual, areaRevision: 'restored', remainingSeconds: 54 })
  assert.match(ui.plan.watchScope(), /whole window/)
  assert.ok(ui.areas.some(button => !button.disabled))
})

test('phase205 ordinary requests and control drafts outside a monitor keep their route', async t => {
  const ui = areaComposer(t)
  ui.plan.finish('a')
  ui.state.state = 'idle'
  ui.currentReq = ''
  ui.renderMonitor()
  ui.run = () => ui.calls.push('ordinary')
  ui.notify = () => assert.fail('ordinary request intercepted')
  ui.type('Watch the whole window again for one minute')
  await ui.submitComposer()
  assert.deepEqual(ui.calls, ['ordinary'])
  const control = runningConsole('Watch the whole window again for updates')
  control.submitControl = () => control.calls.push('control')
  await control.submitComposer()
  assert.deepEqual(control.calls, ['control'])
})
