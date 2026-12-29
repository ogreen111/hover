import { $, all, icon, option, select, sw, safe, providers, codexPresets, voices, fireIcon } from './layout.js'

const router = 'https://openrouter.ai/api/v1'
const trustedRouter = 'https://api.trustedrouter.com/v1'

// This label is informational. Rust binds the credential to the normalized API base.
function compatibleBase(url, protocol) {
  if (!url || /[\\@?#\s\p{Cc}]/u.test(url) || new TextEncoder().encode(url).length > 1024)
    return ''
  let endpoint
  try {
    endpoint = new URL(url)
  } catch {
    return ''
  }
  if (endpoint.protocol !== 'https:') return ''
  // Match settings::api_base, including pasted operation URLs and the default /v1 path.
  const path = endpoint.pathname.replace(/\/+$/, '').replace(/\/(chat\/completions|responses|messages|models|api\/chat|api\/tags)$/, '')
  if (protocol === 'ollama') return endpoint.origin + path.replace(/\/(v1|api)$/, '')
  return endpoint.origin + (path || '/v1')
}

export function compatibleKey(state, url, protocol) {
  const base = compatibleBase(url, protocol)
  if (!base) return ''
  if (state.keys.compatible && base === compatibleBase(state.prefs.compatible_url, state.prefs.compatible_protocol))
    return 'Compatible API'
  if (base === router && state.router_key) return 'OpenRouter'
  if (base === trustedRouter && state.trustedrouter_key) return 'TrustedRouter'
  return ''
}

const protocols = {
  chat: 'Chat Completions',
  responses: 'OpenAI Responses',
  messages: 'Anthropic Messages',
  ollama: 'Ollama native',
}
const providerNames = { codex: 'ChatGPT', claude: 'Claude', gws: 'Google' }
const descriptions = {
  gemini: 'Google AI credits · Shares a key with Decision 2 and Gemini Live.',
  carbon: 'Google AI credits · Shares a key with Decision 2 and Gemini Live.',
  helium: 'Google AI credits · Shares a key with Decision 2 and Gemini Live.',
  codex: 'Uses your ChatGPT subscription through Codex CLI.',
  claude: 'Uses your selected account through Claude Code.',
  openai: 'Uses the Responses API with storage disabled.',
  anthropic: 'Uses the Messages API with your Anthropic key.',
  local: 'Use Ollama, LM Studio, a CLI proxy or another OpenAI-style server on this computer. Add a key in API keys if the server asks for one.',
  compatible: 'This HTTPS endpoint receives your requests. Its key is tied to the saved API base.',
}
const accounts = ['codex', 'claude']
const statusLabels = {
  signed_out: 'Sign in to connect',
  subscription: 'Signed in',
  token: 'OAuth token detected',
  missing: 'CLI not installed',
  api_key: 'CLI uses API billing',
  other: 'Different authentication method',
  unavailable: 'Could not verify sign-in',
}
const model = (name, hint) =>
  `<label class="model-field">Model ID<input id="${name}_model" spellcheck="false" autocomplete="off" maxlength="180" placeholder="${hint}"></label>`
function endpoint(name) {
  const local = name === 'local'
  return `<div id="${name === 'local' ? 'local' : 'remote'}-setup" class="server-setup" data-config="${name}" hidden>
    <div class="field-grid"><label>${local ? 'Loopback API address' : 'HTTPS API address'}<input id="${name}_url" spellcheck="false" autocomplete="off" maxlength="1024"></label>
    <label>Protocol${select(name + '_protocol', protocols, 'API protocol')}</label></div>
    <div class="field-grid">${model(name, 'Enter a model ID')}<div class="server-actions">${local ? `<button type="button" class="quiet" data-preset="ollama">Ollama</button><button type="button" class="quiet" data-preset="studio">LM Studio</button><button type="button" class="quiet" data-preset="cliproxy" title="Reuse CLI sign-ins through a local proxy">CLI proxy</button>` : `<button type="button" class="quiet" data-preset="router">OpenRouter</button><button type="button" class="quiet" data-preset="trustedrouter">TrustedRouter</button><button type="button" class="quiet" data-panel="keys" data-jump>API keys</button>`}</div></div>
    ${sw(name + '_json', 'Request JSON mode', 'Turn off for servers that only accept plain prompts. Actions still require valid JSON.')}
  </div>`
}
// Distinct local linework lets people recognize their account without loading a remote image.
function emblem(name) {
  const petal = name === 'codex'
  const ink = petal ? '#a4dfce' : '#f3b594'
  const amount = petal ? 8 : 16
  const shape = petal
    ? '<ellipse cx="0" cy="-5.2" rx="5.2" ry="10.1" stroke-width="1.08"/>'
    : '<path d="M-.95 -3.1L-1.55 -14Q0 -17 1.4 -14L.92 -3.1Z" stroke="none" fill="currentColor"/>'
  return `<svg aria-hidden="true" class="account-symbol" viewBox="-19 -19 38 38" color="${ink}" fill="none" stroke="currentColor">${Array.from({ length: amount }, (_, i) => `<g transform="rotate(${(360 * i) / amount})">${shape}</g>`).join('')}</svg>`
}
function account(name) {
  const title = providerNames[name]
  return `<div class="account" data-account="${name}">
    <div class="account-name">${emblem(name)}<strong>${title} <span>${name === 'codex' ? 'Codex CLI' : 'CLI'}</span></strong><small id="${name}-auth" role="status">Checking local sign-in</small></div>
    <div class="account-controls">
      ${select(name + '_profile', { '': 'CLI default' }, title + ' account')}
      <button class="icon-button" data-add-account="${name}" title="Add ${title} account" aria-label="Add ${title} account" type="button">${icon('plus')}</button>
      <button class="soft" type="button" data-login="${name}">Sign in with ${title} ${icon('arrow-square-out')}</button>
      <button class="soft" type="button" data-guide="${name}" hidden>Install CLI ${icon('arrow-square-out')}</button>
      <button class="soft" type="button" data-use="${name}" hidden>Use ${title}</button>
    </div>
  </div>`
}
export const pendingLogin =
  () => `<section class="group login-stage" id="login-stage" hidden aria-live="polite">
    <div class="button-row"><strong id="login-title"></strong><button type="button" class="soft push" data-auth="reopen" hidden>Reopen browser ${icon('arrow-square-out')}</button><button type="button" class="soft" data-auth="cancel">Cancel sign-in</button></div>
    <p class="hint">Finish in your browser. The provider CLI keeps your sign-in on this computer.</p>
    <details id="one-time" hidden><summary>Browser gave you a one-time code?</summary>
      <div class="button-row"><input type="password" spellcheck="false" id="sign-in-code" aria-label="One-time sign-in code" autocomplete="off" placeholder="Paste code" maxlength="4096"><button type="button" class="soft" data-auth="code">Continue</button></div>
    </details>
  </section>`
const answerRoutes = {
  off: 'Off · Use selected model',
  subscription: 'Subscription first',
  retry: 'Retry Gemini once',
  helium: 'Use Gemini Helium',
  rescue: 'Helium with local recovery',
  local_fallback: 'Gemini with local fallback',
  local: 'Local answers only',
}
const routeDetails = {
  off: 'The selected model answers directly.',
  subscription: 'Select and save to opt in. With Codex selected, Hover tries Codex, then Claude Code, then the configured local server. With Claude selected, it tries Claude Code, then Codex, then local. Other execution models are unchanged. Each CLI requires a subscription sign-in. API keys and tokens do not qualify. This fallback uses no paid API routes, but your plan may charge for extra usage. A missing or unavailable CLI or a usage limit can cause Hover to skip that subscription for 60 seconds. Local servers may forward requests.',
  retry: 'Native Gemini text requests retry once on a temporary error. Other models are unchanged.',
  helium: 'With Codex selected, Google receives the question first through Gemini Helium. On a temporary error, Codex gets the same question. Without a Google key, Hover uses Codex directly. Neon and Carbon fall back to Helium on temporary errors. Helium retries once. Other models are unchanged.',
  rescue: 'Neon or Carbon runs first, followed by Helium and then the configured local server. Helium alone falls back to local. With Codex selected, Hover tries Gemini Helium, then local, then Codex. Without a Google key, Codex runs directly. A refused local connection also allows fallback to Codex. Other models are unchanged. Local servers may forward requests. This route skips Gemini models for 60 seconds after a temporary answer failure. Test bypasses the pause and clears it on success.',
  local_fallback: 'If Neon, Carbon or Helium has a temporary error, the configured local server gets the same question once. Check that it runs locally and does not forward requests. Other models are unchanged.',
  local: 'Only the configured local server (for example, Ollama) produces the final answer. There is no cloud fallback. Check that the server does not forward requests. Decision and voice may still send data to cloud services.',
}

export function answerHealth(rows = []) {
  if (!rows.length) return '<p class="hint">No answers or model tests yet this session.</p>'
  return rows.map(({ model, status, kind, latency_ms, age_secs, attempts, failures, cooldown_secs }) =>
    `<div class="provider-line"><span><strong>${safe(model)} · ${safe(status)}</strong>
      <small>${safe(kind)} · ${safe(latency_ms)} ms · ${safe(age_secs)} s ago · Attempts ${safe(attempts)} · Failures ${safe(failures)}</small>
      ${cooldown_secs > 0 ? `<small>If enabled, ${model === 'Codex' || model === 'Claude' ? answerRoutes.subscription : answerRoutes.rescue} skips this model for ${safe(cooldown_secs)} s</small>` : ''}</span></div>`,
  ).join('')
}

export const providerForm = () => `<div class="group planner-settings">
  <div class="panel-head"><h2>Execution model</h2><span class="plan-kind" id="planner-billing"></span></div>
  <p class="hint">Runs multi-step tasks and answers questions. Simple commands run directly. Web research uses Firecrawl. Grok searches run in your browser.</p>
  <div class="button-row planner-controls"><div class="plan-choice"><span id="plan-symbol"></span>${select('planner', providers, 'Select an execution model')}</div>
    <button type="button" data-action="probe" class="soft" title="Test connection" aria-label="Test connection">${icon('pulse')} Test</button>
  </div>
  <div class="planner-info"><p class="hint" id="planner-hint"></p><button class="quiet" type="button" data-panel="keys" data-jump id="planner-key">API keys ${icon('arrow-right')}</button></div>
  <p class="hint" id="model-capability-hint" hidden></p>
  <div class="test-report" id="probe-result" role="status" hidden></div>
  <div id="compatible-edits" class="planner-info" hidden>
    <p class="hint">Local tests skip unsaved Compatible API edits. Saving checks both addresses.</p>
    <button type="button" class="quiet" data-action="reset-compatible">Undo Compatible API edits</button>
  </div>
  <div class="planner-model">
  ${endpoint('local') + endpoint('compatible')}
  <div class="model-config" data-config="codex" hidden>
    <label>Codex model and speed${select('codex_preset', codexPresets, 'Codex model and speed')}</label>
    ${model('codex', 'CLI default')}
    <p class="hint" id="speed-hint" hidden>Fast and Ultrafast use more of your ChatGPT allowance. Availability depends on the signed-in account.</p>
  </div>
  ${['claude', 'openai', 'anthropic'].map((name) => `<div class="model-config" data-config="${name}" hidden>${model(name, accounts.includes(name) ? 'CLI default' : 'Enter model ID')}</div>`).join('')}
  <button type="button" data-action="models" class="quiet" hidden>${icon('list')} List models</button>
  </div>
  <div id="model-list" hidden><label>Available models${select('discovered-models', {}, 'Available models')}</label></div>
  <div class="connection-path" role="group" aria-label="Services for this configuration">
    <span>${icon('crosshair')}<span id="target-info"></span></span>
    <button type="button" class="quiet" data-panel="voice" data-jump>${icon('waveform')}<span id="voice-info"></span></button>
    <button type="button" class="quiet" data-panel="keys" data-jump>${fireIcon}<span id="research-info"></span></button>
  </div>
</div>
<div class="group subscriptions">
  <div class="panel-head"><h2>Subscriptions</h2>${icon('fingerprint')}</div>
  <div id="account-rows">${accounts.map(account).join('')}</div>
  <p class="hint account-tip">Add a profile to keep work and personal sign-ins separate.</p>
  <div id="token-source" hidden>${sw('claude_use_token', 'Use Claude OAuth token', 'Use the token in your home configuration instead of the selected CLI profile.')}</div>
  <p id="subscriptions-off" class="hint" hidden>Cloud accounts are paused. Turn off Device only and save to reconnect.</p>
</div>
<div class="group privacy-control">
  <h2>Connection policy</h2>
  ${sw('local_only', 'Device only', 'Use a local model, text input and local memory. Blocks cloud requests from the app. Check that your model server also runs locally.')}
  ${sw('reflex', 'Gemini Decision 2', 'Choose the next action as the task progresses. Uses your Google API key during active tasks.')}
  <div class="field-grid" id="budget-line"><label>Daily Decision budget in USD<input id="budget" type="number" step="0.001" min="0" max="10000"></label><p class="hint">Estimated at $0.10 per million input tokens. The counter resets at midnight UTC.</p></div>
</div>
<div class="group">
  <label>Answer routing${select('answer_route', answerRoutes, 'Answer routing')}</label>
  <p class="hint" id="route-detail" role="status"></p>
  <p class="hint" id="route-scope">Only for standalone plain text answers without prior conversation, screen context, tools or code. Voice and Decision are separate. Answer routing never retries actions. Subscription first and Helium with local recovery allow up to three distinct attempts per question, including up to two cloud attempts. Other routes make at most two attempts. Each attempt may be billed. No free tier is guaranteed. Gemini recovery from HTTP errors requires 429, 500, 502, 503 or 504 without Retry-After. Timeouts stop the request.</p>
</div>
<div class="group">
  <h2>Answer health</h2>
  <p class="hint">Latest standalone answer or connection test by provider this session. Refresh updates these figures without testing models.</p>
  <div id="answer-health" aria-live="polite"></div>
</div>`

export function providerPanel({ current, send, notify, values, changed, probe, protect, commit, edited }) {
  const route = $('#answer_route')
  route.setAttribute('aria-describedby', 'route-detail route-scope')
  let waiting = null,
    request = 0,
    lastHealth = null,
    expiry = null
  const writeStatus = (text, tone = 'neutral') => {
    const el = $('#probe-result')
    el.hidden = !text
    el.dataset.tone = tone
    el.textContent = text
  }
  function accountStatus(health) {
    lastHealth = health
    const blocked = health?.offline || $('#local_only').checked || current()?.prefs.local_only
    $('#account-rows').hidden = !!blocked
    $('#token-source').hidden = !!blocked || !(current()?.claude_token || $('#claude_use_token').checked)
    $('#subscriptions-off').hidden = !blocked
    $('.account-tip').hidden = !!blocked
    for (const name of accounts) {
      const status = health?.accounts?.[name]
      const state = status?.state
      const ready = ['subscription', 'token'].includes(state)
      const token = name === 'claude' && $('#claude_use_token').checked
      const box = $('[data-account="' + name + '"]')
      const value = $('#' + name + '_profile')
      const known = new Set(['', ...(health?.profiles?.[name] || []), value.value])
      const old = value.value
      value.innerHTML = [...known].map((p) => option(p, p || 'CLI default')).join('')
      value.value = old
      value.disabled = token
      box.querySelector('[data-add-account]').disabled = token
      box.dataset.ready = ready ? 'true' : 'false'
      $('#' + name + '-auth').textContent = [
        state ? statusLabels[state] || 'Check sign-in' : 'Checking local sign-in',
        status?.plan,
      ]
        .filter(Boolean)
        .join(' · ')
      box.querySelector('[data-login]').hidden = ready || state === 'missing' || token
      box.querySelector('[data-guide]').hidden = state !== 'missing'
      const use = box.querySelector('[data-use]')
      use.hidden = !ready
      const picked = $('#planner').value === name
      use.textContent = !picked
        ? 'Use ' + providerNames[name]
        : current()?.prefs.vessel === name ? 'Selected' : 'Save to use'
      use.disabled = picked
    }
  }
  function updateKey() {
    const chosen = $('#planner').value
    const { keys } = current()
    $('#planner-key').hidden = !['gemini', 'carbon', 'helium', 'openai', 'anthropic', 'local', 'compatible'].includes(chosen)
    const keyName = { gemini: 'google', carbon: 'google', helium: 'google', openai: 'openai', anthropic: 'anthropic', local: 'local', compatible: 'compatible' }[chosen]
    if (keyName && !$('#planner-key').hidden) {
      const hasKey = keyName === 'compatible'
        ? compatibleKey(current(), $('#compatible_url').value, $('#compatible_protocol').value)
        : keys[keyName]
      $('#planner-key').innerHTML =
        (keyName === 'local'
          ? hasKey ? 'Local key · Saved ' : 'Local key (optional) '
          : hasKey ? 'API key · Available ' : 'Add API key ') + icon('arrow-right')
    }
  }
  const update = (invalidate = false) => {
    const { prefs, keys } = current() || {}
    if (!prefs) return
    const chosen = $('#planner').value
    const family = { openai: 'codex', anthropic: 'claude', carbon: 'gemini', helium: 'gemini' }[chosen] || chosen
    $('#plan-symbol').innerHTML = accounts.includes(family)
      ? emblem(family)
      : icon({ gemini: 'compass', local: 'monitor', compatible: 'plugs-connected' }[family] || 'stack-simple')
    $('.planner-settings').dataset.family = family
    for (const node of all('[data-config]')) node.hidden = node.dataset.config !== chosen
    $('#compatible-edits').hidden =
      chosen !== 'local' || !edited().some((key) => key.startsWith('compatible_'))
    const locked = $('#local_only').checked
    for (const id of ['planner', 'reflex', 'embedding', 'allow-workspace', 'voice'])
      $('#' + id).disabled = locked
    route.disabled = locked
    $('#route-detail').textContent = locked
      ? 'Device only overrides answer routing. Your selection is paused.'
      : routeDetails[route.value]
    const target = $('#reflex').checked && keys.google
    $('#target-info').textContent = target ? 'Decision 2' : 'Model targeting'
    $('#voice-info').textContent = voices[$('#voice').value]
    $('#research-info').textContent = locked ? 'Cloud off' : keys.firecrawl ? 'Firecrawl' : 'Connect research'
    $('#budget-line').hidden = !$('#reflex').checked
    $('#planner-hint').textContent = descriptions[chosen]
    $('#planner-billing').textContent = accounts.includes(chosen)
      ? 'CLI account'
      : chosen === 'local'
        ? 'Loopback'
        : chosen === 'compatible'
          ? 'Custom endpoint'
          : 'API billing'
    updateKey()
    const capHint = $('#model-capability-hint')
    if (chosen === 'local') {
      capHint.hidden = false
      capHint.textContent =
        'Click List models to select an installed model. Desktop planning works best with 7B+ instruction models; tiny models like qwen3:0.6b can test chat but struggle with multi-step clicks.'
    } else if (chosen === 'compatible') {
      capHint.hidden = false
      capHint.textContent =
        'Choose a model that supports structured JSON replies (and image inputs if Include window images is enabled).'
    } else {
      capHint.hidden = true
      capHint.textContent = ''
    }
    const fast = chosen === 'codex' && $('#codex_preset').value !== 'standard'
    $('#codex_model').closest('label').hidden = fast
    $('#speed-hint').hidden = !fast
    $('[data-action="models"]').hidden =
      fast || !['local', 'compatible', 'openai', 'anthropic', 'codex'].includes(chosen)
    for (const name of ['local', 'compatible'])
      $('#' + name + '_json').closest('label').hidden = $('#' + name + '_protocol').value === 'messages'
    if (invalidate) {
      request++
      $('#model-list').hidden = true
      writeStatus('')
    }
    accountStatus(lastHealth)
  }
  async function check(list) {
    const draft = values()
    const req = ++request
    const name = providers[draft.vessel]
    writeStatus(list ? 'Looking up models…' : 'Waiting for ' + name + '…')
    try {
      const data = await send(list ? 'list_models' : 'test_provider', { draft })
      if (req !== request) return
      if (list) {
        const options = data.models || []
        $('#discovered-models').innerHTML =
          option('', 'Choose a model') + options.map((v) => option(v, v)).join('')
        $('#model-list').hidden = false
        $('#discovered-models').focus()
        writeStatus(options.length + ' available · Choose a model below.', 'good')
      } else {
        writeStatus(name + ' replied in ' + Number(data.ms).toLocaleString() + ' ms.', 'good')
      }
    } catch (e) {
      if (req === request) writeStatus(String(e), 'bad')
    }
  }
  function addProfile(name) {
    const d = $('#dialog')
    d.innerHTML = `<form id="profile-form"><h2>Add ${providerNames[name]} account</h2><p class="hint">Choose a label for this sign-in. Your default CLI stays separate. Use up to 24 lowercase letters, numbers, hyphens or underscores.</p>
      <label>Profile label<input id="profile-slug" maxlength="24" autocomplete="off" placeholder="work" required pattern="[a-z0-9_\\-]{1,24}"></label>
      <div class="button-row"><button type="button" class="quiet push" id="cancel-profile">Cancel</button><button class="primary">Add profile</button></div></form>`
    $('#cancel-profile').onclick = () => d.close()
    $('#profile-form').onsubmit = (e) => {
      e.preventDefault()
      const nameField = $('#profile-slug')
      const slug = nameField.value.trim()
      if (!/^[a-z0-9_-]{1,24}$/.test(slug)) return
      const target = $('#' + name + '_profile')
      if (!Array.from(target.options).some((o) => o.value === slug))
        target.insertAdjacentHTML('beforeend', option(slug, slug))
      target.value = slug
      d.close()
      target.dispatchEvent(new Event('input', { bubbles: true }))
    }
    d.onclose = () => d.replaceChildren()
    d.showModal()
    $('#profile-slug').focus()
  }
  function showLogin(pending) {
    waiting = pending
    $('#login-stage').hidden = !pending
    $('#preferences').inert = !!pending
    $('[data-action="refresh"]').disabled = !!pending
    if (!pending) {
      $('#sign-in-code').value = ''
      $('#one-time').open = false
      clearTimeout(expiry)
      return
    }
    $('#login-title').textContent = 'Continue with ' + providerNames[pending.name]
    $('#one-time').hidden = pending.name !== 'claude'
    $('[data-auth="reopen"]').hidden = !pending.can_reopen
    $('#scroll').scrollTop = 0
  }
  async function pollLogin(id, resumed) {
    if (waiting?.id !== id) return
    let v
    try {
      v = await send('login_state')
    } catch {
      v = null
    }
    if (waiting?.id !== id) return
    if (v?.id === id) {
      $('[data-auth="reopen"]').hidden = !v.can_reopen
      expiry = setTimeout(() => pollLogin(id, resumed), 950)
    } else if (resumed) {
      showLogin(null)
      await probe()
    }
  }
  // Saving is part of the choice, unless the form holds other unsaved work.
  const onlyAccount = (name) => edited().every((key) => ['vessel', name + '_profile'].includes(key))
  async function signedIn(name, notice) {
    // The backend already switched to this account because the old model could not run.
    if (notice) return notify(notice)
    if (name === 'gws') return notify(providerNames[name] + ' sign-in verified')
    if (current().prefs.vessel !== name)
      return notify(`Signed in. Choose Use ${providerNames[name]} to run tasks with it.`)
    if (!edited().includes(name + '_profile')) return notify(providerNames[name] + ' sign-in verified')
    if (!onlyAccount(name)) return notify('Signed in. Save settings to use this account.')
    await commit(false)
    notify(`Signed in. ${providerNames[name]} runs your tasks with this account.`)
  }
  async function start(name) {
    if (waiting) return
    $('#notice').hidden = true
    const id = crypto.randomUUID()
    showLogin({ id, name })
    expiry = setTimeout(() => pollLogin(id, false), 650)
    let result
    try {
      result = await send('login', { id, name, draft: values() })
    } finally {
      showLogin(null)
      await probe()
    }
    await signedIn(name, result?.notice)
  }
  function health(v) {
    accountStatus(v)
    if (v?.login && !waiting) {
      showLogin(v.login)
      pollLogin(v.login.id, true)
    }
  }
  async function action(el) {
    const { auth, login, preset, guide, use, addAccount, action } = el.dataset
    if (action === 'probe' || action === 'models') return check(action === 'models')
    if (guide) return send('setup_guide', { name: guide })
    if (login) return start(login)
    if (auth && waiting) {
      const code = $('#sign-in-code').value.trim()
      $('#sign-in-code').value = ''
      await send('login_control', { id: waiting.id, action: auth, ...(auth === 'code' ? { code } : {}) })
      if (auth === 'code') $('#one-time').open = false
      return
    }
    if (addAccount) return addProfile(addAccount)
    if (use) {
      const save = onlyAccount(use)
      $('#planner').value = use
      changed()
      $('#scroll').scrollTop = 0
      if (save) {
        await commit(false)
        notify(`${providerNames[use]} now runs your tasks`)
      } else notify('Save settings to use ' + providerNames[use] + ' with your other changes.')
    }
    if (preset) {
      const target = preset === 'router' || preset === 'trustedrouter' ? 'compatible' : 'local'
      const [url, protocol] = {
        ollama: ['http://127.0.0.1:11434', 'ollama'],
        studio: ['http://127.0.0.1:1234/v1', 'chat'],
        cliproxy: ['http://127.0.0.1:8317/v1', 'chat'],
        router: [router, 'chat'],
        trustedrouter: [trustedRouter, 'chat'],
      }[preset]
      $('#' + target + '_url').value = url
      $('#' + target + '_protocol').value = protocol
      changed()
      if (preset === 'ollama' || preset === 'studio') {
        writeStatus('Preset applied. Click List models to choose an installed model, then Test and Save.')
      }
    }
  }
  function input(el) {
    if (el.id === 'local_only' && el.checked) {
      $('#planner').value = 'local'
      $('#voice').value = 'text'
      for (const k of ['reflex', 'embedding', 'allow-workspace']) $('#' + k).checked = false
    }
    if (el.id === 'discovered-models' && el.value) {
      $('#' + $('#planner').value + '_model').value = el.value
    }
    if (['claude_profile', 'codex_profile', 'claude_use_token', 'local_only'].includes(el.id)) {
      lastHealth = null
      queueMicrotask(() => protect(null, probe))
    }
  }
  return { health, update, updateKey, input, action }
}
