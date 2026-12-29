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
    confirmed: false,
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

test('Phase 13 shows exact form and link details before approval without relabeling ordinary controls', () => {
  const elements = new Map()
  const $ = (selector) => {
    if (!elements.has(selector)) elements.set(selector, {
      firstChild: {}, classList: { toggle() {} }, setAttribute() {}, style: { setProperty() {} }, focus() {},
    })
    return elements.get(selector)
  }
  const ui = { $, all: () => [], plain: String, reviewId: null, reviewExpires: null, reviewTimer: null, confirmed: false,
    clearInterval() {}, setInterval() {} }
  runInNewContext(displaySource, ui)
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
    reviewId: 'expired', reviewExpires: 1000, confirmed: false,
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
