import { setupChecks, setupDialog } from './check-hover.js'
import { MicCheck } from './mic-check.js'
import { geminiSettings, catalogDialog, catalog } from './voice-catalog.js'
import { phoneForm, phonePanel } from './phone-panel.js'
import { bridgeForm, bridgePanel } from './bridge.js'
import { answerHealth, providerForm, providerPanel, pendingLogin, compatibleKey } from './providers.js'
import { $, all, icon, safe, option, select, sw, header, voices, googleVoice, fireIcon } from './layout.js'

const services = {
  google: 'Google AI',
  fish: 'Fish Audio',
  firecrawl: 'Firecrawl',
  google_places: 'Google Places',
  anthropic: 'Anthropic',
  openai: 'OpenAI',
  compatible: 'Compatible API',
  local: 'Local server',
}
const themes = { system: 'Match system', light: 'Light', dark: 'Dark' }
// The saved value, its name and the colour of its swatch. Empty keeps the built-in blue.
const accents = [
  ['', 'Hover blue', '#2468b5'],
  ['#5b5bd6', 'Indigo'],
  ['#8e4ec6', 'Violet'],
  ['#d6409f', 'Pink'],
  ['#e5700f', 'Orange'],
  ['#0d9488', 'Teal'],
  ['#64748b', 'Graphite'],
]
const highlights = { corners: 'Corners', outline: 'Outline', tinted: 'Tinted' }
const highlightSizes = { standard: 'Standard', large: 'Large' }
const cursorSizes = { small: 'Small', standard: 'Standard', large: 'Large' }
const swatches = accents
  .map(([value, name]) => `<button type="button" class="swatch" data-accent="${value}" aria-label="${name}" title="${name}" aria-pressed="false"></button>`)
  .join('')
const permissionNames = {
  accessibility: 'Accessibility',
  monitor: 'Input monitoring',
  capture: 'Screen recording',
  microphone: 'Microphone',
}
const sections = {
  planner: 'Execution',
  voice: 'Voice',
  permissions: 'Desktop access',
  keys: 'API keys',
  integrations: 'Integrations',
}
const field = (key, title, hint = '', more = '') =>
  `<label>${title}<input id="${key}" placeholder="${hint}" autocomplete="off" ${more}></label>`
const consent = () => `<div class="group"><h2>Desktop access</h2>
<p class="hint" id="screen-call-hint" hidden>End the call before saving. Start a new call after saving to use these settings.</p>
${sw('screen', 'Read the active window', 'Allow your model and Decision 2 to see the window title and control labels. OCR can read custom controls.')}
${sw('incognito_shield', 'Incognito shield', 'Avoid reading anything in Incognito, InPrivate or Private Browsing windows: no text, controls, URLs or screenshots.')}
${sw('pixels', 'Include window images', 'Allow snapshots of the active window for tasks and screen questions. Hide private content first.')}
${sw('thumbnails', 'Save local previews', 'Keep small screenshots in your activity log. Exports include these images.')}
</div>
<div class="group"><h2>System permissions</h2><p class="hint" id="permissions-intro">Desktop control uses Accessibility and Input Monitoring. Hover notices most changes by itself. Images and voice are optional.</p>
<div class="provider-line" id="repair-access" hidden><span><strong>Already enabled after an update?</strong><small>Remove the old Hover entry in System Settings, add this copy, then quit and reopen Hover. Or reset in Terminal: <code>tccutil reset Accessibility app.reflexdesk.desktop</code></small></span><div class="button-row"><button type="button" class="soft" data-action="reveal-app">Show Hover in Finder</button><button type="button" class="soft" data-action="quit">Quit Hover</button></div></div>
<div class="provider-line" id="repair-source" hidden><span><strong>Running from source?</strong><small>Grant Accessibility, Input Monitoring, and Screen Recording to your terminal app, then quit and reopen it.</small></span></div>
${Object.entries(permissionNames)
  .map(
    ([kind, title]) =>
      `<div class="provider-line"><span><strong>${title}</strong><small id="permission-${kind}">Checking</small></span>${kind === 'capture' ? '<button class="soft" type="button" data-action="quit" id="capture-restart" hidden>Quit Hover</button>' : ''}<button class="soft" data-permission="${kind}" type="button">Open settings ${icon('arrow-square-out')}</button></div>`,
  )
  .join('')}
</div>`
function form() {
  return `${header('Connections', 'Choose what runs tasks, answers questions and searches the web.', `<div class="button-row"><button type="button" data-action="check-hover" class="soft">${icon('pulse')} Check Hover</button><button data-action="refresh" class="soft">${icon('arrow-clockwise')} Refresh</button></div>`)}
    <div class="config-tabs" aria-label="Connection settings" role="tablist">${Object.entries(sections)
      .map(
        ([name, label]) =>
          `<button class="tab" id="choose-${name}" role="tab" aria-controls="settings-${name}" data-panel="${name}">${label}</button>`,
      )
      .join('')}</div>
    ${pendingLogin()}
    <form id="preferences" aria-label="Connection preferences"><div class="group-wrap">
    <div data-section="planner">${providerForm()}</div>
    <div data-section="voice" hidden>
       <div class="group voice-setup">
       <aside class="voice-portrait"><img width="230" height="119" alt="" id="voice-print" loading="lazy">
         <h2 id="voice-title"></h2>
         <p id="voice-description"></p>
         <span id="audio-capabilities"></span>
       </aside>
       <div class="voice-fields">
       <div class="field-grid"><label>Service${select('voice', voices, 'Voice service')}</label><label>Microphone${select('mic', { '': 'System default' }, 'Microphone')}</label></div>
       <div class="planner-info" id="voice-key-row" hidden><p class="hint" id="voice-key-hint"></p><button class="quiet" type="button" data-panel="keys" data-jump>API keys ${icon('arrow-right')}</button></div>
        <div class="mic-check" id="mic-check">
          <div class="button-row">
            <button type="button" id="check-input" class="soft" aria-describedby="check-hint">Test mic</button>
            <span class="mic-level" role="meter" aria-label="Microphone level" aria-valuenow="0" aria-valuemin="0" aria-valuemax="100"><span></span></span>
            <button type="button" class="quiet" data-permission="microphone" id="mic-settings" hidden>Open settings ${icon('arrow-square-out')}</button>
          </div>
          <p class="hint" role="status" id="check-hint"></p>
        </div>
        <div id="mic-options">${sw('start_muted', 'Start calls muted', 'Hold to talk in the floating bar, or unmute for continuous speech. Connected time may still be billed.')}${sw('direct_mic', 'Direct input', 'Boost quiet interfaces. Use headphones and system default for a Mac studio mic on input 1.')}</div>
        <div id="fish-voice">${field('fish_voice', 'Voice ID', 'Account default')}</div>
        <p class="hint" id="fish-live-note" hidden>Uses Fish Realtime1-Mini with a Fish API key. No private agent required. Connected time is billed even on mute. Audio, tool results and transcripts go to Fish under your account’s retention settings.</p>
        <div id="agent">
          <p class="hint">Calls use your Fish Audio account balance.</p>
          <div class="field-grid">${field('agent_id', 'Private agent ID', 'Created during setup')}</div>
          <p class="hint">Setup connects six local tools to a private agent. Recording stays off.</p>
          <div class="button-row"><button class="soft" type="button" data-action="setup-agent">Set up private agent</button><button type="button" class="soft" data-action="verify-agent">Verify agent</button></div>
        </div>
        ${geminiSettings()}
        <p class="hint" id="text-hint" hidden>Type a command or use dictation in the command field.</p>
       </div>
      </div>
    </div>
    <div data-section="permissions" hidden>${consent()}</div>
    <div data-section="keys" hidden>
      <div class="group"><h2>API keys</h2><p class="hint">New keys are stored in your system credential manager. Removing one restores any key in your home environment file. Saved keys are never displayed.</p><p class="hint" id="bound-key"></p>
        ${Object.entries(services)
          .map(
            ([key, title]) =>
              `<div class="provider-line"><span><strong>${key === 'firecrawl' ? fireIcon : ''}${title}</strong><small id="key-${key}"></small></span><button class="soft" data-key="${key}" type="button">Manage key</button></div>`,
          )
          .join('')}
      </div>
    </div>
    <div data-section="integrations" hidden>
      <div class="group"><h2>Memory and Workspace</h2>
        ${sw('embedding', 'Semantic memory search', 'Generate vectors with Google Embedding 2. Saved facts and search terms go to Google. Keyword search stays local.')}
        ${sw('allow-workspace', 'Enable Google Workspace', 'Use your local Workspace CLI for mail and calendar. Drafts require a separate review.')}
        <p id="gws-status" class="hint"></p>
        <div class="button-row"><button data-login="gws" type="button" class="soft" id="login-workspace" hidden>Sign in with Google ${icon('arrow-square-out')}</button><span class="hint" id="gws-note" hidden>Requests read access to Gmail and Calendar.</span></div>
      </div>
      ${bridgeForm()}
      ${phoneForm()}
      <div class="group"><h2>Appearance</h2><div class="field-grid"><label>Theme${select('theme', themes, 'Theme')}</label></div><p class="hint" id="theme-hint" hidden></p>
        <div class="accent-setting"><span id="accent-title">Accent color</span><div class="swatches" role="group" aria-labelledby="accent-title">${swatches}<input type="color" id="accent-custom" aria-label="Custom accent color" title="Custom accent color"></div><input type="hidden" id="accent"></div>
        <p class="hint">Also colors the cursor and target highlight. Hover lightens or darkens a color that would be hard to read. Approval windows keep their built-in colors.</p>
        <div class="field-grid marker-fields"><label>Target highlight${select('highlight', highlights, 'Target highlight')}</label><label>Highlight size${select('highlight_size', highlightSizes, 'Highlight size')}</label><label>Cursor size${select('cursor_size', cursorSizes, 'Cursor size')}</label></div></div>
      <div class="group"><h2>Local profile</h2><div class="field-grid">${field('display_name', 'Display name', 'Optional', 'maxlength="32"') + field('timezone', 'Time zone', 'local', 'maxlength="64"')}</div><p class="hint">Use local for the system time zone, or enter an IANA name such as Europe/London.</p></div><div class="group"><h2>Application</h2><div class="button-row"><button class="quiet" type="button" data-action="licenses">Interface licenses</button><button type="button" class="soft danger push" data-action="quit">Quit Hover</button></div></div>
    </div>
    </div><footer class="save-bar"><span class="hint" id="save-hint">Changes apply when you save.</span><div class="button-row"><button type="button" class="quiet" id="discard-settings" data-action="discard" hidden>Discard</button><button class="primary">Save settings ${icon('check')}</button></div></footer>
    </form>`
}
export function connections({ send, save, refresh, current, notify, protect }) {
  const root = $('#connections')
  root.innerHTML = form() + catalogDialog() + setupDialog()
  const library = catalog({ current, changed, send })
  const micReady = !!navigator.mediaDevices?.getUserMedia
  const checkButton = $('#check-input')
  const meter = $('.mic-level')
  const hint = $('#check-hint')
  const check = new MicCheck(({ message, active, level, permission }) => {
    const percent = Math.round(level * 100)
    meter.firstElementChild.style.width = percent + '%'
    meter.setAttribute('aria-valuenow', String(percent))
    if (checkButton.getAttribute('aria-pressed') !== String(active)) {
      checkButton.textContent = active ? 'Stop test' : 'Test mic'
      checkButton.setAttribute('aria-pressed', String(active))
    }
    $('#mic-settings').hidden = !permission
    const text = message || defaultHint()
    if (hint.textContent !== text) hint.textContent = text
    // Names and IDs are withheld until the first grant, so list again once.
    if (level && !micsListed) {
      micsListed = true
      void refreshMics().catch(() => {})
    }
  })
  let micsListed = false
  function defaultHint() {
    return $('#direct_mic').checked ? 'Tests the selected device locally for 8 seconds, before Direct input processing.' :
      'Check the input level for 8 seconds. No recording or voice call.'
  }
  function resetCheck() {
    check.stop()
    $('#mic-settings').hidden = true
    hint.textContent = defaultHint()
  }
  checkButton.onclick = (event) => {
    if (!event.isTrusted || document.hidden || activePanel !== 'voice') return
    if (check.test) return check.stop()
    if (document.body.classList.contains('live')) {
      hint.textContent = 'End the current voice call before testing.'
      return
    }
    if (!navigator.mediaDevices?.getUserMedia || !window.AudioContext) {
      hint.textContent = 'Microphone testing is unavailable here. Use your system sound settings.'
      return
    }
    library.stop()
    void check.start($('#mic').value)
  }
  window.addEventListener('pagehide', () => check.stop())
  window.addEventListener('blur', () => check.stop())
  document.addEventListener('visibilitychange', () => { if (document.hidden) check.stop() })
  const rtc = !!window.RTCPeerConnection,
    pcm = !!window.AudioWorkletNode
  const portraits = {
    fish_realtime: [
      'Speech to speech',
      'Talk naturally or interrupt. Fish hears your voice directly and can use your tools.',
    ],
    fish: ['Full duplex', 'Fish Audio uses Live 3. You can interrupt and change direction while it speaks.'],
    duplex: ['Full duplex', 'Talk and listen at the same time. Optimized for English.'],
    gemini: ['Multilingual', 'Pick a voice and an accent for everyday conversation.'],
    gemini4: ['Classic Live', 'Keep the previous Gemini voice experience.'],
    text: ['Text only', 'Use the keyboard with no cloud voice session.'],
  }
  let dirty = false,
    baseline = null,
    askedCapture = false,
    activePanel = 'planner',
    version = null,
    generation = 0
  const phone = phonePanel({ send, notify, protect })
  const bridge = bridgePanel({ send, current, notify, protect })
  const provider = providerPanel({ current, send, notify, values, changed, probe, protect, commit, edited })
  for (const x of all('[data-section]')) {
    x.id = 'settings-' + x.dataset.section
    x.setAttribute('role', 'tabpanel')
    x.setAttribute('aria-labelledby', 'choose-' + x.dataset.section)
    x.tabIndex = -1
  }
  const panel = (name = activePanel, focus = true) => {
    if (!(name in sections)) return
    resetCheck()
    bridge.conceal()
    phone.conceal()
    activePanel = name
    const target = $('#settings-' + name)
    // Reattach the form after a native hide/show. This refreshes the accessibility
    // subtree in the hosted webview while keeping unsaved inputs and listeners.
    const form = $('#preferences')
    if (focus && form) {
      form.remove()
      root.appendChild(form)
    }
    for (const x of all('[data-section]')) x.hidden = x !== target
    for (const x of all('.config-tabs [data-panel]')) {
      const selected = x.dataset.panel === name
      x.classList.toggle('active', selected)
      x.setAttribute('aria-selected', String(selected))
      x.tabIndex = selected ? 0 : -1
    }
    if (focus) target.focus({ preventScroll: true })
    $('#scroll').scrollTop = 0
  }
  const diagnostics = setupChecks({ current, send, panel, refresh, notify })
  panel('planner', false)
  $('.config-tabs').onkeydown = (e) => {
    if (!['ArrowLeft', 'ArrowRight', 'Home', 'End'].includes(e.key)) return
    e.preventDefault()
    const keys = Object.keys(sections)
    const i = keys.indexOf(activePanel)
    const next =
      keys[
        e.key === 'Home'
          ? 0
          : e.key === 'End'
            ? keys.length - 1
            : (i + keys.length + (e.key === 'ArrowRight' ? 1 : -1)) % keys.length
      ]
    panel(next, false)
    $('#choose-' + next).focus()
  }
  // Show which swatch, or the custom picker, holds the draft accent.
  const markAccent = () => {
    const value = $('#accent').value
    for (const swatch of all('.swatch')) swatch.setAttribute('aria-pressed', String(swatch.dataset.accent === value))
    const custom = $('#accent-custom')
    custom.value = value || accents[0][2]
    custom.dataset.chosen = String(!accents.some(([preset]) => preset === value))
  }
  for (const swatch of all('.swatch')) {
    const [, , color] = accents.find(([value]) => value === swatch.dataset.accent)
    swatch.style.setProperty('--swatch', color || swatch.dataset.accent)
    swatch.onclick = () => {
      $('#accent').value = swatch.dataset.accent
      changed()
    }
  }
  $('#accent-custom').addEventListener('input', (e) => ($('#accent').value = e.target.value))
  const change = () => {
    markAccent()
    const voice = $('#voice').value
    library.update(voice)
    const portrait = portraits[voice] || portraits.text
    $('#voice-title').textContent = portrait[0]
    $('#voice-description').textContent = portrait[1]
    const print = voice === 'fish_realtime' ? 'fish' : voice
    $('#voice-print').src = './instrument-' + (Object.hasOwn(portraits, print) ? print : 'text') + '.svg'
    const supported = micReady && (voice === 'fish' ? rtc : voice === 'duplex' ? rtc || pcm : pcm)
    const badge = $('#audio-capabilities')
    badge.textContent =
      voice === 'text' ? 'Microphone off' : supported ? 'Audio supported' : 'Audio unavailable'
    badge.dataset.ready = voice === 'text' ? 'off' : String(supported)
    badge.title = supported ? 'Checks browser audio features. You still need microphone access.' : ''
    $('#fish-voice').hidden = !['fish', 'fish_realtime'].includes(voice)
    $('#fish-live-note').hidden = voice !== 'fish_realtime'
    $('#agent').hidden = voice !== 'fish'
    $('#gemini-audio').hidden = !googleVoice(voice)
    $('#gemini-mode').textContent =
      voice === 'duplex'
        ? 'For Duplex, hold until the action starts. Muting blocks new actions. Google bills connected time, even on mute.'
        : 'Press Space to interrupt a reply. Your mic pauses during playback to prevent echo.'
    $('#text-hint').hidden = voice !== 'text'
    const voiceRow = $('#voice-key-row')
    const keys = current()?.keys || {}
    if (voice === 'text') {
      voiceRow.hidden = true
    } else if (['fish', 'fish_realtime'].includes(voice)) {
      voiceRow.hidden = false
      $('#voice-key-hint').textContent = keys.fish
        ? 'Fish Audio key · Available'
        : 'Add a Fish Audio API key before starting a call or setting up a private agent.'
    } else if (googleVoice(voice)) {
      voiceRow.hidden = false
      $('#voice-key-hint').textContent = keys.google
        ? 'Google AI key · Available'
        : 'Add a Google AI API key before starting a Gemini voice call.'
    } else {
      voiceRow.hidden = true
    }
    $('#mic').disabled = voice === 'text'
    $('#mic-options').hidden = voice === 'text'
    $('#mic-check').hidden = voice === 'text'
    if (voice === 'text') resetCheck()
    if (!hint.textContent) hint.textContent = defaultHint()
    $('#pixels').disabled = $('#thumbnails').disabled = !$('#screen').checked
    provider.update(dirty)
  }
  const appearance = (s) => {
    const { omarchy, omarchy_available } = s.appearance || {}
    const theme = $('#theme')
    const offered = theme.querySelector('[value=omarchy]')
    if ((omarchy_available || s.prefs.theme === 'omarchy') && !offered)
      theme.insertAdjacentHTML('beforeend', option('omarchy', 'Omarchy theme'))
    else if (!omarchy_available && offered && theme.value !== 'omarchy' && s.prefs.theme !== 'omarchy') offered.remove()
    const hint = $('#theme-hint')
    hint.hidden = s.prefs.theme !== 'omarchy'
    const followed = omarchy?.colors ? ' Its accent replaces the one below.' : ''
    hint.textContent = !omarchy
      ? 'No readable Omarchy theme was found, so Hover matches the system.'
      : omarchy.low_contrast
        ? `${omarchy.name} is too low contrast for ${omarchy.low_contrast}, so Hover uses its built-in ${omarchy.dark ? 'dark' : 'light'} palette.`
        : `Following ${omarchy.name}. Hover updates when you switch Omarchy themes.${followed}`
  }
  const render = (s = current(), force = false) => {
    if (!s?.prefs) return
    diagnostics.paint()
    $('#answer-health').innerHTML = answerHealth(s.answer_health)
    const source = {
      vault: 'System credential store',
      home: 'Home configuration',
      environment: 'Process environment',
    }
    for (const name in services)
      $('#key-' + name).textContent = s.keys[name] ? source[s.sources?.[name]] || 'Key available' : 'No key'
    $('#bound-key').textContent =
      'Compatible API keys are bound to the saved address ' + s.prefs.compatible_url
    const router = compatibleKey(s, s.prefs.compatible_url, s.prefs.compatible_protocol)
    if (router && !s.keys.compatible)
      $('#key-compatible').textContent = router + ' key · Saved endpoint only'
    if (s.keys.local)
      $('#key-local').textContent = s.local_key_tested
        ? 'Tested this session for ' + s.prefs.local_url
        : (source[s.sources?.local] || 'Key available') + ' · Test it before use'
    const isWindows = s.supports?.platform === 'windows'
    const isMac = s.supports?.platform === 'macos' || !!s.can_reveal
    $('#permissions-intro').textContent = isWindows
      ? 'Desktop control is experimental on Windows. Accessibility and input hooks do not require separate Windows toggles. Microphone access is managed in Windows privacy settings.'
      : 'Desktop control uses Accessibility and Input Monitoring. Hover notices most changes by itself. Images and voice are optional.'
    for (const name in permissionNames) {
      const btn = root.querySelector(`[data-permission="${name}"]`)
      if (isWindows && ['accessibility', 'monitor'].includes(name)) {
        $('#permission-' + name).textContent =
          name === 'monitor' && !s.permissions.monitor
            ? 'Input listener offline. Restart Hover.'
            : 'Managed by Windows'
        if (btn) btn.hidden = true
      } else if (isWindows && name === 'microphone') {
        $('#permission-microphone').textContent = 'Managed in Windows microphone privacy settings'
        if (btn) btn.hidden = false
      } else {
        if (btn) btn.hidden = false
        $('#permission-' + name).textContent = s.permissions[name]
          ? 'Available'
          : name === 'monitor' && s.permissions.monitor_allowed
            ? 'Reconnecting. Quit and reopen Hover, or remove and re-add Hover in Input Monitoring.'
            : name === 'capture' && isMac
              ? 'Off. After you turn it on, quit and reopen Hover.'
              : 'Off'
      }
    }
    $('#capture-restart').hidden = !(askedCapture || s.prefs.pixels) || !isMac || !!s.permissions.capture
    appearance(s)
    // Show stale-TCC recovery whenever Accessibility OR the live input listener is off,
    // including when macOS reports monitor_allowed=true for a stale grant.
    $('#repair-access').hidden =
      !s.can_reveal || (s.permissions.accessibility && s.permissions.monitor)
    $('#repair-source').hidden =
      !!s.can_reveal ||
      s.supports?.platform !== 'macos' ||
      (s.permissions.accessibility && s.permissions.monitor)
    if (!force && dirty) {
      // Refresh the key for the draft endpoint without resetting model discovery.
      provider.updateKey()
      if (version && s.settings_id !== version) {
        // Take over what changed elsewhere, such as the mode or a newly connected
        // model. Only a field that was edited here as well is a conflict.
        const same = (a, b) => JSON.stringify(a) === JSON.stringify(b)
        const draft = values()
        const moved = Object.keys(s.prefs).filter((k) => formField(k) && !same(s.prefs[k], baseline[k]))
        const conflict = moved.some((k) => !same(draft[k], baseline[k]) && !same(draft[k], s.prefs[k]))
        if (!conflict) {
          for (const k of moved) fill(k, s.prefs[k])
          version = s.settings_id
          baseline = s.prefs
          if (!edited().length) return render(s, true)
          change()
        }
        $('#save-hint').textContent = conflict
          ? 'Settings changed. Discard this draft to reload.'
          : 'Unsaved changes'
      }
      return
    }
    version = s.settings_id
    baseline = s.prefs
    for (const [k, v] of Object.entries(s.prefs)) fill(k, v)
    dirty = false
    $('#discard-settings').hidden = true
    $('#save-hint').textContent = 'Changes apply when you save.'
    change()
  }
  function fill(k, v) {
    const el = formField(k)
    if (!el) return
    if (el.type === 'checkbox') el.checked = v
    else {
      if (el.tagName === 'SELECT' && v && !Array.from(el.options).some((o) => o.value === v))
        el.insertAdjacentHTML(
          'beforeend',
          option(
            v,
            k.endsWith('_profile') || ['gemini_locale', 'gemini_voice', 'duplex_voice'].includes(k)
              ? v
              : 'Previously selected',
          ),
        )
      el.value = v
    }
  }
  function formField(key) {
    const el = $('#' + (key === 'vessel' ? 'planner' : key === 'workspace' ? 'allow-workspace' : key))
    return el && root.contains(el) ? el : null
  }
  // The names of the fields whose draft differs from the saved settings.
  function edited() {
    const saved = current().prefs
    const draft = values()
    return Object.keys(saved).filter((k) => JSON.stringify(draft[k]) !== JSON.stringify(saved[k]))
  }
  function values() {
    const next = { ...current().prefs }
    for (const key in current().prefs) {
      const el = formField(key)
      if (el)
        next[key] =
          el.type === 'checkbox' ? el.checked : el.type === 'number' ? el.valueAsNumber : el.value.trim()
    }
    if (!next.screen) {
      next.pixels = false
      next.thumbnails = false
    }
    return next
  }
  async function commit(onboarded = true) {
    resetCheck()
    if (!$('#preferences').reportValidity()) throw Error('Please check your settings.')
    const v = values()
    if (v.timezone && v.timezone !== 'local') {
      try {
        new Intl.DateTimeFormat([], { timeZone: v.timezone })
      } catch {
        throw Error('Enter a valid time zone or use local.')
      }
    } else v.timezone = 'local'
    $('#preferences').inert = true
    try {
      await save({ ...v, onboarded: onboarded || v.onboarded }, version)
      render(current(), true)
    } finally {
      $('#preferences').inert = false
    }
    if (!v.workspace) $('#login-workspace').hidden = $('#gws-note').hidden = true
    probe().catch((e) => notify(e, true))
  }
  async function probe() {
    render()
    const id = ++generation
    await Promise.allSettled([
      send('auth_status', { draft: values() })
        .then((v) => {
          if (generation !== id) return
          provider.health(v)
          const enabled = current().prefs.workspace
          $('#gws-status').textContent = !v.gws
            ? 'Install the Workspace CLI to sign in.'
            : !enabled
              ? 'Workspace installed. Enable and save to check sign-in.'
              : (v.workspace_signed_in ? 'Signed in to Workspace. ' : 'Sign in with the Workspace CLI. ') +
                (v.drafts ? 'Draft helper installed.' : 'Draft helper missing.')
          $('#gws-note').hidden = $('#login-workspace').hidden = !enabled || !v.gws || v.workspace_signed_in
        })
        .catch((error) => {
          if (id === generation) notify(error, true)
        }),
      phone.sync().catch((error) => notify(error, true)),
      bridge.sync().catch((error) => notify(error, true)),
      refreshMics(),
    ])
  }
  let micRequest = 0
  async function refreshMics() {
    const id = ++micRequest
    const devices = await navigator.mediaDevices?.enumerateDevices()
    if (!devices || id !== micRequest) return
    const prev = $('#mic').value
    $('#mic').innerHTML =
      option('', 'System default') +
      devices
        .filter((x) => x.kind === 'audioinput' && x.deviceId)
        .map((x, i) => option(x.deviceId, x.label || 'Input ' + (i + 1)))
        .join('')
    if (prev && !Array.from($('#mic').options).some((o) => o.value === prev))
      $('#mic').insertAdjacentHTML('beforeend', option(prev, 'Saved input'))
    $('#mic').value = prev
  }
  navigator.mediaDevices?.addEventListener?.('devicechange', () => void refreshMics().catch(() => {}))
  // Keep a pasted key in its field until it is stored. A busy call, a refused
  // credential prompt or a stopped server would otherwise lose it.
  function credentialForm(submit, remove) {
    const dialog = $('#dialog')
    const form = $('#credential')
    const input = form.querySelector('input')
    const status = form.querySelector('[role=status]')
    const run = async (task, waiting) => {
      const actions = [form.querySelector('.primary'), $('#remove-key')]
      for (const b of actions) b.disabled = true
      input.readOnly = true
      status.textContent = waiting
      try {
        const done = await task()
        await refresh()
        if (form.isConnected) dialog.close()
        notify(done)
      } catch (error) {
        if (!form.isConnected) return notify(error, true)
        status.textContent = String(error?.message || error)
        for (const b of actions) b.disabled = false
        input.readOnly = false
        input.focus()
      }
    }
    form.onsubmit = (e) => {
      e.preventDefault()
      if (!input.readOnly) void run(() => submit(input.value.trim()), 'Checking…')
    }
    $('#remove-key').onclick = () => void run(remove, 'Removing…')
    $('#cancel-key').onclick = () => dialog.close()
    dialog.onclose = () => {
      input.value = ''
      dialog.replaceChildren()
    }
    dialog.showModal()
  }
  function editLocalKey() {
    if (
      $('#local_url').value.trim() !== current().prefs.local_url ||
      $('#local_protocol').value !== current().prefs.local_protocol
    ) {
      notify('Save the local address before testing its key.', true)
      return
    }
    const expected = current().settings_id
    const dialog = $('#dialog')
    dialog.innerHTML = `<form id="credential"><h2>Local server key</h2><p class="hint">Test key sends the key to ${safe(current().prefs.local_url)} with redirects off. Only test a server you trust. Leave empty to use the saved or environment key. Test again after restarting Hover.</p><input type="password" autocomplete="off" maxlength="2048" placeholder="Paste key" aria-label="Local server key"><p class="dialog-detail" role="status"></p><div class="button-row"><button class="quiet danger" type="button" id="remove-key">Remove key</button><button type="button" class="soft push" id="cancel-key">Cancel</button><button class="primary">Test key</button></div></form>`
    const update = (action, value = '') => send('local_key', { action, value, expected })
    credentialForm(
      (value) => update('test', value).then(() => 'Key tested for this session'),
      () => update('forget').then(() => 'Local key disabled. Environment files are unchanged.'),
    )
  }
  function editKey(name) {
    if (name === 'local') return editLocalKey()
    if (
      name === 'compatible' &&
      ($('#compatible_url').value.trim() !== current().prefs.compatible_url ||
        $('#compatible_protocol').value !== current().prefs.compatible_protocol)
    ) {
      notify('Save the endpoint before managing its key.', true)
      return
    }
    const expected = current().settings_id
    const dialog = $('#dialog')
    dialog.innerHTML = `<form id="credential"><h2>${services[name]} key</h2><p class="hint">Use a separate key for each service. Your existing key stays hidden.</p>${name === 'compatible' ? '<p class="hint">For ' + safe(current().prefs.compatible_url) + '</p>' : ''}<input type="password" required autocomplete="off" maxlength="2048" placeholder="Paste key" aria-label="New API key"><p class="dialog-detail" role="status"></p><div class="button-row"><button class="quiet danger" type="button" id="remove-key">Remove saved key</button><button type="button" class="soft push" id="cancel-key">Cancel</button><button class="primary">Save key</button></div></form>`
    const update = (value) => send('key', { name, value, expected })
    credentialForm(
      (value) => update(value).then((saved) => saved?.notice || 'Key saved'),
      () => update('').then(() => 'Saved override removed'),
    )
  }
  function changed() {
    dirty = true
    change()
    $('#discard-settings').hidden = false
    $('#save-hint').textContent = 'Unsaved changes'
  }
  $('#preferences').oninput = (e) => {
    // Bridge permissions are session controls. The YOLO opt-in is a saved preference.
    if (e.target.closest('#client-access') && e.target.id !== 'client_yolo') return
    if (['mic', 'direct_mic', 'voice'].includes(e.target.id)) resetCheck()
    provider.input(e.target)
    changed()
  }
  $('#preferences').onsubmit = (e) => {
    e.preventDefault()
    protect(e.submitter, async () => {
      await commit()
      notify('Settings saved')
    })
  }
  root.onclick = (e) => {
    const el = e.target.closest('button')
    if (!el) return
    if (el === checkButton) return
    if (check.test) check.stop()
    const { panel: name, login, key, permission, action } = el.dataset
    if (name) return panel(name)
    if (action === 'check-hover' && e.isTrusted) {
      library.stop()
      return protect(el, diagnostics.open)
    }
    if (action === 'licenses')
      return protect(el, async () => {
        const { files } = await import('ui:licenses')
        const dialog = $('#dialog')
        if (dialog.open || !el.isConnected || root.hidden) return
        dialog.innerHTML = `<form method="dialog"><div class="panel-head"><h2>Interface licenses</h2><button class="soft" autofocus>Done</button></div><div class="license-list">${files.map((file) => `<details><summary>${safe(file.name)} <small>${safe(file.version)}</small></summary><pre>${safe(file.terms)}</pre></details>`).join('')}</div></form>`
        dialog.onclose = () => dialog.replaceChildren()
        dialog.showModal()
      })
    if (action === 'browse-voices') return protect(el, library.show)
    if (
      login ||
      el.matches('[data-auth],[data-use],[data-guide],[data-preset],[data-add-account]') ||
      ['models', 'probe'].includes(action)
    ) {
      e.preventDefault()
      return protect(el, () => provider.action(el))
    }
    if (key) return editKey(key)
    if (!login && !permission && !action) return
    e.preventDefault()
    protect(el, async () => {
      if (action === 'reset-compatible') {
        const saved = current().prefs
        for (const key of Object.keys(saved)) {
          if (key.startsWith('compatible_')) fill(key, saved[key])
        }
        if (edited().length) changed()
        else render(current(), true)
        $('#local_url').focus()
        return
      }
      if (action === 'discard') {
        render(current(), true)
        provider.update(true)
        await probe()
        notify('Saved settings restored')
      }
      if (action === 'reveal-app' && e.isTrusted) await send('reveal_app')
      if (permission) {
        await send('permission', { kind: permission })
        if (permission === 'capture') {
          askedCapture = true
          render()
        }
      }
      if (action === 'refresh') {
        await send('reload_keys', { expected: current().settings_id })
        await refresh()
        await probe()
        notify('Connection status updated')
      }
      if (action === 'setup-agent' || action === 'verify-agent') {
        if (action === 'setup-agent') {
          await commit()
          await send('agent_setup')
          await refresh()
          render(current(), true)
        }
        const check = await send('agent_verify', { agent_id: $('#agent_id').value.trim() })
        if (
          !check.duplex ||
          !check.live ||
          !check.private ||
          check.recording !== false ||
          !check.clients ||
          check.tools !== 6
        )
          throw Error('Check agent privacy, recording, tools and live status before starting.')
        notify('Private agent ready · Six tools · Recording off')
      }
      if (['link', 'config', 'reveal'].includes(action)) return bridge.action(action)
      if (action === 'quit') await send('quit')
    })
  }
  return { render, probe, panel, checkHover: diagnostics.open, stopPreview: () => { diagnostics.stop(); check.stop(); library.stop(); phone.conceal() }, dirty: () => dirty }
}
