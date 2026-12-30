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
    $: () => reason,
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
      hidden: false, firstChild: {}, classList: { toggle() {} }, setAttribute() {}, style: { setProperty() {} }, focus() {},
    })
    return elements.get(selector)
  }
  const buttons = ['change-target', 'cancel', 'approve', 'redirect', 'details'].map(action => $(`[data-action="${action}"]`))
  const ui = { $, all: () => buttons, plain: String, reviewId: null, reviewExpires: null, reviewTimer: null, confirmed: false, editingTarget: false,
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
    assert.equal($('[data-action="approve"]').firstChild.textContent.trim(), action)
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
    Date: { now: () => 1000 }, all: () => [],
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
