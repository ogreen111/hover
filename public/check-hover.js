import { $, icon, providers } from './layout.js'
import { MicCheck } from './mic-check.js'

const results = {
  passed: 'Passed',
  auth: 'Check sign-in or the API key.',
  cli_signed_out: 'CLI is missing or signed out. Sign in under Connections > Execution.',
  server_offline: 'Local model server is not running. Start Ollama or LM Studio, or pick another model.',
  model_not_found: 'Model not installed on your local server. Click List models in Connections > Execution.',
  local_key_untested: 'Local server key not tested this session. Test it in Connections > API keys.',
  limited: 'Provider limit reached. Try later.',
  failed: 'No usable reply. Check the saved model and connection.',
  image_rejected: 'Image request rejected. Check the model and endpoint.',
  unexpected: 'Unexpected answer. This check did not pass.',
  capture_failed: 'Could not verify the sample. Check Screen Recording and reopen Hover.',
  unavailable: 'End any task or call, then reopen Check Hover.',
  silent: 'No sound detected. Check the input in Voice.',
  heard: 'Sound detected',
  mic_error: 'Check microphone access and the input in Voice.',
  checking: 'Checking…',
}

const row = (key, label, symbol, button = '') =>
  `<div class="setup-row">${icon(symbol)}<div><strong>${label}</strong><small id="result-${key}" role="status"></small></div>${
    button ? `<button type="button" class="soft" data-check="${key}">${button}</button>` : ''
  }</div>`

export const setupDialog = () => `<dialog id="check-hover" aria-labelledby="setup-title">
  <div class="panel-head"><h2 id="setup-title">Check Hover</h2><button class="soft" autofocus data-check="close">Done</button></div>
  <p class="hint" id="setup-info"></p>
  ${row('access', 'Desktop control', 'cursor-click', 'Desktop access')}
  ${row('capture', 'Screen sharing', 'monitor', 'Test capture')}
  ${row('mic', 'Microphone', 'microphone', 'Test mic')}
  <div class="check-provider"><strong id="check-model"></strong>
  <p class="hint" id="setup-billing"></p></div>
  ${row('text', 'Text reply', 'chat-circle-text', 'Test text')}
  ${row('vision', 'Image understanding', 'image', 'Test image')}
  <div class="button-row check-actions">
    <button class="soft" data-check="practice">Practice approval</button>
    <button class="quiet" data-check="summary" aria-expanded="false" aria-controls="setup-summary">Preview summary</button>
  </div>
  <div id="practice-card" hidden></div>
  <div id="setup-summary" hidden><pre tabindex="0"></pre><button class="soft" data-check="copy">Copy summary</button></div>
</dialog>`

// No arbitrary provider names, errors, addresses, paths or window content in a report.
export function setupSummary(s, checks) {
  const { permissions: p, prefs, supports } = s
  const platform = ['macos', 'windows', 'linux'].includes(supports?.platform) ? supports.platform : 'unknown'
  const version = /^\d+\.\d+\.\d+$/.test(s.app_version) ? s.app_version : ''
  const provider = Object.hasOwn(providers, prefs.vessel) ? providers[prefs.vessel] : 'unknown'
  const mode = { drive: 'Safety', yolo: 'YOLO', guide: 'Guide', background: 'Read only', dry_run: 'Preview' }
  const lines = [
    `Hover ${version} · ${platform}`,
    `${Object.hasOwn(mode, s.mode) ? mode[s.mode] : 'Unknown mode'} · ${provider}`,
    'Sharing · ' + sharing(prefs),
    'Desktop adapter · ' + (supports?.desktop_control ? 'available' : 'unavailable'),
    'Accessibility · ' + (p.accessibility ? 'available' : 'off'),
    'Input access · ' + (p.monitor_allowed || p.monitor ? 'available' : 'off'),
    'Input listener · ' + (p.monitor ? 'running' : 'offline'),
    'Capture access · ' + (p.capture ? 'available' : 'off'),
  ]
  for (const key of ['capture', 'mic', 'text', 'vision']) {
    const value = checks[key]
    lines.push(key + ' test · ' + (Object.hasOwn(results, value) ? value : 'untested'))
  }
  return lines.join('\n')
}
const sharing = (prefs) => (!prefs.screen ? 'Off' : prefs.pixels ? 'Text and images' : 'Text only')

export function setupChecks({ current, send, panel, refresh, notify }) {
  const dialog = $('#check-hover')
  const button = (key) => dialog.querySelector('[data-check="' + key + '"]')
  const summary = $('#setup-summary')
  const practice = $('#practice-card')
  let checks = {},
    busy = '',
    serial = 0,
    revision,
    heard = false
  const mic = new MicCheck(({ active, message, level, permission }) => {
    if (!dialog.open) return
    heard ||= level >= 0.05
    checks.mic = active
      ? 'checking'
      : message.startsWith('Sound detected')
        ? 'heard'
        : permission || !message.startsWith('No sound')
          ? 'mic_error'
          : 'silent'
    busy = active ? 'mic' : ''
    paint()
    if (active) $('#result-mic').textContent = message
  })
  function paint() {
    if (!dialog.open) return
    const s = current()
    if (revision !== s.settings_id) {
      dialog.close()
      notify('Settings changed. Reopen Check Hover.')
      return
    }
    const { permissions: p, prefs, supports } = s
    const mac = supports?.platform === 'macos'
    const sample = mac && prefs.screen && prefs.pixels && p.capture
    const label = (key, text, good) => {
      const node = $('#result-' + key)
      const value = checks[key]
      node.textContent =
        key === 'capture' && value === 'passed'
          ? sharing(prefs) + ' · Sample captured locally'
          : results[value] || text
      node.dataset.tone = value
        ? ['passed', 'heard'].includes(value)
          ? 'good'
          : value === 'checking'
            ? ''
            : 'bad'
        : good
          ? 'good'
          : ''
    }
    const enabled = supports?.desktop_control && p.accessibility && p.monitor
    label(
      'access',
      !supports?.desktop_control
        ? 'Unavailable on this desktop.'
        : !p.accessibility
          ? 'Allow Accessibility for this copy of Hover.'
          : p.monitor
            ? 'Accessibility available · Input listener running'
            : p.monitor_allowed
              ? 'Accessibility available · Input listener offline. Quit and reopen Hover, or remove and re-add Hover in Input Monitoring.'
              : 'Accessibility available · Allow Input Monitoring for Hover.',
      enabled,
    )
    if (!sample) delete checks.capture
    label(
      'capture',
      sharing(prefs) +
        (prefs.screen && prefs.pixels
          ? !p.capture
            ? ' · Check Screen Recording.'
            : sample
              ? ' · Test a temporary blue window locally.'
              : ' · Capture not tested.'
          : ' · No window images.'),
    )
    button('capture').hidden = !sample
    label('mic', 'Speak for 8 seconds. Local test only.')
    button('mic').textContent = busy === 'mic' ? 'Stop test' : 'Test mic'
    const name = providers[prefs.vessel] || 'Saved connection'
    $('#check-model').textContent = name + (prefs.local_only ? ' · Device only' : '')
    $('#setup-billing').textContent =
      'Text and image tests use your saved execution model. The image is made of colored tiles. No screen content is sent.' +
      (prefs.vessel === 'local'
        ? ' Check whether your server forwards requests.'
        : ' Provider charges may apply.')
    label('text', 'Check for a short reply.')
    label('vision', 'Ask the model to identify the sample colors.')
    for (const key of ['text', 'vision', 'capture', 'mic']) {
      button(key).disabled = !!busy && !(busy === 'mic' && key === 'mic')
    }
    summary.querySelector('pre').textContent = setupSummary(s, checks)
    button('copy').textContent = 'Copy summary'
  }
  function stop() {
    serial++
    mic.stop()
    busy = ''
    if (dialog.open) dialog.close()
  }
  window.addEventListener('blur', () => mic.stop(heard ? 'Sound detected' : 'No sound'))
  window.addEventListener('pagehide', stop)
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) stop()
  })
  dialog.onclose = () => {
    if (dialog.open) return
    stop()
    practice.replaceChildren()
    summary.querySelector('pre').textContent = ''
  }
  dialog.onclick = async (event) => {
    const el = event.target.closest('button[data-check]')
    if (!el || !event.isTrusted || !dialog.open || document.hidden || el.disabled) return
    const key = el.dataset.check
    if (key === 'close') return dialog.close()
    if (key === 'access') {
      dialog.close()
      return panel('permissions')
    }
    if (key === 'summary') {
      summary.hidden = !summary.hidden
      button(key).setAttribute('aria-expanded', String(!summary.hidden))
      if (!summary.hidden) summary.scrollIntoView({ block: 'nearest' })
      return
    }
    if (key === 'copy') {
      try {
        await navigator.clipboard.writeText(summary.querySelector('pre').textContent)
        el.textContent = 'Copied'
      } catch {
        el.textContent = 'Select the summary to copy'
      }
      return
    }
    if (key === 'practice') {
      practice.hidden = false
      practice.innerHTML =
        '<strong>Simulation · Add a star to a sample note?</strong><p class="hint">This changes only the example below. It does not test system access.</p><div class="button-row"><span id="practice-result" role="status">☆ Sample note</span><button data-check="deny" class="soft">Cancel</button><button data-check="allow" class="primary">Approve once</button></div>'
      button('deny').focus()
      practice.scrollIntoView({ block: 'nearest' })
      return
    }
    if (key === 'deny' || key === 'allow') {
      $('#practice-result').textContent = key === 'deny' ? '☆ Cancelled. No change.' : '★ Star added once.'
      button('allow').disabled = button('deny').disabled = true
      button('practice').focus({ preventScroll: true })
      return
    }
    if (busy === 'mic' && key === 'mic') return mic.stop(heard ? 'Sound detected' : 'No sound')
    if (busy || !['mic', 'vision', 'capture', 'text'].includes(key)) return
    if (document.body.classList.contains('live')) return notify('End the call before testing.', true)
    if (key === 'mic') {
      heard = false
      if (!navigator.mediaDevices?.getUserMedia || !window.AudioContext) {
        checks.mic = 'mic_error'
        return paint()
      }
      return mic.start(current().prefs.mic)
    }
    const ticket = ++serial
    busy = key
    checks[key] = 'checking'
    paint()
    if (!dialog.open) return
    try {
      const reply = await send('check_hover', { expected: revision, test: key })
      if (serial === ticket) checks[key] = Object.hasOwn(results, reply.status) ? reply.status : 'failed'
    } catch {
      if (serial === ticket) checks[key] = 'unavailable'
    } finally {
      if (serial === ticket) {
        busy = ''
        paint()
      }
    }
  }
  return {
    stop,
    paint,
    async open() {
      if (dialog.open) return
      const token = ++serial
      await refresh()
      if (token !== serial || $('#connections').hidden || document.hidden) return
      revision = current().settings_id
      checks = {}
      $('#setup-info').textContent = 'Using saved settings. Choose which checks to run.'
      summary.hidden = practice.hidden = true
      button('summary').setAttribute('aria-expanded', 'false')
      dialog.showModal()
      paint()
    },
  }
}
