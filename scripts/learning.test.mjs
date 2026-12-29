import test from 'node:test'
import assert from 'node:assert/strict'
import { learning } from '../public/learning.js'

class Node {
  constructor(tag) {
    this.tag = tag
    this.children = []
  }
  setAttribute(name, value) {
    this[name] = value
  }
  append(...nodes) {
    for (const node of nodes) node.parent = this
    this.children.push(...nodes)
  }
  replaceChildren(...nodes) {
    this.children = []
    this.append(...nodes)
  }
  replaceWith(...nodes) {
    this.parent.children.splice(this.parent.children.indexOf(this), 1, ...nodes)
    for (const node of nodes) node.parent = this.parent
  }
  remove() {
    this.replaceWith()
  }
  all() {
    return [this, ...this.children.flatMap((node) => node.all())]
  }
  contains(node) {
    return this.all().includes(node)
  }
  dispatchEvent(event) {
    this.event = event
  }
}

function fixture(t) {
  const storage = new Map()
  const original = Object.getOwnPropertyDescriptor(globalThis, 'localStorage')
  Object.defineProperty(globalThis, 'localStorage', {
    configurable: true,
    value: { getItem: (key) => storage.get(key) ?? null, setItem: (key, value) => storage.set(key, value) },
  })
  globalThis.document = { createElement: (tag) => new Node(tag) }
  t.after(() => {
    delete globalThis.document
    if (original) Object.defineProperty(globalThis, 'localStorage', original)
    else delete globalThis.localStorage
  })
  const root = new Node('div')
  const drafts = []
  const notices = []
  const mount = () =>
    learning({
      root,
      draft: (text) => (drafts.length ? false : !!drafts.push(text)),
      notify: (...args) => notices.push(args),
    })
  const find = (label) =>
    root
      .all()
      .find((node) => (node.tag === 'button' && node.textContent === label) || node['aria-label'] === label)
  const select = (value) => {
    const picker = find('Learning profile')
    picker.value = value
    picker.onchange()
    assert.equal(root.event.type, 'learning-profile-change')
  }
  const click = (label) => find(label).onclick()
  return { ...mount(), mount, select, find, click, drafts, notices, storage }
}

test('only explicit saves survive dismissal, reset and restart', (t) => {
  const { observe, clearSession, select, find, click, storage, mount } = fixture(t)
  const goal = 'Check weather in Paris'
  observe(goal)
  select('Personal')
  observe(goal)
  assert.ok(!find('Save task'))
  observe(goal)
  assert.equal(find('Task template').value, goal)
  click('Dismiss')
  observe(goal)
  assert.ok(!find('Save task'))
  clearSession()
  observe(goal)
  observe(goal)
  assert.equal(storage.size, 0)
  find('Task template').value = 'Check weather in {{city}}'
  click('Save task')
  assert.ok(![...storage.values()].join().includes('Paris'))
  mount()
  assert.ok(!find('Task template'))
  select('Personal')
  assert.equal(find('Task template').value, 'Check weather in {{city}}')
  click('Delete')
  select('Personal')
  assert.ok(!find('Task template'))
})

test('drafts substitute repeated fields literally and use only saved preferences', (t) => {
  const { observe, select, find, click, drafts, notices, storage } = fixture(t)
  select('Work')
  observe('Review report')
  observe('Review report')
  click('Save task')
  find('Task template').value = 'Review {{item}} and archive {{item}} for {{team}}'
  click('Use draft')
  assert.equal(drafts.length, 0)
  click('Save changes')
  find('Preference for future drafts').value = 'Use short bullets'
  click('Save preference')
  select('Work')
  find('item').value = '$& <img>'
  click('Use draft')
  assert.equal(drafts.length, 0)
  find('team').value = 'Design'
  click('Use draft')
  assert.deepEqual(drafts, ['Review $& <img> and archive $& <img> for Design\nPreference: Use short bullets'])
  assert.ok(![...storage.values()].join().includes('Design'))
  find('item').value = 'Other'
  find('team').value = 'Sales'
  click('Use draft')
  assert.equal(notices.at(-1)[1], true)
  assert.equal(drafts.length, 1)
  find('Preference for future drafts').value = ''
  click('Save preference')
  assert.ok(![...storage.values()].join().includes('bullets'))
})

test('profile switching removes suggestions, pending fields and stale controls', (t) => {
  const { observe, select, find, click, drafts, storage } = fixture(t)
  select('Work')
  observe('Read {{file}}')
  observe('Read {{file}}')
  click('Save task')
  find('file').value = 'Budget'
  const stale = find('Use draft')
  observe('Other')
  observe('Other')
  select('Personal')
  assert.ok(!find('Task template'))
  stale.onclick()
  assert.deepEqual(drafts, [])
  observe('Other')
  assert.ok(!find('Save task'))
  find('Preference for future drafts').value = 'Personal only'
  click('Save preference')
  select('Work')
  assert.equal(find('file').value, '')
  assert.equal(find('Preference for future drafts').value, '')
  assert.equal(storage.size, 2)
})

test('filter sensitive goals, edits, inputs and corrupted storage without leaking values', (t) => {
  const { observe, select, find, click, drafts, storage, notices } = fixture(t)
  select('Personal')
  for (const goal of [
    'yes',
    'Go ahead!',
    'Approve',
    'password: example',
    'Bearer abc',
    'api_key=123',
    'copy sk-example',
    'read https://user:pass@example.org',
  ]) {
    observe(goal)
    observe(goal)
    assert.ok(!find('Save task'))
  }
  find('Preference for future drafts').value = 'token: example'
  click('Save preference')
  observe('Read {{file}}')
  observe('Read {{file}}')
  for (const invalid of ['{{bad name}}', 'secret: example']) {
    find('Task template').value = invalid
    click('Save task')
    assert.equal(storage.size, 0)
  }
  find('Task template').value = 'Read {{file}}'
  click('Save task')
  find('file').value = 'password: example'
  click('Use draft')
  assert.equal(drafts.length, 0)
  localStorage.setItem = () => {
    throw new Error('quota')
  }
  click('Delete')
  assert.ok(find('Use draft'))
  storage.set([...storage.keys()][0], '{broken')
  select('Personal')
  assert.ok(!find('Task template'))
  assert.equal(notices.at(-1)[1], true)
  assert.ok(!JSON.stringify(notices).includes('example'))
})
