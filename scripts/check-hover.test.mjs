import { test } from 'node:test'
import assert from 'node:assert/strict'
import { setupSummary } from '../public/check-hover.js'

test('setup summary uses fixed status codes and excludes identifying input', () => {
  const secret = 'private-fixture-marker'
  const data = {
    prefs: {
      screen: true,
      pixels: false,
      vessel: 'compatible',
      compatible_url: secret,
      display_name: secret,
    },
    app_version: secret,
    mode: secret,
    executor: secret,
    sources: { local: secret },
    supports: { platform: secret, desktop_control: true },
    permissions: { accessibility: true, monitor_allowed: true, monitor: false },
  }
  const report = setupSummary(data, { vision: secret, text: 'passed', url: secret, mic: 'constructor' })
  assert.doesNotMatch(report, /private-fixture-marker|constructor/)
  assert.match(report, /Input access · available\nInput listener · offline/)
  assert.match(report, /Sharing · Text only/)
  assert.match(report, /text test · passed\nvision test · untested/)
})

test('setup summary preserves new fixed diagnostic status codes without leaking arbitrary values', () => {
  const base = {
    prefs: { screen: true, pixels: true, vessel: 'local' },
    app_version: '0.9.13',
    mode: 'drive',
    supports: { platform: 'macos', desktop_control: true },
    permissions: { accessibility: true, monitor_allowed: true, monitor: true, capture: true },
  }
  for (const code of ['server_offline', 'model_not_found', 'local_key_untested', 'cli_signed_out']) {
    const report = setupSummary(base, { text: code, vision: 'image_rejected' })
    assert.match(report, new RegExp(`text test · ${code}\\nvision test · image_rejected`))
  }
})
