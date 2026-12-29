import test from 'node:test'
import assert from 'node:assert/strict'
import { answerHealth, compatibleKey, providerForm } from '../public/providers.js'

const state = { keys: {}, router_key: true, trustedrouter_key: true }

test('router indicators recognize the same endpoint forms as the backend', () => {
  for (const [url, label] of [
    ['https://OpenRouter.ai:443/api/v1', 'OpenRouter'],
    ['https://api.trustedrouter.com/v1', 'TrustedRouter'],
  ]) {
    for (const suffix of ['', '/', '/chat/completions/', '/responses', '/messages', '/models', '/api/chat', '/api/tags'])
      assert.equal(compatibleKey(state, url + suffix, 'chat'), label, url + suffix)
  }
  assert.equal(compatibleKey(state, 'https://api.trustedrouter.com', 'chat'), 'TrustedRouter')
})

test('router indicators reject lookalikes, invalid URLs and unavailable keys', () => {
  const url = 'https://openrouter.ai/api/v1'
  for (const other of [
    'https://openrouter.ai.example.org/api/v1', 'https://openrouter.ai:8443/api/v1',
    'https://user@openrouter.ai/api/v1', 'http://openrouter.ai/api/v1', 'blob:' + url,
    url + '/extra', url + '?', url + '#', url + ' ', 'invalid',
  ]) assert.equal(compatibleKey(state, other, 'chat'), '', other)
  assert.equal(compatibleKey(state, url, 'ollama'), '')
  assert.equal(compatibleKey({ ...state, router_key: false }, url, 'chat'), '')
  const saved = { ...state, keys: { compatible: true }, prefs: { compatible_url: url, compatible_protocol: 'chat' } }
  assert.equal(compatibleKey(saved, url, 'chat'), 'Compatible API')
  assert.equal(compatibleKey(saved, url + '/', 'responses'), 'Compatible API')
  saved.prefs.compatible_url = url + '/chat/completions'
  assert.equal(compatibleKey(saved, url, 'messages'), 'Compatible API')
  assert.equal(compatibleKey(saved, url + '/other', 'chat'), '')
  assert.equal(compatibleKey(saved, 'https://api.trustedrouter.com/v1', 'chat'), 'TrustedRouter')
  assert.equal(compatibleKey(saved, 'invalid', 'chat'), '')
})

test('Gemini Helium is selectable alongside Neon and Carbon', async () => {
  const { providers } = await import('../public/layout.js')
  assert.equal(providers.helium, 'Gemini Helium · API')
  assert.equal(providers.gemini, 'Gemini 4 Neon · API')
  assert.equal(providers.carbon, 'Gemini 4 Carbon · API')
})

test('answer health preserves newest-first observations and renders only escaped metrics', () => {
  assert.match(answerHealth(), /No answers/)
  assert.equal(answerHealth([]), answerHealth())
  const row = {
    model: '<b>Helium</b>', status: 'ok', kind: 'fallback', latency_ms: 120, age_secs: 0,
    attempts: 2, failures: 1, prompt: 'private question', error: 'private diagnostics',
  }
  const html = answerHealth([row, { ...row, model: 'Neon', status: '<error>', kind: 'primary', age_secs: 5 }])
  assert.match(html, /&lt;b&gt;Helium&lt;\/b&gt; · ok[\s\S]*fallback · 120 ms · 0 s ago · Attempts 2 · Failures 1/)
  assert.match(html, /Helium[\s\S]*Neon · &lt;error&gt;/)
  assert.doesNotMatch(html, /private|<b>|<error>/)
})

test('answer health shows the third attempt and only active recovery pauses', () => {
  const row = { model: 'Local', status: 'ok', kind: 'rescue', latency_ms: 30, age_secs: 1, attempts: 1, failures: 0 }
  assert.match(answerHealth([row]), /rescue · 30 ms/)
  for (const cooldown_secs of [0, undefined])
    assert.doesNotMatch(answerHealth([{ ...row, cooldown_secs }]), /skips this model/)
  assert.match(answerHealth([{ ...row, model: 'Helium', kind: 'primary', status: '429', cooldown_secs: 42 }]), /If enabled, Helium with local recovery skips this model for 42 s/)
})

test('Subscription first is opt-in and covers only standalone answers', () => {
  const form = providerForm()
  assert.match(form, /<select id="answer_route"[^>]*><option value="off">.*<option value="subscription">Subscription first<\/option>/)
  assert.match(form, /standalone plain text answers.*Voice and Decision are separate.*never retries actions.*Subscription first.*three distinct attempts/)
})

test('CLI cooldowns identify Subscription first in answer health', () => {
  for (const model of ['Codex', 'Claude']) {
    const row = { model, status: 'unavailable', kind: 'primary', latency_ms: 10, age_secs: 2, attempts: 1, failures: 1 }
    assert.match(answerHealth([{ ...row, cooldown_secs: 58 }]), /Subscription first skips this model for 58 s/)
    assert.doesNotMatch(answerHealth([{ ...row, cooldown_secs: 0 }]), /skips this model/)
  }
})
