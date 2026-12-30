import { desktopHint } from './access.js'
import { voiceLine, voiceToolName, reviseSpeech, finishSpeech } from './voice-receipts.js'
import { tables } from './research.js'
import {
  $,
  all,
  icon,
  safe,
  empty,
  modeName,
  executionChoice,
  executionPrefs,
  clockNames,
  tabs,
  button,
  routeNote,
  modelUse,
  fireIcon,
} from './layout.js'
import { coding } from './coding.js'
import { studio } from './studio.js'
import { connections } from './connections.js'
import { renderMarkdown } from './markdown.js'

const pct = (v) => Math.round((v || 0) * 100) + '%'
const ms = (v) => (v < 1 ? v.toFixed(2) : v < 10 ? v.toFixed(1) : String(Math.round(v)))
const plain = (value) => String(value ?? '').replace(/[\u2013\u2014]/g, '-')
const clockTotal = (c) => Object.keys(clockNames).reduce((t, k) => t + (c?.[k] || 0), 0)
const toolIcons = new Map([
  ['save_memory', 'stack'],
  ['recall_memory', 'stack'],
  ['inspect_screen', 'monitor'],
  ['run_desktop_task', 'cursor-click'],
  ['control_app_ui', 'squares-four'],
  ['control_studio', 'sliders-horizontal'],
  ['generate_image', 'image-square'],
])

const phases = {
  verified: 'check-circle',
  blocked: 'shield-warning',
  review: 'shield-check',
  preview: 'crosshair',
  complete: 'check',
  stopped: 'stop-circle',
  routing: 'compass',
  escalated: 'brain',
  research: 'globe',
  observed: 'eye',
  changed: 'cursor-click',
  dispatched: 'arrow-right',
  unverified: 'warning-circle',
}

export function consoleUI(ctx) {
  const { send, notify, protect, current, save } = ctx
  const config = connections(ctx)
  const editor = studio(ctx)
  const handoff = coding(ctx)
  let turnVersion = 0,
    turns = [],
    speechDirty = false,
    speechFrame = 0
  const timeFmt = new Intl.DateTimeFormat([], { hour: '2-digit', minute: '2-digit' })
  const fullFmt = new Intl.DateTimeFormat()
  let cachedZone = null,
    whenFmt = null
  function mdHtml(item, text) {
    if (item._mdText !== text) {
      item._mdText = text
      item._mdHtml = renderMarkdown(text)
    }
    return item._mdHtml
  }
  function showTurns(saved) {
    ++turnVersion
    turns = saved || []
    $('#conversation').innerHTML = turns.length
      ? turns
          .slice()
          .reverse()
          .map(
            (t) =>
              `<article class="past-turn"><small class="route-note">${safe(fullFmt.format(new Date(t.at)))} · ${safe(t.via)}${modelUse(t.trace) ? ' · ' + safe(modelUse(t.trace)) : ''}</small><b>${safe(t.goal)}</b><div class="markdown-message">${mdHtml(t, t.text)}</div></article>`,
          )
          .join('')
      : empty(
          'chat-circle-text',
          'No saved requests',
          'Typed exchanges in this chat are stored on this device.',
        )
    activity()
  }
  async function restoreTurns() {
    const version = ++turnVersion
    const saved = await send('conversation')
    if (version === turnVersion) showTurns(saved)
  }
  let entries = [],
    transcript = [],
    inCall = false,
    toolCount = 0,
    callNumber = 0,
    selected = null,
    log = 'actions',
    replay = null,
    findTimer,
    queryId = 0,
    workflowLoad = 0,
    savedWorkflows = null,
    workspaceEnabled,
    workspaceRequest = 0,
    mail = [],
    replyTo = null,
    active = 'session',
    voiceTools = new Map()
  const ask = ctx.ask
  const formatWhen = (t) => {
    const zone = current()?.prefs?.timezone || 'local'
    if (zone !== cachedZone || !whenFmt) {
      cachedZone = zone
      const opts = { month: 'short', day: 'numeric', hour: '2-digit', minute: '2-digit' }
      try {
        whenFmt = new Intl.DateTimeFormat([], {
          ...opts,
          timeZone: zone !== 'local' ? zone : undefined,
        })
      } catch {
        whenFmt = new Intl.DateTimeFormat([], opts)
      }
    }
    return whenFmt.format(new Date(t))
  }
  const onConversation = () => active === 'session' || active === 'voice'
  function tab(name, goal = '', panel, proposal) {
    if (!(name in tabs)) return
    if (name !== active) $('#notice').hidden = true
    if ((active === 'voice') !== (name === 'voice'))
      void send('voice_workspace', { active: name === 'voice' }).catch((error) => notify(error, true))
    document.body.dataset.consolePage = name
    if (name !== 'connections') config.stopPreview()
    active = name
    const session = $('#session')
    session.dataset.view = name
    session.setAttribute('aria-label', name === 'voice' ? 'Voice conversation' : 'Current session')
    all('.page').forEach((x) => {
      x.hidden = x.id !== (name === 'voice' ? 'session' : name)
    })
    all('nav button[data-tab]').forEach((b) => {
      const current = b.dataset.tab === name
      b.classList.toggle('active', current)
      if (current) b.setAttribute('aria-current', 'page')
      else b.removeAttribute('aria-current')
    })
    $('#scroll').scrollTop = 0
    if (name === 'voice') {
      showVoiceTools()
      chooseLog('speech')
      showSpeech()
    } else if (name === 'session' && panel === 'activity') {
      $('.starters').hidden = true
      $('.timeline').hidden = false
      chooseLog('actions')
    } else if (name === 'session' && log === 'speech') showSpeech()
    if (name === 'connections') {
      config.panel(panel === 'check' ? 'permissions' : panel || undefined)
      if (panel === 'check') config.checkHover().catch((e) => notify(e, true))
      config.probe().catch((e) => notify(e, true))
    }
    if (name === 'workspace') void briefing()
    watchBackground()
    if (name === 'code' && proposal) handoff.received(goal, proposal)
    if (goal) {
      const input = {
        workspace: '#mail-search',
        studio: '#prompt',
        memory: '#find-note',
        research: '#query',
      }[name]
      if (input) $(input).value = goal
    }
    if (name === 'memory') {
      refreshWorkflows()
      protect(null, find)
    }
  }
  const checkButton = '<button type="button" class="soft" data-tab="connections" data-destination="check">Check Hover</button>'
  let visibleError = ''
  function answer(text, extra = {}) {
    const box = $('#answer')
    if (visibleError !== (extra.errorId || '')) {
      visibleError = extra.errorId || ''
      showList()
    }
    if (!text && !extra?.image) {
      box.replaceChildren()
      box.hidden = true
      return
    }
    const parts = []
    if (extra.via) parts.push(routeNote(extra.via, extra.trace))
    if (text) parts.push(`<div class="answer-copy markdown-message">${renderMarkdown(plain(text))}</div>`)
    const hint = extra.errorId ? desktopHint(text) : ''
    if (hint) parts.push(`<div class="stop-help">${safe(hint)}</div>`)
    const check = extra.errorId && /\b(?:accessibility|input monitor(?:ing)?|screen (?:access|recording|capture)|connections|execution model|model timed out)\b/i.test(text)
    if (extra.fixes || check) parts.push(`<div class="button-row">${extra.fixes || ''}${check ? checkButton : ''}</div>`)
    if (extra.listing)
      parts.push(
        `<button type="button" class="soft" data-action="open-product" data-listing="${safe(extra.listing)}">Open listing</button>`,
      )
    if (/^data:image\/(?:png|jpeg|webp);base64,/.test(extra?.image || '')) {
      parts.push(
        `<div class="answer-media"><img src="${safe(extra.image)}" alt="Generated Nano Banana image"><button type="button" class="soft" data-action="open-asset">Open in Studio</button></div>`,
      )
    }
    box.innerHTML = parts.join('')
    box.hidden = false
  }
  let detailsOpen = false
  $('.inspect-toggle').onclick = () => {
    detailsOpen = !detailsOpen
    inspect(selected)
  }
  function inspect(r) {
    selected = r
    const timed = r && clockTotal(r.clocks)
    $('.inspect-toggle').hidden = !timed
    $('.telemetry').hidden = !timed || !detailsOpen
    $('.inspect-toggle').setAttribute('aria-pressed', String(!$('.telemetry').hidden))
    const c = r?.clocks || {},
      total = r?.elapsed_ms || clockTotal(c)
    $('#total').textContent = total ? ms(total) : '···'
    $('#elapsed-hint').textContent = r
      ? `${r.phase[0].toUpperCase() + r.phase.slice(1)} · ${modeName(r.mode)}${r.step ? ` · Step ${r.step}` : ''}`
      : 'Waiting for the first action'
    for (const el of all('.clock')) {
      const v = c[el.dataset.clock] || 0
      el.querySelector('b').textContent = v ? ms(v) + ' ms' : '···'
      el.querySelector('i').style.width =
        total && v ? Math.min(100, Math.max(0.8, (100 * v) / total)) + '%' : '0'
    }
    const detail = $('#detail')
    detail.hidden = !r?.pick
    if (r?.pick) {
      const { confidence, external, injection, model, choice } = r.pick
      detail.innerHTML = `<div class="detail-label">${safe(model === 'gemini-decision-2' ? 'Decision 2' : model || 'Model')}<span>${safe(choice)}</span></div>
      <div>Confidence <b>${pct(confidence)}</b></div><div>External effect <b>${pct(external)}</b></div><div>Injection <b>${pct(injection)}</b></div>
      ${r.preview?.startsWith('data:image/jpeg;base64,') ? `<img class="preview" src="${safe(r.preview)}" alt="Local step preview">` : ''}`
    } else detail.replaceChildren()
    all('[data-entry]').forEach((b) => b.classList.toggle('selected', entries[Number(b.dataset.entry)] === r))
  }
  function activity() {
    const empty = active !== 'voice' && !inCall && !entries.length && !transcript.length && !turns.length
    $('.timeline').hidden = empty
    $('.starters').hidden = !empty
    if (empty) chooseLog('actions')
  }
  function stepSummary(e) {
    const repeated =
      e.message?.toLowerCase() === e.phase || (visibleError === e.req_id && e.phase === 'stopped')
    const summary = [repeated ? '' : e.phase, e.app, e.reason].filter(Boolean).join(' · ')
    if (e.phase === 'blocked' && e.message === 'Untrusted instructions detected' &&
        e.reason === 'Control label or context · skipping a safety check')
      return summary + '. Check permission menus and chat panels. Keep safety checks on.'
    return summary
  }
  function showList() {
    activity()
    $('#actions').innerHTML = entries.length
      ? entries
          .map(
            (e, i) =>
              `<button data-entry="${i}" class="entry ${e === selected ? 'selected' : ''}"><span class="phase ${safe(e.phase)}">${icon(phases[e.phase] || 'circle')}</span><span class="entry-label"><b>${safe(visibleError === e.req_id && e.phase === 'stopped' ? 'Task stopped' : e.message)}</b><small>${safe(stepSummary(e))}</small></span><span class="entry-time">${clockTotal(e.clocks) ? ms(e.elapsed_ms || clockTotal(e.clocks)) + ' ms' : timeFmt.format(new Date(e.at))}</span>${icon('caret-right')}</button>`,
          )
          .join('')
      : empty('cursor-click', 'No steps yet', 'Choose a mode and enter a task to see the actions here.')
    $('[data-action="replay"]').disabled = !entries.length
    $('[data-action="jsonl"]').disabled = !entries.length
  }
  function showCount() {
    const el = $('#voice-receipts')
    el.hidden = !inCall || log !== 'speech'
    const value =
      toolCount === 0
        ? 'No tool results yet'
        : toolCount === 1
          ? '1 tool result'
          : toolCount + ' tool results'
    if (el.textContent !== value) el.textContent = value
  }
  function showSpeechDeferred() {
    if (document.hidden || !onConversation() || log !== 'speech') {
      speechDirty = true
      return
    }
    if (speechFrame) return
    speechFrame = requestAnimationFrame(() => {
      speechFrame = 0
      showSpeech()
    })
  }
  document.addEventListener('visibilitychange', () => {
    if (!document.hidden && speechDirty && onConversation() && log === 'speech') showSpeech()
  })
  function showSpeech() {
    activity()
    showCount()
    if (document.hidden || !onConversation() || log !== 'speech') {
      speechDirty = true
      return
    }
    speechDirty = false
    if (speechFrame) {
      cancelAnimationFrame(speechFrame)
      speechFrame = 0
    }
    $('#speech').innerHTML = transcript.length
      ? transcript
          .slice()
          .reverse()
          .map((t, index, rows) => {
            const earlier =
              t.callNumber !== callNumber && (!index || rows[index - 1].callNumber === callNumber)
            const divider = earlier ? '<div class="voice-history">Earlier calls</div>' : ''
            const line =
              t.role === 'tool'
                ? `<div class="speech-line receipt" data-tone="${t.tone}"><span>Hover</span><p>${t.firecrawl ? fireIcon : icon(t.glyph)}${safe(t.text)}${t.heard ? `<small class="heard-line"> · Heard “${safe(t.heard)}”</small>` : ''}</p></div>`
                : `<div class="speech-line" data-speaker="${t.role}"><span>${t.role === 'user' ? 'You' : t.interrupted ? 'Interrupted' : 'Assistant'}</span>${t.role === 'user' ? `<p>${safe(t.text)}</p>` : `<div class="markdown-message">${mdHtml(t, t.text)}</div>`}</div>`
            return divider + line
          })
          .join('')
      : active === 'voice'
        ? `<div class="voice-transcript-empty">${icon('chats-circle')}${inCall ? 'Your conversation will appear here.' : 'Start a call to see your transcript.'}</div>`
        : empty(
            'microphone',
            inCall ? 'Ready for a conversation' : 'No conversation yet',
            inCall
              ? 'Your words and replies will appear here.'
              : 'Start a call to see the transcript in this window.',
          )
  }
  function showVoiceTools() {
    if (active !== 'voice') return
    const rows = Array.from(voiceTools.values()).reverse()
    const count = $('#voice-tool-count')
    count.hidden = !rows.length
    count.textContent = rows.length
    $('#voice-tool-list').innerHTML = rows.length
      ? rows.map(({ name, title, status, heard, detail, tone, panel, check }) => {
          const symbol = name === 'research_with_firecrawl' ? fireIcon : icon(toolIcons.get(name) || 'wrench')
          return `<article class="voice-tool" data-tone="${tone}">
            <span class="tool-symbol">${symbol}</span>
            <div class="tool-summary">
              <div><b>${safe(title)}</b><span>${safe(status)}</span></div>
              ${heard ? `<small class="heard-line">Heard “${safe(heard)}”</small>` : ''}
              ${detail ? `<p>${safe(detail)}</p>` : ''}
              ${panel ? `<button type="button" data-tab="${panel}">Open ${panel === 'research' ? 'Research' : 'Studio'}${icon('arrow-right')}</button>` : ''}
              ${check && !inCall ? checkButton : ''}
            </div>
          </article>`
        }).join('')
      : `<div class="voice-tools-empty">
          <div class="tool-orbit" aria-hidden="true">
            <img src="./brand.svg" alt="">
            ${['globe', 'image-square', 'cursor-click', 'stack'].map((glyph) => `<span>${icon(glyph)}</span>`).join('')}
          </div>
          <p>When Hover uses a tool, you’ll see its progress and results here.</p>
        </div>`
  }
  function trackVoiceTool(event) {
    const line = voiceLine(event)
    const key = event.callId || Symbol()
    const title = voiceToolName(event.name)
    const status = event.type === 'tool_started' ? 'Running'
      : event.type === 'tool_cancelled' ? 'Cancelled'
      : event.ok !== true ? 'Stopped'
      : line?.tone === 'success' ? 'Done' : 'Returned'
    const panel = event.ok === true
      ? { research: 'research', studio: 'studio' }[event.receipt]
      : undefined
    const check = status === 'Stopped' && ['inspect_screen', 'run_desktop_task'].includes(event.name) &&
      ['accessibility', 'monitor_offline', 'input_monitoring', 'screen_context', 'screen_recording',
        'screen_capture_failed', 'screen_model_image', 'screen_model_no_image', 'screen_model_text', 'model_timeout'].includes(event.receipt)
    const heard =
      typeof event.summary === 'string' && event.summary.trim() && event.summary.length <= 120
        ? event.summary.trim()
        : voiceTools.get(key)?.heard || ''
    voiceTools.set(key, { name: event.name, title, status, heard, check, detail: line?.text, tone: line?.tone || 'working', panel })
    if (voiceTools.size > 30) voiceTools.delete(voiceTools.keys().next().value)
    showVoiceTools()
  }
  function speech(t) {
    if (inCall && ['tool_started', 'tool', 'tool_cancelled'].includes(t.type)) trackVoiceTool(t)
    if (t.type === 'turn' || t.type === 'interrupt') {
      if (finishSpeech(transcript.at(-1), t.type)) showSpeech()
      return
    }
    t = voiceLine(t)
    if (!t) return
    if (inCall && t.role === 'tool') toolCount++
    if (!transcript.length && !entries.length && !inCall) chooseLog('speech')
    if (reviseSpeech(transcript, t, callNumber)) {
      if (t.final) showSpeech()
      else showSpeechDeferred()
      return
    }
    const prior = transcript.at(-1)
    if (prior && !prior.segment && !t.segment && !prior.final && prior.role === t.role && !t.final) {
      prior.text += t.text
      showSpeechDeferred()
      return
    }
    transcript.push({ ...t, callNumber, session: callNumber })
    transcript = transcript.slice(-120)
    showSpeech()
  }
  function resetConversation() {
    showTurns([])
    transcript = []
    voiceTools.clear()
    showVoiceTools()
    toolCount = 0
    showSpeech()
    answer('')
  }
  function callState(live) {
    if (inCall === !!live) return
    inCall = !!live
    if (live) {
      callNumber++
      voiceTools.clear()
      showVoiceTools()
      toolCount = 0
      if (transcript.length) transcript.at(-1).final = true
      stopReplay()
      chooseLog('speech')
    } else {
      for (const item of voiceTools.values()) {
        if (item.status === 'Running') {
          item.status = 'Call ended'
          item.tone = 'note'
        }
      }
      showVoiceTools()
    }
    showSpeech()
  }
  function chooseLog(kind) {
    log = kind
    showCount()
    $('#actions').hidden = kind !== 'actions'
    $('#speech').hidden = kind !== 'speech'
    $('#conversation').hidden = kind !== 'history'
    const clear = $('[data-action="clear"]')
    clear.hidden = kind === 'history'
    for (const key of ['replay', 'jsonl']) $('[data-action="' + key + '"]').hidden = kind !== 'actions'
    all('[data-log]').forEach((b) => b.classList.toggle('active', b.dataset.log === log))
    if (kind === 'speech' && speechDirty) showSpeech()
  }
  function stopReplay() {
    clearInterval(replay)
    replay = null
    const b = $('[data-action="replay"]')
    b.innerHTML = icon('play')
    b.setAttribute('aria-pressed', 'false')
  }
  function step(e) {
    if (e.req_id && entries.some((prior) => prior.req_id === e.req_id && prior.sequence === e.sequence))
      return
    stopReplay()
    entries.unshift(e)
    entries = entries.slice(0, 120)
    showList()
    if (clockTotal(e.clocks) || !selected || e.phase === 'routing' || e.phase === 'blocked') inspect(e)
    if (e.phase === 'routing') answer('')
  }
  async function history() {
    const [saved] = await Promise.all([send('history'), results.restore(), restoreTurns()])
    entries = [
      ...new Map([...entries, ...saved.reverse()].map((e) => [e.req_id + '|' + e.sequence, e])).values(),
    ].slice(0, 120)
    showList()
    inspect(entries.find((e) => clockTotal(e.clocks) > 0) || entries[0])
  }
  const presentResult = (name) => {
    if (active !== 'voice') tab(name)
  }
  const results = tables(ctx, presentResult)
  function renderWorkflows() {
    if (!savedWorkflows) return
    const query = $('#find-note').value.trim().toLowerCase()
    const matches = [...savedWorkflows.entries()].filter(([, workflow]) =>
      [workflow.name, workflow.request].some((text) => text.toLowerCase().includes(query)),
    )
    const list = $('#saved-workflows')
    if (!matches.length) {
      list.innerHTML = query
        ? '<p class="hint">No matching workflows.</p>'
        : '<p class="hint">No saved workflows yet. After a completed task, ask Hover to remember how it did it.</p>'
      return
    }
    const steps = (sequence) =>
      `<ol>${sequence.map((step) => `<li>${safe(step.operation)}${step.check ? `<small>${safe(step.check)}</small>` : ''}</li>`).join('')}</ol>`
    list.innerHTML = matches.map(([index, workflow]) => `<article class="result-row workflow-row">
      <details>
        <summary>${safe(workflow.name)}</summary>
        ${workflow.request === workflow.name ? '' : `<p>${safe(workflow.request)}</p>`}
        ${steps(workflow.steps)}
        ${workflow.follow_up?.length ? `<p><b>Follow-up</b></p>${steps(workflow.follow_up)}` : ''}
      </details>
      <button type="button" class="soft" data-workflow="${index}" aria-label="Use workflow ${safe(workflow.name)}">Use</button>
    </article>`).join('')
  }
  function refreshWorkflows() {
    if (active !== 'memory') return
    return protect(null, async () => {
      const id = ++workflowLoad
      try {
        const workflows = await send('workflows')
        if (id !== workflowLoad) return
        savedWorkflows = workflows
        renderWorkflows()
      } catch (error) {
        if (id !== workflowLoad) return
        if (!savedWorkflows) $('#saved-workflows').textContent = 'Could not load saved workflows.'
        throw error
      }
    })
  }
  function useWorkflow(index) {
    const workflow = savedWorkflows?.[Number(index)]
    if (!workflow) return
    const input = $('#goal')
    if (input.value.trim()) {
      notify('Finish your draft before choosing a workflow.', true)
      return
    }
    const prefix = `Use workflow ${JSON.stringify(workflow.name)} for `
    tab('session')
    input.value = prefix + workflow.request
    input.focus()
    input.setSelectionRange(prefix.length, input.value.length)
  }
  async function find() {
    const id = ++queryId
    const { matches } = await send('memory', { save: false, query: $('#find-note').value.trim() })
    if (id !== queryId) return
    $('#saved').innerHTML = matches.length
      ? matches
          .map(
            (m) =>
              `<div class="result-row"><div><p>${safe(m.body)}</p><small>${safe(formatWhen(m.at))}</small></div>${button('forget', 'trash', 'Forget this note', 'forget-' + Number(m.id))}</div>`,
          )
          .join('')
      : $('#find-note').value.trim()
        ? empty('stack', 'No matching notes', 'Try a different word or phrase.')
        : empty('stack', 'Keep a detail handy', 'Save a preference or a fact to find it here later.')
  }
  let briefingRequest = 0
  let changingBriefing = false
  const toggleBriefing = $('#briefing-toggle')
  const refreshBriefing = $('#briefing-refresh')
  refreshBriefing.onclick = () => briefing()
  toggleBriefing.onclick = (event) => {
    if (event.isTrusted) void briefing(toggleBriefing.dataset.enabled !== 'true')
  }
  async function briefing(change) {
    if (changingBriefing) return
    const request = ++briefingRequest
    changingBriefing = change !== undefined
    toggleBriefing.disabled = refreshBriefing.disabled = true
    const status = $('#briefing-status')
    const review = $('#briefing-draft')
    review.hidden = true
    review.replaceChildren()
    status.textContent = 'Checking briefing…'
    try {
      const state = changingBriefing ? await send('briefing_enabled', { enabled: change }) : await send('briefing', {})
      if (request !== briefingRequest) return
      const { configured, enabled, at, timezone, last_tick, draft } = state
      const notes = [`${enabled ? 'Enabled' : 'Off'} · Daily at ${at} ${timezone}.`]
      if (!configured) notes.push('Set up the optional Hermes companion with scripts/hermes-briefing.py.')
      else if (enabled && (!last_tick || Date.now() / 1000 - last_tick > 3 * 60))
        notes.push('No recent check-in. Run the Hermes companion.')
      if (enabled && !draft) notes.push('No draft yet.')
      status.textContent = notes.join(' ')
      toggleBriefing.dataset.enabled = String(enabled)
      toggleBriefing.textContent = enabled ? 'Disable briefing' : 'Enable briefing'
      toggleBriefing.disabled = !configured && !enabled
      if (!enabled || !draft) return
      const today = new Intl.DateTimeFormat('sv-SE', { timeZone: timezone }).format(new Date())
      const line = (tag, text) => {
        const node = document.createElement(tag)
        node.textContent = text
        review.append(node)
      }
      line('b', `${draft.day} · Pending review${draft.day < today ? ' · Stale draft' : ''}`)
      if (draft.missing.length) line('p', 'Partial draft · Missing ' + draft.missing.join(', '))
      if (!draft.missing.includes('calendar')) {
        line('h3', 'Sample calendar')
        if (!draft.calendar.length) line('p', 'No events.')
        for (const event of draft.calendar) line('p', event)
      }
      if (!draft.missing.includes('news')) {
        for (const topic of ['World', 'Technology', 'Public news']) {
          if (draft.missing.includes(topic)) continue
          const items = draft.news.filter((item) => (item.topic || 'Public news') === topic)
          if (!items.length) continue
          line('h3', topic)
          for (const item of items) {
            line('p', item.title + ' · ' + item.url)
            if (item.summary) line('p', item.summary)
          }
        }
      }
      review.hidden = false
    } catch (error) {
      if (request !== briefingRequest) return
      status.textContent = 'Could not verify briefing status. Refresh to try again.'
      if (changingBriefing) notify(error, true)
    } finally {
      if (request === briefingRequest) changingBriefing = refreshBriefing.disabled = false
    }
  }
  const startBackground = $('#background-start')
  const refreshBackground = $('#background-refresh')
  const backgroundJobs = $('#background-jobs')
  let backgroundTimer, lastJobs
  let changingBackground = false
  let backgroundRequest = 0
  function watchBackground() {
    clearTimeout(backgroundTimer)
    if (active === 'workspace' && !document.hidden) void background()
  }
  document.addEventListener('visibilitychange', watchBackground)
  refreshBackground.onclick = watchBackground
  startBackground.onclick = (event) => {
    if (event.isTrusted && !startBackground.disabled) void background('background_start')
  }
  async function background(op = 'background', data = {}) {
    if (changingBackground || active !== 'workspace' || document.hidden) return
    clearTimeout(backgroundTimer)
    const request = ++backgroundRequest
    changingBackground = op !== 'background'
    if (changingBackground) startBackground.disabled = refreshBackground.disabled = true
    const status = $('#background-status')
    try {
      const { ready, approval_pending, jobs } = await send(op, data)
      if (request !== backgroundRequest) return
      const message = (ready ? 'Ready.' : 'Background service unavailable.') +
        (approval_pending ? ' Approval pending. Review it locally on this desktop.' : '')
      if (status.textContent !== message) status.textContent = message
      startBackground.disabled = !ready
      const snapshot = JSON.stringify(jobs)
      if (snapshot === lastJobs) return
      backgroundJobs.textContent = jobs.length ? '' : 'No recent tasks.'
      for (const job of jobs) {
        const row = document.createElement('div')
        row.className = 'button-row'
        const label = document.createElement('b')
        label.textContent = `${job.kind} · ${job.origin} · ${job.state}`
        row.append(label)
        if (job.state === 'queued' || job.state === 'running') {
          const cancel = document.createElement('button')
          cancel.className = 'soft push'
          cancel.type = 'button'
          cancel.textContent = 'Cancel'
          cancel.onclick = (event) => {
            if (event.isTrusted) void background('background_cancel', { id: job.id })
          }
          row.append(cancel)
        }
        const meta = document.createElement('p')
        meta.className = 'hint'
        meta.textContent = formatWhen(job.at * 1000) + ' · Delivery: ' + job.delivery
        backgroundJobs.append(row, meta)
        if (job.result) {
          const result = document.createElement('p')
          result.textContent = job.result
          backgroundJobs.append(result)
        }
      }
      lastJobs = snapshot
    } catch (error) {
      if (request !== backgroundRequest) return
      startBackground.disabled = true
      status.textContent = 'Could not load background tasks. Retrying automatically.'
      if (changingBackground) notify(error, true)
    } finally {
      if (request === backgroundRequest) {
        changingBackground = refreshBackground.disabled = false
        if (active === 'workspace' && !document.hidden) backgroundTimer = setTimeout(watchBackground, 5000)
      }
    }
  }
  function workspace(enabled) {
    if (enabled === workspaceEnabled) return
    workspaceEnabled = enabled
    workspaceRequest++
    mail = []
    replyTo = null
    $('#workspace-setup').hidden = enabled
    $('#workspace-search').hidden = !enabled
    $('#draft').hidden = true
    $('#mail-search').value = $('#reply').value = ''
    $('#matches').innerHTML = enabled
      ? empty(
          'lock-key',
          'Find a conversation or see your week',
          'Search by subject or sender. You’ll review every reply before it goes to Drafts.',
        )
      : ''
  }
  async function inbox(kind) {
    if (!workspaceEnabled) return tab('connections', '', 'integrations')
    const req = ++workspaceRequest
    const v = await send('workspace', { kind, query: $('#mail-search').value.trim() })
    if (req !== workspaceRequest || !workspaceEnabled) return
    $('#draft').hidden = true
    mail = v
    $('#matches').innerHTML = mail.length
      ? mail
          .map(
            (m, i) =>
              `<div class="result-row"><div><b>${safe(m.subject || 'Untitled')}</b><p>${safe(m.from || '')}</p><small>${safe(formatWhen(m.when))}</small></div>${kind === 'mail' ? `<button data-reply="${i}" class="soft">Draft reply</button>` : ''}</div>`,
          )
          .join('')
      : empty('calendar-blank', 'No results', 'Try another query or date.')
  }
  function submit(form, fn) {
    $(form).onsubmit = (e) => {
      e.preventDefault()
      if (!e.submitter?.disabled) protect(e.submitter, fn)
    }
  }
  $('#research-mode').onchange = (e) => {
    $('#columns-wrap').hidden = ['search', 'scrape'].includes(e.target.value)
  }
  submit('#lookup', async () => {
    const btn = $('#lookup button'),
      old = btn.innerHTML
    btn.textContent = 'Collecting…'
    try {
      await send('research', {
        query: $('#query').value.trim(),
        mode: $('#research-mode').value,
        limit: $('#limit').valueAsNumber,
        columns: $('#columns-wrap').hidden ? '' : $('#columns').value.trim(),
      })
    } finally {
      btn.innerHTML = old
    }
  })
  submit('#notes', async () => {
    await send('memory', { save: true, query: $('#fact').value.trim() })
    $('#fact').value = ''
    $('#find-note').value = ''
    renderWorkflows()
    await find()
    notify('Memory saved')
  })
  $('#find-note').oninput = () => {
    renderWorkflows()
    clearTimeout(findTimer)
    queryId++
    findTimer = setTimeout(() => protect(null, find), 330)
  }
  submit('#inbox', () => inbox('mail'))
  submit('#draft', async () => {
    const dest = replyTo
    const body = $('#reply').value.trim()
    if (
      !workspaceEnabled ||
      !dest ||
      !body ||
      !(await ask('Save an unsent draft?', `Reply to ${dest.to}\n${dest.subject}\n\n${body}`, 'Save draft'))
    )
      return
    if (!workspaceEnabled || dest !== replyTo) return
    const r = await send('workspace', { kind: 'draft', confirmed: true, id: dest.id, body })
    if (!r.draft) throw Error('Could not verify the draft.')
    $('#draft').hidden = true
    $('#reply').value = ''
    notify('Reply saved in Drafts')
  })
  $('#vessel').onchange = (e) =>
    protect(e.target, async () => {
      try {
        if (config.dirty()) {
          tab('connections')
          throw Error('Save or discard your changes before switching models.')
        }
        await save(executionPrefs(e.target.value))
        notify('Execution model updated')
      } finally {
        e.target.value = executionChoice(current().prefs)
      }
    })
  document.addEventListener('click', (e) => {
    const b = e.target.closest('button')
    if (!b || b.closest('#connections,#dialog,#studio')) return
    const { action, tab: name, log: kind, entry, reply } = b.dataset
    if (b.dataset.workflow !== undefined && e.isTrusted) return useWorkflow(b.dataset.workflow)
    if (name) return tab(name, '', b.dataset.destination)
    const starter = b.dataset.starter
    if (starter) {
      if (starter === 'research') {
        tab('research')
        $('#research-mode').value = 'dataset'
        $('#research-mode').dispatchEvent(new Event('change', { bubbles: true }))
        return $('#query').focus()
      }
      if (starter === 'memory') {
        tab('memory')
        return $('#fact').focus()
      }
      const input = $('#goal')
      if (!input.value.trim()) input.value = starter
      input.focus()
      if (input.value === starter) {
        const prefix = ['Navigate across apps: ', 'Navigate adaptively in this window to '].find(part => starter.startsWith(part))
        if (starter === 'Drag Alpha to Beta in this window') input.setSelectionRange('Drag '.length, 'Drag Alpha to Beta'.length)
        else input.setSelectionRange(prefix?.length ?? 6, input.value.length)
      }
      return
    }
    if (kind) return chooseLog(kind)
    if (entry !== undefined) {
      stopReplay()
      detailsOpen = true
      inspect(entries[Number(entry)])
      return
    }
    if (reply !== undefined) {
      replyTo = mail[Number(reply)]
      $('#recipient').textContent = plain(replyTo.to + ' · ' + replyTo.subject)
      $('#reply').value = ''
      $('#draft').hidden = false
      $('#reply').focus()
      return
    }
    if (!['replay', 'clear', 'jsonl', 'forget', 'calendar', 'skip'].includes(action)) return
    protect(b, async () => {
      if (action === 'skip') {
        if (config.dirty()) return tab('connections')
        await save({ onboarded: true })
        $('#goal').focus()
      }
      if (action === 'calendar') await inbox('calendar')
      if (
        action === 'forget' &&
        (await ask(
          'Forget this memory?',
          'This removes the note and its search vector from this device.',
          'Forget',
        ))
      ) {
        const cls = [...b.classList].find((c) => c.startsWith('forget-'))
        if (!cls) return
        const id = Number(cls.slice(7))
        await send('forget', { id })
        await find()
      }
      if (
        action === 'clear' &&
        (await ask(
          'Clear activity?',
          'This deletes the local action log, its previews and the current transcript. Saved memories and usage totals stay on this device.',
          'Clear',
        ))
      ) {
        await send('clear')
        stopReplay()
        entries = []
        transcript = []
        voiceTools.clear()
        showVoiceTools()
        toolCount = 0
        showList()
        showSpeech()
        inspect(null)
        answer('')
        $('#plan').hidden = true
      }
      if (action === 'jsonl') {
        await send('export', { format: 'jsonl' })
        notify('Log saved to Downloads')
      }
      if (action === 'replay') {
        if (replay) {
          stopReplay()
          return
        }
        chooseLog('actions')
        const list = entries.slice().reverse()
        b.innerHTML = icon('pause')
        b.setAttribute('aria-pressed', 'true')
        const tick = () => {
          if (!list.length) return stopReplay()
          inspect(list.shift())
          $('.entry.selected')?.scrollIntoView({ block: 'nearest' })
        }
        replay = setInterval(tick, 950)
        tick()
      }
    })
  })
  tab('session')
  showList()
  showSpeech()
  const handled = new Set()
  async function control({ reqId, control: c }) {
    if (!reqId || handled.has(reqId)) return
    handled.add(reqId)
    if (handled.size > 300) handled.delete(handled.values().next().value)
    let acked = false
    try {
      if (c.action === 'navigate' && c.tab === 'activity') {
        // Switch the local log without leaving an active call or reading another window.
        if (!onConversation()) tab('session')
        stopReplay()
        $('.starters').hidden = true
        $('.timeline').hidden = false
        chooseLog('actions')
        $('#actions').scrollTop = 0
        $('[data-log="actions"]').scrollIntoView({ block: 'nearest' })
        acked = onConversation() && log === 'actions' && !$('#actions').hidden
      } else if (c.action === 'navigate') {
        tab(c.tab)
        acked = active === c.tab
      } else {
        presentResult('studio')
        acked = (await editor.control(c)) === true
      }
    } finally {
      await send('ui_ack', { reqId, acked })
    }
  }
  return {
    tab,
    workspace,
    config,
    control,
    step,
    restoreTurns,
    resetConversation,
    showTurns,
    refreshWorkflows,
    history,
    callState,
    speech,
    answer,
    dataset: results.receive,
    researchSummary: results.summarize,
    startImage(payload) {
      presentResult('studio')
      editor.startTask(payload)
    },
    settle(id) {
      editor.settle(id)
    },
    halt() {
      editor.cancel()
      handoff.cancel()
      stopReplay()
    },
    active: () => active,
  }
}
