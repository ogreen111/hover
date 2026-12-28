import test from 'node:test'
import assert from 'node:assert/strict'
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
