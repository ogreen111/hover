import test from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'

const app = readFileSync(new URL('../public/app.js', import.meta.url), 'utf8')
const source = app.match(/^async function review\(allow\) \{\n[\s\S]*?\n\}$/m)[0]

test('A late refusal of an old approval leaves the newer card’s reason alone', async () => {
  const reason = { textContent: '' }
  let refuse
  const card = {
    reviewId: 'first',
    reviewExpires: Date.now() + 45000,
    confirmed: false, editingTarget: false,
    $: (selector) => selector === '#window-picker' ? { hidden: true } : reason,
    all: () => [],
    send: () => new Promise((_, reject) => (refuse = reject)),
  }
  runInNewContext(source, card)

  const late = card.review(true)
  Object.assign(card, { reviewId: 'second', confirmed: false })
  reason.textContent = 'Deletes a file'
  refuse(new Error('Approval no longer active'))
  await late
  assert.equal(reason.textContent, 'Deletes a file')

  const current = card.review(true)
  refuse(new Error('Approval no longer active'))
  await current
  assert.equal(reason.textContent, 'This approval is no longer active.')
})

const displaySource = app.match(/^function displayReview\(card\) \{\n[\s\S]*?\n\}$/m)[0]

function reviewUI() {
  const elements = new Map()
  const $ = (selector) => {
    if (!elements.has(selector)) elements.set(selector, {
      hidden: false, classList: { toggle() {} }, setAttribute() {}, style: { setProperty() {} }, focus() {},
    })
    return elements.get(selector)
  }
  Object.assign($('#window-picker'), {
    hidden: true, options: [],
    replaceChildren() { this.options = []; this.value = '' },
    append(option) { this.options.push(option) },
  })
  const buttons = ['change-target', 'cancel', 'take-over', 'resume-navigation', 'approve', 'redirect', 'details'].map(action => $(`[data-action="${action}"]`))
  const ui = { $, TextEncoder, all: () => buttons, plain: String, reviewId: null, reviewExpires: null, reviewTimer: null, confirmed: false, editingTarget: false,
    now: 0, performance: { now: () => ui.now },
    Option: function (text, value) { this.text = text; this.value = value },
    clearInterval() {}, setInterval(fn) { ui.tick = fn } }
  runInNewContext(displaySource + '\n' + source, ui)
  return ui
}

test('Phase 13 shows exact form and link details before approval without relabeling ordinary controls', () => {
  const ui = reviewUI()
  const { $ } = ui
  const field = {
    nonce: 'first', label: 'Fill field 1 of 2', context: 'Google Chrome', rect: { w: 0, h: 0 },
    details: 'https://forms.example · City · Charleston', reason: 'The site may receive text immediately.',
    expires: Date.now() + 45000, probability: 0,
  }
  const link = {
    ...field, nonce: 'link', label: 'Review and open “Support” in a new tab', rect: { w: 800, h: 600 },
    details: 'Open in a new tab · https://forms.example/support',
  }
  for (const [context, badge, action] of [
    ['Google Maps comparison', 'View only', 'Done'],
    ['Research budget', 'Paid lookup', 'Approve once'],
  ]) {
    ui.displayReview({ ...field, nonce: context, context, rect: { w: 0, h: 0 }, details: 'Reviewed data' })
    assert.equal($('#review-context').textContent, 'Reviewed data')
    assert.equal($('#risk-score').textContent, badge)
    assert.equal($('#review-verb').textContent, action)
  }
  for (const [card, badge] of [[field, 'Form entry'], [link, 'New tab']]) {
    ui.displayReview(card)
    assert.equal($('#review-context').textContent, card.details)
    assert.equal($('#risk-score').textContent, badge)
    assert.equal($('#review-context').tabIndex, 0)
    ui.displayReview({ ...card, nonce: card.nonce + '-other', probability: 0.91 })
    assert.equal($('#risk-score').textContent, '91% risk')
    assert.equal($('#review-context').textContent, 'Google Chrome')
  }
})

test('An approval expiring between countdown ticks cannot send a decision', async () => {
  const sent = []
  const card = {
    reviewId: 'expired', reviewExpires: 1000, confirmed: false, editingTarget: false,
    Date: { now: () => 1000 }, $: (selector) => ({ hidden: selector === '#window-picker' }), all: () => [],
    send: (_, data) => sent.push(data),
  }
  runInNewContext(source, card)
  await card.review(true)
  assert.deepEqual(sent, [])
  Object.assign(card, { reviewId: 'fresh', reviewExpires: 2000, confirmed: false })
  await card.review(true)
  assert.equal(sent.length, 1)
  assert.equal(sent[0].nonce, 'fresh')
})

const trusted = { isTrusted: true }
const navigation = { nonce: 'one', steerable: true, label: 'Click Tools', reason: 'Check Tools', expires: Date.now() + 45000 }

test('Only trusted changes on steerable reviews replace approval with a single destination', async () => {
  const ui = reviewUI()
  const { $ } = ui
  const sent = []
  ui.send = (op, data) => sent.push([op, { ...data }])
  const change = $('[data-action="change-target"]')
  const target = $('#navigation-target')
  const find = $('[data-action="redirect"]')
  ui.displayReview({ ...navigation, nonce: 'ordinary', steerable: 'true' })
  assert.equal(change.hidden, true)
  change.onclick(trusted)
  assert.equal(target.hidden, true)
  ui.displayReview(navigation)
  assert.equal(change.hidden, false)
  change.onclick({ isTrusted: false })
  assert.equal(target.hidden, true)
  change.onclick(trusted)
  ui.tick()
  assert.equal(target.hidden, false)
  assert.equal($('[data-action="approve"]').hidden, true)
  assert.equal($('[data-action="approve"]').disabled, true)
  assert.equal($('[data-action="cancel"]').disabled, false)
  await ui.review(true)
  for (const value of ['  ', 'Settings VIA Tools']) {
    target.value = value
    target.oninput(trusted)
    assert.equal(find.disabled, true)
    await find.onclick(trusted)
  }
  target.value = 'Settings'
  target.oninput({ isTrusted: false })
  ui.tick()
  await find.onclick(trusted)
  target.value = ' Export in the top right '
  target.oninput(trusted)
  assert.equal(find.disabled, false)
  await find.onclick({ isTrusted: false })
  assert.deepEqual(sent, [])
  let prevented = false
  await target.onkeydown({ ...trusted, key: 'Enter', preventDefault() { prevented = true } })
  assert.equal(prevented, true)
  await find.onclick(trusted)
  assert.deepEqual(sent, [['redirect_navigation', { nonce: 'one', destination: 'Export in the top right' }]])
})

test('New cards discard drafts, stale redirects and late errors, and expiry blocks submission', async () => {
  const ui = reviewUI()
  const { $ } = ui
  let reject, calls = 0
  ui.send = () => new Promise((_, fail) => { calls++; reject = fail })
  const edit = (nonce) => {
    ui.displayReview({ ...navigation, nonce })
    $('[data-action="change-target"]').onclick(trusted)
    $('#navigation-target').value = 'Settings'
    $('#navigation-target').oninput(trusted)
    return $('[data-action="redirect"]').onclick
  }
  const old = edit('old')
  const pending = old(trusted)
  ui.displayReview({ ...navigation, nonce: 'next' })
  assert.equal($('#navigation-target').value, '')
  assert.equal($('[data-action="approve"]').hidden, false)
  reject(new Error('private information'))
  await pending
  assert.equal($('#reason').textContent, navigation.reason)
  const current = edit('current')
  await old(trusted)
  assert.equal(calls, 1)
  const failed = current(trusted)
  reject(new Error('private information'))
  await failed
  assert.equal($('#reason').textContent, 'Could not change the target. Check the destination or cancel.')
  ui.reviewExpires = Date.now()
  await current(trusted)
  ui.tick()
  assert.equal($('#navigation-target').disabled, true)
  assert.equal(calls, 2)
})

test('Cancel closes an edited review without sending a destination', async () => {
  const ui = reviewUI()
  const sent = []
  ui.send = (op, data) => sent.push([op, { ...data }])
  ui.displayReview(navigation)
  ui.$('[data-action="change-target"]').onclick(trusted)
  const target = ui.$('#navigation-target')
  target.value = 'Settings'
  target.oninput(trusted)
  await ui.review(false)
  await ui.$('[data-action="redirect"]').onclick(trusted)
  assert.deepEqual(sent, [['review', { nonce: 'one', allow: false }]])
})

const offer = { ...navigation, takeover: true, expires: Date.now() + 5000 }
const manual = { nonce: 'two', manual: true, expires: Date.now() + 45000, label: offer.label }

test('Manual navigation requires a trusted action and a fresh waiting card before resume', async () => {
  const ui = reviewUI()
  const { $ } = ui
  const sent = []
  ui.send = (op, data) => sent.push([op, { ...data }])
  const takeover = $('[data-action="take-over"]')
  const resume = $('[data-action="resume-navigation"]')
  const approve = $('[data-action="approve"]')
  const change = $('[data-action="change-target"]')
  ui.displayReview({ ...offer, nonce: 'ordinary', takeover: 'true' })
  assert.equal(takeover.hidden, true)
  await takeover.onclick(trusted)
  ui.displayReview(offer)
  assert.equal(takeover.hidden, false)
  assert.equal(takeover.disabled, false)
  assert.equal(approve.hidden, false)
  assert.equal(resume.hidden, true)
  const take = takeover.onclick
  await take({ isTrusted: false })
  await resume.onclick(trusted)
  assert.deepEqual(sent, [])
  await take(trusted)
  await take(trusted)
  await ui.review(true)
  ui.displayReview({ ...manual, nonce: offer.nonce })
  assert.equal(resume.hidden, true)
  ui.displayReview(manual)
  ui.tick()
  assert.equal(ui.reviewExpires, manual.expires)
  assert.match($('#reason').textContent, /same window.*resume/i)
  for (const button of [approve, takeover]) {
    assert.equal(button.hidden, true)
    assert.equal(button.disabled, true)
  }
  assert.equal(resume.hidden, false)
  assert.equal(resume.disabled, false)
  await take(trusted)
  await ui.review(true)
  const proceed = resume.onclick
  await proceed({ isTrusted: false })
  await proceed(trusted)
  await proceed(trusted)
  ui.displayReview({ ...navigation, nonce: 'three' })
  await proceed(trusted)
  assert.equal(resume.hidden, true)
  assert.equal(approve.disabled, false)
  assert.equal(change.hidden, false)
  await ui.review(true)
  assert.deepEqual(sent, [
    ['take_over_navigation', { nonce: 'one' }],
    ['resume_navigation', { nonce: 'two' }],
    ['review', { nonce: 'three', allow: true }],
  ])
})

test('Editing, cancellation and expiry block handoff actions and late failures leave new cards alone', async () => {
  const ui = reviewUI()
  const { $ } = ui
  const sent = []
  let reject
  ui.send = (op, data) => {
    sent.push([op, { ...data }])
    if (op !== 'review') return new Promise((_, fail) => { reject = fail })
  }
  ui.displayReview(offer)
  const take = $('[data-action="take-over"]')
  $('[data-action="change-target"]').onclick(trusted)
  assert.equal(take.hidden, true)
  await take.onclick(trusted)
  ui.displayReview({ ...offer, nonce: 'pending' })
  const pending = take.onclick(trusted)
  ui.displayReview(manual)
  const reason = $('#reason').textContent
  reject(new Error('private'))
  await pending
  assert.equal($('#reason').textContent, reason)
  await ui.review(false)
  const resume = $('[data-action="resume-navigation"]')
  await resume.onclick(trusted)
  ui.displayReview({ ...manual, nonce: 'expired' })
  ui.reviewExpires = Date.now()
  await resume.onclick(trusted)
  ui.tick()
  assert.equal(resume.disabled, true)
  assert.equal($('.timer').textContent, 'Expired')
  assert.deepEqual(sent, [
    ['take_over_navigation', { nonce: 'pending' }],
    ['review', { nonce: 'two', allow: false }],
  ])
})

const engine = readFileSync(new URL('../src-rust/src/engine.rs', import.meta.url), 'utf8')
const returnToWindow = 'Return to the original window, then select Resume navigation.'

test('A window mismatch keeps manual review open for retry until the manual deadline', async () => {
  assert.ok(engine.includes('"' + returnToWindow + '"'))
  const ui = reviewUI()
  const { $ } = ui
  const sent = []
  ui.send = async (op, data) => {
    sent.push([op, { ...data }])
    if (sent.length === 1) throw returnToWindow
  }
  const expires = Date.now() + 17000
  ui.displayReview({ ...manual, expires })
  const resume = $('[data-action="resume-navigation"]')
  await resume.onclick(trusted)
  ui.tick()
  assert.equal(ui.reviewId, manual.nonce)
  assert.equal(ui.reviewExpires, expires)
  assert.equal(resume.hidden, false)
  assert.equal(resume.disabled, false)
  assert.equal($('[data-action="cancel"]').disabled, false)
  assert.equal($('[data-action="approve"]').hidden, true)
  assert.equal($('#reason').textContent, returnToWindow)
  await resume.onclick(trusted)
  await resume.onclick(trusted)
  assert.deepEqual(sent, [
    ['resume_navigation', { nonce: manual.nonce }],
    ['resume_navigation', { nonce: manual.nonce }],
  ])
})

test('Only the exact window warning on resume replaces generic handoff errors', async () => {
  for (const [card, action, error, expected] of [
    [manual, 'resume-navigation', returnToWindow + ' private', 'Could not resume navigation. Try again or cancel.'],
    [manual, 'resume-navigation', new Error('private'), 'Could not resume navigation. Try again or cancel.'],
    [offer, 'take-over', returnToWindow, 'Could not hand over navigation. Try again or cancel.'],
  ]) {
    const ui = reviewUI()
    ui.send = async () => { throw error }
    ui.displayReview(card)
    await ui.$(`[data-action="${action}"]`).onclick(trusted)
    assert.equal(ui.$('#reason').textContent, expected)
  }
})

test('A late window warning cannot change a newer review', async () => {
  const ui = reviewUI()
  let reject
  ui.send = () => new Promise((_, fail) => { reject = fail })
  ui.displayReview(manual)
  const pending = ui.$('[data-action="resume-navigation"]').onclick(trusted)
  ui.displayReview(navigation)
  reject(returnToWindow)
  await pending
  assert.equal(ui.$('#reason').textContent, navigation.reason)
  assert.equal(ui.$('[data-action="resume-navigation"]').hidden, true)
})

test('Find launch corrections request a new review without approving the app', async () => {
  const ui = reviewUI()
  const { $ } = ui
  const sent = []
  ui.send = (op, data) => sent.push([op, { ...data }])
  ui.displayReview({ ...navigation, findLaunch: true })
  const find = $('[data-action="redirect"]')
  assert.equal($('[data-action="take-over"]').hidden, true)
  $('[data-action="change-target"]').onclick(trusted)
  assert.equal(find.textContent, 'Review change')
  assert.equal($('[data-action="approve"]').hidden, true)
  assert.match($('#reason').textContent, /same app/i)
  const target = $('#navigation-target')
  target.value = 'Downloads'
  target.oninput(trusted)
  await find.onclick(trusted)
  assert.deepEqual(sent, [['redirect_navigation', { nonce: 'one', destination: 'Downloads' }]])
  ui.displayReview({ ...navigation, nonce: 'other' })
  assert.equal(find.textContent, 'Find instead')
  assert.equal(target.value, '')
})

test('A window choice replaces navigation and sends only its zero-based index once', async () => {
  const ui = reviewUI()
  const { $ } = ui
  const sent = []
  ui.send = (op, data) => sent.push([op, { ...data }])
  ui.displayReview(offer)
  $('[data-action="change-target"]').onclick(trusted)
  const target = $('#navigation-target')
  target.value = 'Export'
  target.oninput(trusted)
  const redirect = $('[data-action="redirect"]').onclick
  ui.displayReview({ ...offer, nonce: 'pick', windows: ['Mail', 'Notes'], details: 'Previous details' })
  const picker = $('#window-picker')
  assert.deepEqual(picker.options.map(o => o.text), ['Select a window…', 'Mail', 'Notes'])
  assert.equal(picker.options[0].disabled, true)
  assert.equal($('#window-choice').hidden, false)
  assert.equal($('#review-context').hidden, true)
  assert.equal(target.hidden, true)
  assert.equal(target.value, '')
  assert.equal($('#risk-score').textContent, 'Local only')
  assert.equal($('#review-verb').textContent, 'Scan locally')
  for (const action of ['details', 'change-target', 'take-over', 'resume-navigation', 'redirect']) {
    const button = $(`[data-action="${action}"]`)
    assert.equal(button.hidden, true)
    assert.equal(button.disabled, true)
    await button.onclick(trusted)
  }
  await redirect(trusted)
  await ui.review(true)
  assert.deepEqual(sent, [])
  picker.value = '0'
  picker.onchange()
  await ui.review(true)
  await ui.review(true)
  assert.equal(picker.disabled, true)
  assert.deepEqual(sent, [['review', { nonce: 'pick', allow: true, windowIndex: 0 }]])
})

test('Cancellation and fresh reviews discard the selection and guard against double clicks', async () => {
  const ui = reviewUI()
  const { $ } = ui
  const sent = []
  ui.send = (_, data) => sent.push({ ...data })
  ui.displayReview({ ...navigation, windows: ['Mail', 'Notes'] })
  const picker = $('#window-picker')
  const stale = picker.onchange
  picker.value = '1'
  picker.onchange()
  await ui.review(false)
  ui.displayReview({ ...navigation, nonce: 'share', windows: [], label: 'Share this window?',
    context: 'Window snapshot', rect: { w: 0, h: 0 }, details: 'Notes' })
  assert.equal(picker.options.length, 0)
  assert.equal(picker.onchange, null)
  assert.equal(picker.disabled, true)
  assert.equal($('#window-choice').hidden, true)
  assert.equal($('#review-context').hidden, false)
  assert.equal($('#review-context').textContent, 'Notes')
  assert.equal($('#risk-score').textContent, 'Screen read')
  assert.equal($('#review-verb').textContent, 'Approve once')
  ui.now = 649
  ui.tick()
  stale()
  await ui.review(true)
  assert.deepEqual(sent, [{ nonce: 'one', allow: false }])
  ui.now = 650
  ui.tick()
  await ui.review(true)
  assert.deepEqual(sent[1], { nonce: 'share', allow: true })
  ui.displayReview({ ...navigation, nonce: 'again', label: 'Review draft again' })
  await ui.review(true)
  assert.equal(sent.length, 2)
  ui.now += 650
  ui.tick()
  await ui.review(true)
  assert.deepEqual(sent[2], { nonce: 'again', allow: true })
})

test('phase147 change step submits a correction without approval or navigation', async () => {
  const ui = reviewUI()
  const sent = []
  ui.send = (op, data) => sent.push([op, { ...data }])
  ui.displayReview({ ...navigation, steerable: false, correctable: true, req_id: 'task' })
  const change = ui.$('[data-action="change-target"]')
  assert.equal(change.hidden, false)
  change.onclick(trusted)
  const target = ui.$('#navigation-target')
  const apply = ui.$('[data-action="redirect"]')
  target.value = 'é'.repeat(65)
  target.oninput(trusted)
  assert.equal(apply.disabled, true)
  target.value = 'é'.repeat(64)
  target.oninput(trusted)
  assert.equal(apply.disabled, false)
  target.value = 'By train via Paris'
  target.oninput(trusted)
  assert.equal(apply.disabled, false)
  ui.send = async () => { throw new Error('rejected') }
  await apply.onclick(trusted)
  assert.match(ui.$('#reason').textContent, /constraint/)
  ui.send = (op, data) => sent.push([op, { ...data }])
  target.value = 'Sort by price'
  target.oninput(trusted)
  assert.equal(ui.$('[data-action="approve"]').disabled, true)
  await ui.$('[data-action="redirect"]').onclick(trusted)
  assert.deepEqual(sent, [['correct_agent', { req_id: 'task', nonce: 'one', text: 'Sort by price' }]])
})

test('phase148 Finder hints expire without resuming or altering a newer review', () => {
  const ui = reviewUI(), timers = []
  ui.Date = { now: () => ui.now }
  ui.setTimeout = (fn, delay) => timers.push({ fn, delay })
  const card = { ...navigation, correctable: true, finderBack: true, finderBackExpires: 100 }
  ui.displayReview(card)
  assert.equal(timers[0].delay, 100)
  ui.displayReview({ ...card, nonce: 'new', finderBackExpires: 200 })
  ui.$('[data-action="change-target"]').onclick(trusted)
  const target = ui.$('#navigation-target'), reason = ui.$('#reason')
  ui.now = 100
  timers[0].fn()
  assert.match(reason.textContent, /Go back/)
  assert.match(target.placeholder, /Go back/)
  ui.now = 200
  timers[1].fn()
  assert.doesNotMatch(reason.textContent, /Go back/)
  assert.doesNotMatch(target.placeholder, /Go back/)
  assert.equal(ui.editingTarget, true)
  ui.displayReview({ ...card, nonce: 'delayed' })
  ui.$('[data-action="change-target"]').onclick(trusted)
  assert.doesNotMatch(reason.textContent, /Go back/)
  assert.doesNotMatch(target.placeholder, /Go back/)
})

test('Phase 150 shows both apps before access and a separate one-time click', () => {
  const ui = reviewUI()
  const card = {
    nonce: 'access', label: 'Allow local window checks?', context: 'Hover Source and Hover Peer',
    reason: 'Read Hover Source and check Hover Peer for Synced. Review “Click refresh metrics” separately. No input to Hover Peer.',
    rect: { w: 0, h: 0 }, expires: Date.now() + 45000, probability: 1,
  }
  ui.displayReview(card)
  assert.equal(ui.$('#review-context').textContent, card.context)
  assert.equal(ui.$('#reason').textContent, card.reason)
  assert.equal(ui.$('[data-action="change-target"]').hidden, true)
  ui.displayReview({ ...card, nonce: 'click', label: 'Click Refresh Metrics', context: 'Hover Source', rect: { w: 100, h: 24 }, reason: 'Review the single Refresh Metrics click.' })
  assert.equal(ui.$('#review-context').textContent, 'Hover Source')
  assert.equal(ui.$('#review-verb').textContent, 'Approve once')
})

test('Phase 162 pause belongs only to one eligible approval', async () => {
  const ui = reviewUI(), sent = []
  ui.send = (_, data) => sent.push(data)
  const card = { nonce: 'first', expires: Date.now() + 45000, pauseRoute: true, steerable: true }
  ui.displayReview(card)
  assert.equal(ui.$('#pause-choice').hidden, false)
  ui.$('#pause-route').checked = true
  await ui.review(true)
  assert.equal(sent[0].pauseRoute, true)
  ui.displayReview({ ...card, nonce: 'next', pauseRoute: false })
  assert.equal(ui.$('#pause-choice').hidden, true)
  assert.equal(ui.$('#pause-route').checked, false)
  await ui.review(true)
  assert.equal(sent[1].pauseRoute, undefined)
  ui.displayReview({ ...card, nonce: 'last' })
  ui.$('[data-action="change-target"]').onclick({ isTrusted: true })
  assert.equal(ui.$('#pause-choice').hidden, true)
})

test('Phase 162 console sends once and retires the pinned offer on teardown', async () => {
  const ui = reviewUI(), calls = [], ended = [], tabs = []
  Object.assign(ui, { state: { mode: 'drive', settings_id: 'local' }, connected: false,
    ui: { tab: name => tabs.push(name) }, preferenceChange: null, currentReq: 'a', submitted: { id: 'a' }, routeOffer: undefined, notify() {},
    dictation: { endWatch(id) { ended.push(id) } },
    send: async (op, data) => { calls.push([op, { ...data }]); return { answer: 'Queued' } } })
  runInNewContext(app.match(/^function routeEvent\(kind, payload\) \{\n[\s\S]*?\n\}$/m)[0], ui)
  const form = ui.$('#route-change'), field = ui.$('#route-label')
  const offer = { req_id: 'a', revision: 'r', settings: 'local' }
  const event = { preventDefault() {} }
  for (const bad of [{ req_id: 'b' }, { settings: 'other' }, { revision: '' }]) {
    ui.routeEvent('route_steer', { ...offer, ...bad })
    assert.equal(ui.routeOffer, undefined)
  }
  for (const end of ['review', 'dismiss', 'settled', 'settings', 'halt', 'state']) {
    ui.submitted = { id: 'a' }
    ui.routeEvent('route_steer', offer)
    assert.deepEqual(tabs.splice(0), ['session'])
    const submit = form.onsubmit
    ui.routeEvent('route_steer', { ...offer, revision: 'other' })
    ui.routeEvent('settled', { req_id: 'other' })
    assert.equal(form.hidden, false)
    field.value = 'General'
    await Promise.all([submit(event), submit(event)])
    assert.equal(form.hidden, true)
    ui.routeEvent(end, { req_id: 'a', state: 'paused', settings_id: 'other' })
    assert.equal(field.value, '')
    assert.equal(ended.pop(), 'a')
    assert.deepEqual(tabs, [])
    ui.routeEvent('route_steer', offer)
    assert.equal(ui.routeOffer, undefined)
    field.value = 'old'
    await submit(event)
    assert.deepEqual(calls.splice(0), [['steer_route', { id: 'a', revision: 'r', settings: 'local', goal: 'General' }]])
  }
})

test('Manual guidance stays on the replacement card and cannot approve a step', () => {
  const ui = reviewUI()
  const reason = 'Your turn. Last seen in the top left. Check the same window before you act, then select Resume navigation.'
  ui.displayReview({ ...manual, reason })
  assert.equal(ui.$('#reason').textContent, reason)
  assert.equal(ui.$('[data-action="approve"]').hidden, true)
  assert.equal(ui.$('[data-action="resume-navigation"]').hidden, false)
  ui.displayReview({ ...navigation, nonce: 'next' })
  assert.equal(ui.$('#reason').textContent, navigation.reason)
})

test('Manual retarget needs a trusted Resume and find click and keeps the original deadline', async () => {
  const ui = reviewUI()
  const { $ } = ui
  const sent = []
  ui.send = (op, data) => {
    sent.push([op, { ...data }])
    if (sent.length === 1) throw returnToWindow
  }
  ui.displayReview(manual)
  const change = $('[data-action="change-target"]')
  const find = $('[data-action="redirect"]')
  const target = $('#navigation-target')
  assert.equal(change.hidden, false)
  change.onclick(trusted)
  assert.equal(find.textContent, 'Resume and find')
  assert.equal($('[data-action="resume-navigation"]').hidden, true)
  assert.equal($('[data-action="cancel"]').disabled, false)
  for (let i = 0; i < 2; i++) {
    target.value = 'Font Size'
    target.oninput(trusted)
    await target.onkeydown({ ...trusted, key: 'Enter', preventDefault() {} })
    await find.onclick({ isTrusted: false })
    await ui.review(true)
    assert.equal(sent.length, i)
    await find.onclick(trusted)
    assert.equal(target.value, '')
    assert.equal(ui.reviewExpires, manual.expires)
    if (!i) assert.match($('#reason').textContent, /original window/)
  }
  await find.onclick(trusted)
  assert.deepEqual(sent, Array(2).fill(['resume_and_find', { nonce: manual.nonce, destination: 'Font Size' }]))
})

test('Manual target is cleared on cancel or timeout without submitting it', async () => {
  for (const cancel of [true, false]) {
    const ui = reviewUI()
    const sent = []
    ui.send = (op, data) => sent.push([op, { ...data }])
    ui.displayReview(manual)
    ui.$('[data-action="change-target"]').onclick(trusted)
    const target = ui.$('#navigation-target')
    target.value = 'Help'
    target.oninput(trusted)
    if (cancel) await ui.review(false)
    else ui.reviewExpires = 0
    ui.tick()
    await ui.$('[data-action="redirect"]').onclick(trusted)
    assert.equal(target.value, '')
    assert.deepEqual(sent, cancel ? [['review', { nonce: manual.nonce, allow: false }]] : [])
  }
})

test('Back discards a manual change without resuming or extending the card', async () => {
  const ui = reviewUI()
  const sent = []
  ui.send = (op, data) => sent.push([op, { ...data }])
  ui.displayReview(manual)
  const change = ui.$('[data-action="change-target"]')
  const resume = ui.$('[data-action="resume-navigation"]')
  const target = ui.$('#navigation-target')
  const reason = ui.$('#reason').textContent
  change.onclick(trusted)
  assert.equal(change.textContent, 'Back')
  target.value = 'Font Size'
  target.oninput(trusted)
  const submit = ui.$('[data-action="redirect"]').onclick
  const back = change.onclick
  back({ isTrusted: false })
  assert.equal(target.value, 'Font Size')
  back(trusted)
  assert.equal(target.value, '')
  assert.equal(target.hidden, true)
  assert.equal(ui.$('#reason').textContent, reason)
  assert.equal(ui.reviewId, manual.nonce)
  assert.equal(ui.reviewExpires, manual.expires)
  assert.equal(resume.hidden, false)
  await submit(trusted)
  change.onclick(trusted)
  target.value = 'Help'
  target.oninput(trusted)
  await submit(trusted)
  back(trusted)
  assert.equal(target.value, 'Help')
  change.onclick(trusted)
  await ui.review(true)
  assert.deepEqual(sent, [])
  await resume.onclick(trusted)
  assert.deepEqual(sent, [['resume_navigation', { nonce: manual.nonce }]])
  ui.displayReview({ ...manual, nonce: 'new' })
  change.onclick(trusted)
  target.value = 'Help'
  target.oninput(trusted)
  back(trusted)
  await submit(trusted)
  assert.equal(target.value, 'Help')
  assert.equal(sent.length, 1)
})

test('Unverified disclosure reviews show unknown risk without changing navigation controls', () => {
  const ui = reviewUI()
  const { $ } = ui
  const card = {
    label: 'Show Review', context: 'Safari · Workspace', details: 'Click Show Review\nSafari · Workspace',
    reason: 'Extra navigation step. The next control is missing. Review the target and effect',
    expires: Date.now() + 45000, probability: 0,
  }
  const score = $('#risk-score')
  const change = $('[data-action="change-target"]')
  const takeover = $('[data-action="take-over"]')
  const find = $('[data-action="redirect"]')
  ui.displayReview({ ...card, nonce: 'typed', steerable: true, takeover: true })
  assert.equal(score.textContent, 'Risk unknown')
  assert.equal($('#reason').textContent, card.reason)
  assert.equal(takeover.hidden, false)
  assert.equal(change.hidden, false)
  change.onclick(trusted)
  assert.equal(find.hidden, false)
  assert.equal(find.textContent, 'Find instead')
  assert.equal(score.hidden, true)

  ui.displayReview({ ...card, nonce: 'standard' })
  assert.equal(score.hidden, false)
  assert.equal(score.textContent, 'Risk unknown')
  assert.equal(takeover.hidden, true)
  assert.equal(change.hidden, true)
  change.onclick(trusted)
  assert.equal(find.hidden, true)

  ui.displayReview({ ...card, nonce: 'manual', manual: true })
  assert.equal(score.hidden, true)
  assert.equal(score.textContent, '')
  for (const [probability, badge] of [
    [0.005, '1% risk'], [0.00499, 'Risk unknown'], [0.156, '16% risk'], [1, '100% risk'],
    [1.001, 'Risk unknown'], [-0.2, 'Risk unknown'], [NaN, 'Risk unknown'], [Infinity, 'Risk unknown'],
    [undefined, 'Risk unknown'], [null, 'Risk unknown'], ['0.5', 'Risk unknown'], [true, 'Risk unknown'],
  ]) {
    ui.displayReview({ ...card, nonce: String(probability), probability })
    assert.equal(score.hidden, false)
    assert.equal(score.textContent, badge, String(probability))
  }
  ui.displayReview({ ...card, nonce: 'saved', details: 'Create item · Reminder' })
  assert.equal(score.textContent, 'Saved item')
  ui.displayReview({ ...card, nonce: 'question', label: 'Ask Claude', context: 'Text only · One question', rect: { w: 0, h: 0 } })
  assert.equal(score.textContent, 'External request')
})
