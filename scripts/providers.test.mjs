import test from 'node:test'
import assert from 'node:assert/strict'
import { compatibleKey } from '../public/providers.js'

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
