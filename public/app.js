import { probeWidget } from './startup-probe.js'
import { learning } from './learning.js'
import { localVoice, finishDestination } from './local-voice.js'
import { holdToTalk } from './hold-to-talk.js'
import { desktopAccess, accessPrompt, desktopHint, safetyStopMessage } from './access.js'
import { widgetGesture } from './widget.js'
import { fishService, voiceControls, configuredVoice, stopSpeakingControl } from './voice-controls.js'
import { invoke } from '@tauri-apps/api/core'
import { listen } from '@tauri-apps/api/event'
import {
  $,
  all,
  icon,
  widget,
  overlay,
  confirm,
  consoleView,
  voices,
  googleVoice,
  providers,
  executionChoice,
  modeName,
  routeNote,
  fireIcon,
  option,
  safe,
  clockNames,
} from './layout.js'
import { Conversation } from './audio.js'
import { voiceLine, reviseSpeech, finishSpeech } from './voice-receipts.js'
import { planProgress } from './plan-progress.js'
import { consoleUI } from './console.js'
import { renderMarkdown } from './markdown.js'
import { applyTheme, startTheme } from './theme.js'
import { hasModelChoice, modelLabel, modelPicker } from './chat-controls.js'
import { affectedWaylandSelects, installWaylandSelects } from './wayland-select.js'

const surfaces = { widget, overlay, confirm, console: consoleView }
const rawSurface =
  window.__TAURI_INTERNALS__?.metadata?.currentWindow?.label ||
  new URLSearchParams(location.search).get('surface') ||
  'console'
const probing = rawSurface === 'widget-probe'
const surface = probing ? 'widget' : Object.hasOwn(surfaces, rawSurface) ? rawSurface : 'console'
const main = surface === 'console',
  floating = surface === 'widget'
startTheme()
document.body.dataset.surface = surface
$('#app').innerHTML = surfaces[surface]()
const plan = planProgress($('#plan'), renderStatus)
const send = (op, data = {}) => invoke('control', { op, data })
if (!main && !floating) send('appearance').then(applyTheme, () => {})
let noticeTimer,
  ui,
  state,
  waylandSelects,
  voice,
  voiceUI,
  dictation,
  lessons, learnedDraft, learningSession = 0,
  releaseTalk,
  muted = false,
  voiceText = '',
  connected = false,
  voiceSession = '',
  voiceStarting = 0,
  voiceEnded = '',
  voiceTurn = 0,
  currentReq = '',
  routeOffer,
  submitted = null,
  snapshotId = 0,
  statusStep = '',
  fireTask = '',
  meterAt = 0,
  voiceBands = {},
  inputLevel = 0,
  outputLevel = 0,
  elapsed = 0,
  reviewId,
  reviewExpires,
  reviewTimer,
  editingTarget = false,
  confirmed = false,
  widgetView = 'compose',
  restTimer,
  foldTimer,
  lastPillWidth = 0,
  fitFrame = 0,
  draftFrame = 0,
  draftHeight = 52,
  draftWidth = 0,
  draftMeasure,
  compactResult = '',
  compactError = false,
  preferenceChange = null,
  lastRequest = null,
  pendingPreview = null,
  permissionIssue = '',
  seenSteps = new Set(),
  seenResults = new Set(),
  seenPrompts = new Set(),
  feedVersion = 0,
  chats = null,
  feedItems = [],
  shortcutNoticed = false
const plain = (v) => String(v?.message || v || '').replace(/[\u2013\u2014]/g, '-')
function seen(store, key) {
  if (!key) return false
  if (store.has(key)) return true
  store.add(key)
  if (store.size > 300) store.delete(store.values().next().value)
  return false
}
// Size to the actual localized label and the visible buttons. Keep a native
// width cap so an unexpectedly long model reply cannot cover the screen.
function fitPill() {
  if (fitFrame) return
  fitFrame = requestAnimationFrame(() => {
    fitFrame = 0
    if (widgetView !== 'compact') return
    const range = document.createRange()
    range.selectNodeContents($('.status'))
    const voiceBadge = $('.live-service').offsetWidth
    const statusW = range.getBoundingClientRect().width
    const label = (voiceBadge ? Math.max(61, statusW) + voiceBadge + 6 : statusW)
    const buttons = all('.lower > button:not([hidden])').reduce((sum, b) => {
      const w = b.offsetWidth
      return sum + (w ? w + 3 : 0)
    }, 0)
    const waveWidth = $('.wave').offsetWidth
    const width = !$('#agent-edit').hidden ? 332 : Math.max(100, Math.min(332, Math.ceil((label + buttons + (waveWidth ? waveWidth + 7 : 0) + 26) / 2) * 2))
    if (width === lastPillWidth) return
    lastPillWidth = width
    send('resize_widget', { view: 'compact', width }).catch(() => {
      lastPillWidth = 0
    })
  })
}
function fitDraft() {
  if (!floating || draftFrame) return
  draftFrame = requestAnimationFrame(() => {
    draftFrame = 0
    const field = $('#goal')
    if (!field.offsetWidth) return
    const scroll = field.scrollTop
    field.style.height = '23px'
    const limit = widgetView === 'welcome' ? 45 : 180
    const height = field.value ? Math.max(23, Math.min(limit, field.scrollHeight)) : 23
    field.style.height = `${height}px`
    field.scrollTop = scroll
    if (widgetView !== 'compose') return
    const windowHeight = Math.max(52, height + 16)
    const baseWidth = state?.widget_width || 424
    let width = baseWidth
    if (field.value) {
      draftMeasure ??= document.createElement('canvas').getContext('2d')
      const font = getComputedStyle(field)
      draftMeasure.font = `${font.fontWeight} ${font.fontSize} ${font.fontFamily}`
      const textWidth = Math.max(...field.value.split('\n').map(line => draftMeasure.measureText(line).width))
      const controlsWidth = innerWidth - field.getBoundingClientRect().width
      width = Math.ceil(Math.min(680, Math.max(baseWidth, textWidth + controlsWidth + 14)))
    }
    if (windowHeight === draftHeight && width === draftWidth) return
    draftHeight = windowHeight
    draftWidth = width
    send('resize_widget', { view: 'compose', width, height: windowHeight }).catch(() => {
      draftHeight = 52
      draftWidth = 0
    })
  })
}
function setWidgetView(next, native = false) {
  if (!floating) return
  if (next === widgetView) {
    if (native && next === 'compose') {
      draftHeight = 52
      draftWidth = 0
      fitDraft()
    }
    return
  }
  releaseTalk?.()
  const previous = widgetView
  widgetView = next
  waylandSelects?.close({ restore: false })
  const expanded = next === 'expanded'
  if (!expanded) monitorSelection = null
  const controls = $('.instrument')
  const resting = next === 'rest' || next === 'pebble'
  const bar = next === 'compose' || next === 'welcome'
  controls.classList.toggle('resting', next === 'rest')
  controls.classList.toggle('pebble', next === 'pebble')
  controls
    .querySelector('.cursor-button')
    .setAttribute('aria-label', next === 'pebble' ? 'Show command bar' : 'Collapse to cursor')
  controls.querySelector('.cursor-button').title =
    next === 'pebble' ? 'Click to type · Drag to move' : 'Drag to move · Click to collapse'
  clearTimeout(restTimer)
  clearTimeout(foldTimer)
  controls.classList.toggle('bar', bar)
  controls.classList.toggle('sheet', !resting && !bar && next !== 'compact')
  controls.classList.toggle('options', next === 'controls')
  controls.classList.remove('breakdown')
  $('.compact-timing').hidden = true
  $('.latency').setAttribute('aria-expanded', 'false')
  $('.bar-history').setAttribute('aria-expanded', String(expanded))
  $('.quick-mode').setAttribute('aria-expanded', String(next === 'controls'))
  controls.classList.toggle('first-use', next === 'welcome')
  $('.welcome-line').hidden = next !== 'welcome'
  controls.classList.toggle('expanded', expanded)
  controls.classList.toggle('compact', next === 'compact')
  $('#widget-drawer').hidden = !expanded
  $('.feed-toggle').setAttribute('aria-pressed', String(expanded))
  lastPillWidth = 0
  draftHeight = 52
  draftWidth = 0
  if (next === 'compact' || resting || bar) {
    clearTimeout(noticeTimer)
    $('#notice').hidden = true
    $('#goal').blur()
    voiceUI?.close()
  }
  renderAccess()
  renderStatus()
  if (expanded) {
    renderFeed()
    scrollToReply()
    focusCommand()
  }
  // Runtime view events follow the corresponding native window resize.
  if (native) fitDraft()
  else
    send('resize_widget', { view: next }).then(fitDraft).catch(() => {
      if (widgetView !== next) return
      setWidgetView(previous, true)
      notify('Could not resize controls. Open the console for details.', true)
    })
}
function scrollToReply() {
  if (widgetView !== 'expanded') return
  const el = $('#widget-feed')
  el.scrollTop = el.scrollHeight
}
function focusCommand() {
  // Opening or closing history must not steal focus from the watched window.
  if (plan.monitorId()) return
  const field = $('#goal')
  const view = widgetView
  field.focus({ preventScroll: true })
  if (floating && state?.native_glass && !document.hasFocus()) {
    send('focus_command').catch(() => {})
  }
  // WebKit can complete a native resize after the click that opened history.
  requestAnimationFrame(() => {
    if (!plan.monitorId() && widgetView === view && (document.activeElement === document.body || document.activeElement === field))
      field.focus({ preventScroll: true })
  })
}
function idleWidget() {
  return state?.state === 'idle' && !voice?.open && !currentReq
}
function fold() {
  if (!idleWidget()) return setWidgetView('compact')
  setWidgetView('pebble')
}
function leaveBar() {
  clearTimeout(restTimer)
  if (!floating || widgetView !== 'compose' || !idleWidget() || $('#goal').value) return
  restTimer = setTimeout(() => {
    if (!idleWidget() || widgetView !== 'compose' || $('#goal').value || $('.instrument').matches(':hover'))
      return
    setWidgetView('rest')
    foldTimer = setTimeout(() => {
      if (widgetView === 'rest' && !$('.instrument').matches(':hover') && idleWidget()) fold()
    }, 30000)
  }, 2500)
}
function compose(native = false) {
  if (floating) setWidgetView(state?.prefs.onboarded === false ? 'welcome' : 'compose', native)
  focusCommand()
}
async function dismissIntro() {
  if (!floating || state.prefs.onboarded) return
  await send('dismiss_intro')
  await refresh()
}
function showControls() {
  setWidgetView('controls')
  $('#goal').focus({ preventScroll: true })
}
function workStatus(activity = 'Working') {
  statusStep = plain(activity)
  if (state && state.state === 'idle') state.state = 'running'
  renderStatus()
}
function minimizeForTask(activity) {
  if (!floating) return
  compactResult = ''
  compactError = false
  permissionIssue = ''
  lastPillWidth = 0
  setWidgetView('compact', true)
  workStatus(activity)
}
async function restoreFeed() {
  const version = feedVersion
  const saved = await send('conversation')
  if (version !== feedVersion) return
  const restored = (saved || []).filter((t) => !seenPrompts.has(t.id) && !seenResults.has(t.id))
  feedItems = [
    ...restored.flatMap((t) => [
      { kind: 'user', text: t.goal, id: t.id },
      { kind: t.error ? 'error' : 'assistant', text: t.text, via: t.via, trace: t.trace, id: t.id },
    ]),
    ...feedItems,
  ].slice(-60)
  renderFeed()
  if (widgetView === 'expanded') scrollToReply()
}
function showChats(index) {
  chats = index
  const picker = $('#chat-picker')
  picker.innerHTML = index.chats.map((chat) => option(chat.id, chat.title)).join('')
  picker.value = String(index.active)
  renderStatus()
}
async function refreshChats() {
  const version = feedVersion
  const index = await send('chat_index')
  if (version === feedVersion) showChats(index)
}
async function changeChat(action, id) {
  if (action === 'new_chat' && floating) await endVoice()
  await send(action, id === undefined ? {} : { id })
}
let feedFrame = 0,
  lastMicIcon = ''
function renderFeedDeferred() {
  // Opening the conversation renders it. A hidden one must not rebuild its
  // images on every partial transcript while the same view carries call audio.
  if (!floating || widgetView !== 'expanded') return
  if (feedFrame) return
  feedFrame = requestAnimationFrame(() => {
    feedFrame = 0
    renderFeed()
  })
}
// Only a request that is still known in full can go back into the field.
function editButton(id) {
  return id && id === lastRequest?.id && !lastRequest.pointOnly && !/\[(?:private|address)\]/.test(lastRequest.goal)
    ? `<button type="button" class="soft" data-action="edit-request" data-request="${safe(id)}">Edit request</button>`
    : ''
}
// A sign-in or model problem is fixed in Connections, where a pending sign-in can be cancelled.
const connectionsButton = (text) =>
  /\b(?:in|to) Connections\b|connection change|sign-in/i.test(text)
    ? '<button type="button" class="soft" data-action="connections">Open Connections</button>'
    : ''
const activityButton = (text) =>
  safetyStopMessage(text)
    ? '<button type="button" class="soft" data-action="open-activity">Open Activity</button>'
    : ''
const widgetCheckButton = (text) =>
  /\b(?:accessibility|input monitor(?:ing)?|screen (?:access|recording|capture)|execution model|model timed out|voice setup timed out)\b/i.test(
    text,
  )
    ? '<button type="button" class="soft" data-action="check-hover">Check Hover</button>'
    : ''
function renderFeed() {
  if (!floating) return
  if (feedFrame) {
    cancelAnimationFrame(feedFrame)
    feedFrame = 0
  }
  const el = $('#widget-feed')
  if (!el) return
  if (widgetView === 'expanded') updatePrompt()
  const atEnd = el.scrollHeight - el.scrollTop - el.clientHeight < 32
  el.innerHTML = feedItems.length
    ? feedItems
        .map((item) => {
          if (item.kind === 'step') {
            const msText = item.ms ? `<b>${Math.round(item.ms)} ms</b>` : ''
            const edit = item.phase === 'stopped' ? editButton(item.id) : ''
            const heard = item.heard ? ` <small class="heard-line">· Heard “${safe(plain(item.heard))}”</small>` : ''
            return `<div class="feed-step" data-phase="${safe(item.phase)}"><span>${item.firecrawl ? fireIcon : ''}${safe(plain(item.text))}${heard}</span>${msText}</div>${edit && `<div class="feed-actions">${edit}</div>`}`
          }
          const media = /^data:image\/(?:png|jpeg|webp);base64,/.test(item.image || '')
            ? `<div class="feed-media"><img src="${safe(item.image)}" alt="Generated image"><button type="button" class="soft feed-open-tab" data-action="open-asset">Open in Studio</button></div>`
            : ''
          const driveBtn =
            item.needsDrive && pendingPreview?.id === item.id
              ? `<div class="feed-actions"><button type="button" class="primary feed-btn" data-action="drive-rerun" data-preview="${safe(item.id)}">Run with Safety</button></div>`
              : ''
          const productBtn = item.listing
            ? `<div class="feed-actions"><button type="button" class="soft feed-btn" data-action="open-product" data-listing="${safe(item.listing)}">Open listing</button></div>`
            : ''
          const others = item.alternatives?.length
            ? `<div class="other-picks">${item.alternatives.map((p) => `<button type="button" data-action="open-product" data-listing="${safe(p.url)}"><span>${safe(p.name)}</span><b>${safe(p.price || '')} ${p.stars ? '· ' + safe(p.stars) + '/5' : ''}</b>${icon('arrow-square-out')}</button>`).join('')}</div>`
            : ''
          const fixes =
            item.kind === 'error'
              ? editButton(item.id) +
                activityButton(item.text) +
                connectionsButton(item.text) +
                widgetCheckButton(item.text)
              : ''
          const editBtn = fixes && `<div class="feed-actions">${fixes}</div>`
          const tabBtn =
            !media && item.tab
              ? `<div class="feed-actions"><button type="button" class="soft feed-btn" data-open-tab="${safe(item.tab)}">Open ${safe(item.tab)}</button></div>`
              : ''
          const hint = item.kind === 'error' ? desktopHint(item.text) : ''
          const speaker = item.speech
            ? ` role="group" aria-label="${item.kind === 'user' ? 'Your voice' : 'Hover reply'}"`
            : ''
          let text
          if (item.kind === 'assistant') {
            const clean = plain(item.text)
            if (item._mdText !== clean) {
              item._mdText = clean
              item._mdHtml = renderMarkdown(clean)
            }
            text = `<div class="markdown-message">${item._mdHtml}</div>`
          } else {
            text = `<p>${safe(plain(item.text))}</p>`
          }
          return `<div class="feed-msg ${safe(item.kind)}"${speaker}>${item.via ? routeNote(item.via, item.trace) : ''}${item.interrupted ? '<small>Interrupted</small>' : ''}${text}${hint ? `<div class="stop-help">${safe(hint)}</div>` : ''}${media}${driveBtn}${productBtn}${others}${editBtn}${tabBtn}</div>`
        })
        .join('')
    : `<div class="feed-empty">Ask a question, speak with the mic, or run any desktop or Studio action.</div>`
  if (atEnd || ['user', 'error'].includes(feedItems.at(-1)?.kind)) {
    el.scrollTop = el.scrollHeight
    const top = el.scrollTop
    // Decoding a generated image can resize the message after the first paint.
    // Keep the latest result in view unless the reader has scrolled away.
    for (const image of el.querySelectorAll('img')) {
      if (!image.complete)
        image.addEventListener(
          'load',
          () => {
            if (image.isConnected && el.scrollTop >= top - 10) el.scrollTop = el.scrollHeight
          },
          { once: true },
        )
    }
  }
}
function pushFeed(item) {
  if (!floating) return
  feedItems.push(item)
  if (item.image) {
    const images = feedItems.filter((entry) => entry.image)
    for (const older of images.slice(0, -6)) {
      delete older.image
      older.text = 'Earlier Studio preview released.'
    }
  }
  if (feedItems.length > 60) feedItems = feedItems.slice(-60)
  if (['assistant', 'error'].includes(item.kind) || item.phase === 'stopped') {
    compactResult = plain(item.summary || item.text)
    compactError = item.kind === 'error'
    renderStatus()
  }
  renderFeed()
}
function speechInFeed(event) {
  const prior = feedItems.at(-1)
  if (event.type === 'turn' || event.type === 'interrupt') {
    if (prior?.speech && finishSpeech(prior, event.type)) renderFeed()
    return
  }
  const line = voiceLine(event)
  if (!line) return
  if (line.role === 'tool') {
    if (line.access) {
      if (event.receipt === 'screen_context' && widgetView === 'compact') setWidgetView('expanded')
      renderAccess(line.text)
    }
    if (
      ['generate_image', 'run_desktop_task'].includes(event.name) &&
      ['studio', 'generated'].includes(event.receipt)
    )
      return
    pushFeed({
      kind: 'step',
      firecrawl: line.firecrawl,
      phase: line.tone === 'stopped' ? 'stopped' : 'voice',
      text: line.text,
      ...(line.heard ? { heard: line.heard } : {}),
    })
    return
  }
  const kind = line.role === 'user' ? 'user' : 'assistant'
  if (reviseSpeech(feedItems, line, event.id)) {
    if (kind === 'assistant' && prior?.segment === line.segment) compactResult = plain(line.text)
    if (line.final) renderFeed()
    else renderFeedDeferred()
    return
  }
  if (
    !line.segment &&
    prior?.speech &&
    !prior.segment &&
    prior.session === event.id &&
    !prior.final &&
    prior.kind === kind &&
    !line.final
  ) {
    prior.text += line.text
    if (kind === 'assistant') compactResult = plain(prior.text)
    renderFeedDeferred()
  } else pushFeed({ kind, speech: true, session: event.id, ...line })
}
const desktopReady = () => desktopAccess(state.permissions).ready
const revealButton =
  '<button type="button" class="soft" data-action="reveal-app" title="Select the running copy in Finder">Show Hover</button>'
function permissionButtons(steps) {
  return steps
    .map(
      ([key, label]) =>
        `<button type="button" class="soft" data-perm="${key}">${label} ${icon('arrow-square-out')}</button>`,
    )
    .join('')
}
const chooseModelButton =
  '<button type="button" class="primary" data-action="connections">Choose a model</button>'
const enableScreen = '<button type="button" class="primary" data-action="enable-screen">Share text</button>'
function renderAccess(errorText = '') {
  if (!state) return
  if (main) {
    const prompt = accessPrompt(state, '', true)
    $('#access-hint').textContent = prompt.hint
    $('#access-steps').innerHTML = prompt.enable
      ? enableScreen
      : desktopReady()
        ? `<span class="access-ready">${icon('check-circle')} Ready</span>`
        : permissionButtons(prompt.steps) + (prompt.reveal ? revealButton : '')
    $('#model-hint').textContent = state.keychain_wait
      ? 'Waiting for system credential store access. Check for a macOS Keychain prompt behind other windows.'
      : state.needs || ''
    return
  }
  if (!floating) return
  const banner = $('#widget-banner')
  const setup = widgetView === 'setup'
  if (errorText) permissionIssue = accessPrompt(state, errorText).label ? errorText : ''
  const prompt = accessPrompt(state, permissionIssue, setup)
  if (!prompt.label && permissionIssue) {
    permissionIssue = ''
    if (compactError) {
      compactError = false
      compactResult = 'Access ready · Edit request'
    }
  }
  // Access comes first in setup. A model that cannot answer comes next.
  const keychainWait = !!state.keychain_wait && !prompt.label
  const needsModel = !!state.needs && !prompt.label && !keychainWait
  banner.hidden = !setup && ((!prompt.label && !needsModel && !keychainWait) || widgetView !== 'expanded')
  if (banner.hidden) return
  // The voice session holds a settings read lock. Ending it is separate
  // from granting access and never replays a previous request.
  const locked = prompt.enable && voice?.open
  const hint = locked
    ? 'Screen reading is off. End the call to choose what to share.'
    : keychainWait
      ? 'Waiting for system credential store access. Check for a macOS Keychain prompt behind other windows.'
      : needsModel ? state.needs : prompt.hint
  const quitBtn = '<button type="button" class="soft" data-action="quit">Quit Hover</button>'
  const buttons = locked
    ? '<button type="button" class="primary" data-action="end-for-setup">End call and set up</button>'
    : keychainWait
      ? ''
      : prompt.enable
        ? enableScreen + '<button type="button" class="soft" data-action="screen-options">Image settings</button>'
        : needsModel
          ? chooseModelButton
          : permissionButtons(prompt.steps) +
            (prompt.reveal ? revealButton : '') +
            (prompt.restart ? quitBtn : '')
  banner.innerHTML = `<span>${safe(hint)}</span><div class="banner-actions">${buttons}${setup ? '<button type="button" class="soft" data-action="compose">Done</button>' : ''}</div>`
}
// First-run steps end at the bar, or at the model choice when nothing can answer yet.
function finishSetup() {
  if (state.needs) setWidgetView('setup')
  else compose()
}
async function chooseMode(mode, setup = false) {
  if (preferenceChange || (mode === state.mode && !setup)) return
  preferenceChange = send('mode', { mode, setup }).then(refresh)
  renderStatus()
  try {
    await preferenceChange
    if (floating && ['welcome', 'setup', 'controls'].includes(widgetView)) setup ? finishSetup() : compose()
    if (main && setup) $('#goal').focus({ preventScroll: true })
  } finally {
    preferenceChange = null
    renderStatus()
  }
}
async function chooseModel(field, choice) {
  if (preferenceChange || (floating ? voice?.open : connected) || state.state !== 'idle')
    throw new Error('Finish the current task or call before changing the model.')
  const now = field === 'vessel' ? executionChoice(state.prefs)
    : field === 'model' ? state.prefs[state.prefs.vessel + '_model'] : state.prefs[field]
  if (choice === now && (field !== 'model' || executionChoice(state.prefs) === state.prefs.vessel)) return
  preferenceChange = send('select_model', { field, choice, expected: state.settings_id }).then(refresh)
  renderStatus()
  try {
    await preferenceChange
  } finally {
    preferenceChange = null
    renderStatus()
    if (floating) {
      $('#widget-planner').value = executionChoice(state.prefs)
      $('#widget-voice').value = state.prefs.voice
      waylandSelects?.sync()
    }
  }
}
const canPickModel = (p) => hasModelChoice(p) && (!p.local_only || p.vessel === 'local')
function showModelPicker() {
  if (!canPickModel(state.prefs) || preferenceChange ||
      state.state !== 'idle' || (floating ? voice.open : connected)) return
  if (floating) setWidgetView('expanded')
  const expected = state.settings_id
  const unchanged = () => {
    if (expected !== state.settings_id) throw Error('Settings changed. Reopen the model picker.')
  }
  modelPicker($('#dialog'), state.prefs, () => {
    unchanged()
    return send('list_models', { expected })
  }, (field, choice) => {
    unchanged()
    return chooseModel(field, choice)
  })
}
const modeHints = {
  dry_run: 'I’ll show you where I’d click.',
  guide: 'I’ll point to the next step. You click.',
  drive: 'I’ll ask before sensitive actions.',
  yolo: 'I’ll act without asking. Press Esc twice to stop.',
  background: 'Research and chat without desktop control.',
}
function notify(message, error = false) {
  const text = plain(message)
  if (floating && error) {
    renderAccess(text)
    pushFeed({ kind: 'error', text })
    if (widgetView === 'compact' || widgetView === 'expanded') return
  }
  const n = $('#notice')
  if (!n) return
  n.textContent = text
  n.title = n.textContent
  n.classList.toggle('error', error)
  n.hidden = false
  clearTimeout(noticeTimer)
  noticeTimer = setTimeout(
    () => {
      n.hidden = true
    },
    error ? 5500 : 3200,
  )
}
async function protect(b, fn) {
  if (b) b.disabled = true
  let ok = false
  try {
    const result = await fn()
    ok = true
    return result
  } catch (error) {
    notify(error, true)
  } finally {
    if (b && !(ok && b.classList.contains('clear-chat')))
      b.disabled = b.dataset.use
        ? $('#planner').value === b.dataset.use
        : b.id === 'vessel' && !!(state?.prefs.local_only || connected || state?.state !== 'idle')
  }
}
function ask(title, body, action) {
  return new Promise((resolve) => {
    const d = $('#dialog')
    if (!d || d.open) return resolve(false)
    d.returnValue = ''
    d.innerHTML = `<form method="dialog"><h2 id="confirmation-title">${safe(title)}</h2><p class="dialog-detail">${safe(body)}</p><div class="button-row"><button class="soft push" value="no" autofocus>Cancel</button><button class="primary" value="yes">${safe(action)}</button></div></form>`
    d.setAttribute('aria-labelledby', 'confirmation-title')
    d.onclose = () => {
      d.removeAttribute('aria-labelledby')
      d.replaceChildren()
      resolve(d.returnValue === 'yes')
    }
    d.showModal()
  })
}
function activeWatch() {
  const id = plan.watchId()
  return state?.state === 'running' && (!currentReq || currentReq === id) ? id : null
}
function activeMonitor() {
  const monitor = plan.monitor()
  return state?.state === 'running' && (!currentReq || currentReq === monitor?.req_id) ? monitor : null
}
let monitorSelection = null
let areaWatch = null
function localVoiceWatch(allowPending = false) {
  const monitor = activeMonitor()
  const pending = allowPending && areaWatch?.pending && areaWatch.id === currentReq
  const visual = monitor?.visual === true && state.prefs.pixels &&
    ['Visual changes', 'First visual change', 'Quiet'].includes(monitor.watchMode || (pending && areaWatch.watchMode))
  const layout = monitor?.layout === true && monitor.watchMode === 'Layout changes' && !pending
  if (!(visual || layout || (monitor?.layout === true && monitor.watchState)) ||
      monitor.req_id !== currentReq || connected || voiceStarting || preferenceChange ||
      state.mode !== 'drive' || !state.prefs.local_only || !state.prefs.screen || !plan.watchSeconds()) return null
  if (pending && (!monitor.areaRevision || areaWatch.revision === monitor.areaRevision)) return areaWatch
  return areaWatch?.id === currentReq && areaWatch.target === monitor.watchState && !areaWatch.pending &&
    areaWatch.revision === monitor.areaRevision && areaWatch.watchMode === monitor.watchMode ? areaWatch : null
}
function updatePlan(kind, payload) {
  if (kind === 'plan_progress' && areaWatch && payload.req_id === areaWatch.id &&
      areaWatch.retired.has(payload.areaRevision)) return
  if (plan.update(kind, payload)) renderStatus()
}
function renderArea(monitor) {
  const picker = $('#monitor-area')
  if (areaWatch && areaWatch.id !== plan.monitorId()) areaWatch = null
  const revision = (monitor?.visual === true || monitor?.layout === true) && monitor.areaRevision
  const region = monitor?.layout === true ? monitor.layoutRegion : monitor?.visualRegion
  const verified = typeof revision === 'string' && revision.length > 0
  if (verified && areaWatch?.revision !== revision) {
    const retired = areaWatch?.retired || new Set()
    if (areaWatch) retired.add(areaWatch.revision)
    const sameArea = areaWatch && areaWatch.region === region && areaWatch.target === monitor.watchState && !areaWatch.pending
    if (!sameArea) {
      monitorSelection = null
      picker.open = false
    }
    areaWatch = { id: monitor.req_id, revision, retired, region, target: monitor.watchState, watchMode: monitor.watchMode, pending: false,
      scope: sameArea ? areaWatch.scope : revision }
  }
  picker.hidden = !verified || (floating && widgetView !== 'expanded')
  if (!areaWatch) picker.open = false
  for (const button of all('#monitor-area button')) {
    const selected = verified && button.dataset.area === (region ?? 'whole window')
    button.setAttribute('aria-pressed', String(selected))
    button.disabled = picker.hidden || areaWatch.pending
  }
}
function markMonitorPending(watch, kind) {
  watch.pending = kind
  monitorSelection = null
  renderStatus()
}
function steerVisualArea(area) {
  return steerMonitor({ area })
}
function agentCheckpoint(payload) {
  const input = $('#agent-edit'), button = $('#agent-correct')
  if (payload.closed ? button.nonceId !== payload.nonce : lastRequest?.id !== payload.req_id) return
  if (!payload.closed && button.nonceId === payload.nonce) return
  const resume = $('.resume')
  resume.disabled = false
  button.queued = false
  button.nonceId = payload.closed ? null : payload.nonce
  if (!payload.closed) button.taskId = payload.req_id
  button.textContent = 'Change'
  const delay = payload.finderBack === true && !payload.closed ? payload.finderBackExpires - Date.now() : 0
  input.placeholder = delay > 0 ? 'Change or Go back' : 'Change next step'
  if (delay > 0) setTimeout(() => {
    if (active() && !button.queued) input.placeholder = 'Change next step'
  }, delay)
  input.title = 'Type one constraint, press Enter, then select Resume.'
  input.hidden = button.hidden = !!payload.closed
  fitPill()
  input.value = ''
  input.disabled = false
  button.disabled = true
  let draft = ''
  const active = () => button.nonceId === payload.nonce && lastRequest?.id === payload.req_id
  input.oninput = e => {
    if (!active() || !e.isTrusted || input.disabled) return
    draft = input.value
    const tooLong = new TextEncoder().encode(draft).length > 128
    button.disabled = !draft.trim() || tooLong
    button.textContent = tooLong ? 'Too long' : 'Change'
  }
  input.onkeydown = e => {
    if (!active() || !e.isTrusted || e.key !== 'Enter' || e.isComposing) return
    e.preventDefault()
    if (!e.repeat) return button.onclick(e)
  }
  button.onclick = async e => {
    if (!e.isTrusted || !active() || button.disabled || !draft || draft !== input.value) return
    // Resume is a separate IPC request and could otherwise overtake Change.
    resume.disabled = input.disabled = button.disabled = true
    try {
      await send('correct_agent', { req_id: payload.req_id, nonce: payload.nonce, text: draft })
      if (!active()) return
      draft = input.value = ''
      button.queued = true
      input.title = 'Change queued for the next planner turn.'
      input.placeholder = state.state === 'paused' ? 'Select Resume' : 'Waiting for planner'
      button.textContent = 'Queued'
    } catch (error) {
      if (!active()) return
      input.disabled = button.disabled = false
      button.textContent = 'Retry'
      input.title = typeof error === 'string' && error.includes('Finder') ? error
        : 'Change declined. Use one non-sensitive constraint within 128 UTF-8 bytes.'
      input.focus()
    } finally {
      if (button.nonceId === payload.nonce) resume.disabled = false
    }
  }
}
async function resumeTask() {
  if ($('.resume').disabled) return
  const button = floating && $('#agent-correct')
  const nonce = button?.nonceId
  await send('resume')
  if (nonce && button.nonceId === nonce && button.queued) {
    $('#agent-edit').placeholder = 'Waiting for planner'
  }
}
async function steerMonitor({ area, goal, restore }) {
  const monitor = activeMonitor()
  const watch = areaWatch
  if (!watch || watch.pending || (monitor?.visual !== true && monitor?.layout !== true) || monitor.req_id !== watch.id ||
      monitor.areaRevision !== watch.revision || (goal ? !monitor.watchState :
        $('#monitor-area').hidden || area === (watch.region ?? 'whole window'))) return
  const picker = $('#monitor-area')
  if (picker.open) {
    picker.querySelector('summary').focus({ preventScroll: true })
    picker.open = false
  }
  markMonitorPending(watch, goal ? 'state' : 'area')
  try {
    if (goal) await send('steer_watch', { id: watch.id, revision: watch.revision, goal })
    else if (restore) await send('watch_restore_window', { id: watch.id, revision: watch.revision, settings: state.settings_id })
    else await send('steer_visual_area', { id: watch.id, revision: watch.revision, area })
    return true
  } catch (error) {
    if (areaWatch !== watch) return
    watch.pending = false
    renderStatus()
    if (activeMonitor()?.areaRevision === watch.revision) notify(error, true)
  }
}
function renderMonitor() {
  const id = plan.monitorId()
  if (id && (state?.state === 'idle' || (currentReq && currentReq !== id))) plan.finish(id)
  const monitor = activeMonitor()
  renderArea(monitor)
  const following = monitor?.following === true
  const tracked = monitor?.visual === true || monitor?.layout === true
  if (monitorSelection?.field === 'recentChanges') {
    if (!tracked) monitorSelection = null
  } else if (tracked && monitorSelection?.lastChange !== monitor.lastChange) monitorSelection = null
  const windowNumber = following ? monitor.windowNumber : null
  if (!monitor || monitor.req_id !== monitorSelection?.id || windowNumber !== monitorSelection?.windowNumber)
    monitorSelection = null
  const timer = $('#follow-time')
  timer.hidden = !following && !tracked
  timer.textContent = tracked
    ? `${plan.summary()} · ${monitor.remainingSeconds}s left`
    : following ? `Following · Window ${windowNumber} · ${monitor.remainingSeconds}s left · Local only` : ''
  $('#monitor').hidden = !monitor
  for (const button of all('.monitor-action')) button.hidden = !monitor
  const autoField = tracked ? 'lastChange' : following ? 'overview' : null
  const field = monitorSelection?.field || (!floating || widgetView === 'expanded' ? autoField : null)
  const value = field === 'help' ? monitorHelp(tracked) : field && monitor[field]
  const fallback = tracked ? monitor.detail : 'Waiting for a verified window layout.'
  const answer = typeof value === 'string' && value.trim() ? value : fallback
  const output = $('#monitor-answer')
  const pending = areaWatch?.pending === 'state' ? 'Updating watch target…' : 'Updating watch area…'
  const text = tracked && areaWatch?.pending ? pending : field ? answer : ''
  if (output.textContent !== text) output.textContent = text
  for (const button of all('#monitor [data-monitor]')) {
    if (button.dataset.monitor === 'recentChanges') button.hidden = !tracked
    button.setAttribute('aria-pressed', String(button.dataset.monitor === field))
  }
}
function monitorHelp(tracked) {
  const prompts = ['What changed?', 'What am I looking at?']
  if (tracked) prompts.push('What changed recently?')
  if (main && activeMonitor()?.canLocateChange === true && localVoiceWatch()) prompts.push('Where did it change?')
  if (main && activeMonitor()?.focusable === true && localVoiceWatch()) prompts.push('Watch only there')
  if (main && activeMonitor()?.canRestoreWindow === true && localVoiceWatch()) prompts.push('Watch the whole window again')
  if (plan.watchSeconds()) prompts.push('How long is left?', 'What are you watching?')
  if (!$('#monitor-area').hidden) prompts.push('Watch the top right instead')
  return [...prompts, 'Stop'].join(' · ')
}
function showMonitor(field) {
  const monitor = activeMonitor()
  if (!monitor || !['overview', 'lastChange', 'recentChanges', 'help'].includes(field)) return
  if ((monitor.visual === true || monitor.layout === true) && areaWatch?.pending) return false
  if (field === 'recentChanges' && monitor.visual !== true && monitor.layout !== true) {
    notify('Recent changes are available during a local layout or visual watch.')
    return false
  }
  monitorSelection = {
    id: monitor.req_id, field,
    lastChange: field === 'recentChanges' ? undefined : monitor.lastChange,
    windowNumber: monitor.following === true ? monitor.windowNumber : null,
  }
  renderMonitor()
}
function stopTask() {
  if (plan.finish(plan.monitorId())) renderStatus()
  return send('stop')
}
function updateWatchButton(button, live) {
  const steerable = !!activeWatch() || !!activeMonitor()?.watchState
  button.hidden = !steerable && (state.state !== 'idle' || !!live)
  button.title = steerable ? 'Change watch target' : 'New request'
  button.setAttribute('aria-label', button.title)
}
function updatePrompt() {
  const field = $('#goal')
  if (activeWatch() && plan.pairWatch()) field.placeholder = plan.textWatch()
    ? 'Watch for the text Ready or the text Failed instead' : 'Watch for the Ready button or the Retry link instead'
  else if (activeWatch()) field.placeholder = plan.textWatch() ? 'Watch for the text Ready instead' : 'Watch for the Preview button instead'
  else if (activeMonitor()?.watchState) field.placeholder = 'Watch for sync failure instead'
  else if (activeMonitor()) field.placeholder = 'Ask about this window locally'
  else if (main && consoleTask?.findToken) field.placeholder = 'Actually, look for … instead'
  else if (main && consoleTask?.nonce) field.placeholder = 'Change next step: Actually, … then press Enter'
  else if (main) field.placeholder = 'What would you like to do?'
  else field.placeholder = widgetView === 'expanded' && feedItems.length ? 'Follow up' : 'Ask anything'
}
function renderStatus() {
  if (!state) return
  updatePrompt()
  renderMonitor()
  const status = state.state || 'idle'
  const live = floating ? voice?.open : connected
  document.body.dataset.status = status
  document.body.classList.toggle('using-firecrawl', !!fireTask && status === 'running')
  document.body.classList.toggle('live', !!live)
  document.body.classList.toggle('voice-starting', main && !!voiceStarting && !live)
  const setupStatus =
    floating && widgetView === 'setup' && (accessPrompt(state, '', true).label || (state.needs && 'Set up a model'))
  const starting = main && !!voiceStarting && !live
  const msg =
    {
      idle: starting
        ? 'Starting voice'
        : live
          ? voiceText || 'Voice on'
          : state?.keychain_wait
            ? 'Waiting for keychain'
            : setupStatus || (state?.needs ? 'Set up a model' : 'Ready'),
      review: 'Review action',
      paused: 'Paused by input',
      running: (floating && widgetView === 'compact' && !areaWatch?.pending && plan.watchDetail()) || plan.summary() || statusStep || 'Working',
    }[status] || 'Ready'
  const compact = floating && widgetView === 'compact'
  const showResult = compact && status === 'idle' && !live && !!compactResult
  const line = showResult
    ? compactError && permissionIssue
      ? accessPrompt(state, permissionIssue).label || compactResult
      : compactResult
    : live && (compact || main)
      ? {
          'Ready · speak now': 'Listening',
          'Calibrating microphone': 'Starting',
          'Starting microphone': 'Starting',
          'Connecting to Fish': 'Joining',
        }[msg] || plain(msg)
      : plain(msg)
  const statusLabel = $('.status')
  const monitor = compact && activeMonitor()
  statusLabel.setAttribute('aria-live', monitor?.following === true || monitor?.visual === true || monitor?.layout === true ? 'off' : 'polite')
  if (statusLabel.textContent !== line) statusLabel.textContent = line
  statusLabel.title = status === 'paused' ? 'Task paused. Resume to continue, or Stop to cancel.' : line
  $('.resume').title = 'Continue the paused task'
  const chatBusy = status !== 'idle' || !!preferenceChange
  const activeChat = chats?.chats.find((chat) => chat.id === chats.active)
  $('.new-chat').disabled = chatBusy
  $('#chat-picker').disabled = chatBusy || !!live || (chats?.chats.length || 0) < 2
  $('.clear-chat').disabled = chatBusy || !!live || !(activeChat?.filled || (floating && feedItems.length))
  const chatModel = $('.chat-model')
  chatModel.hidden = !hasModelChoice(state.prefs) || (floating && widgetView !== 'expanded')
  chatModel.disabled = chatBusy || !!live || !canPickModel(state.prefs)
  if (!chatModel.hidden) {
    const label = modelLabel(state.prefs)
    chatModel.querySelector('span').textContent = label
    chatModel.title = `Change model · ${label}`
    chatModel.setAttribute('aria-label', chatModel.title)
  }
  $('.resume').hidden = status !== 'paused'
  const stopBtn = $('.stop')
  if (stopBtn) stopBtn.hidden = status === 'idle'
  for (const el of all('[data-mode]')) {
    el.disabled = !!preferenceChange || status !== 'idle'
    el.setAttribute('aria-pressed', el.dataset.mode === state.mode)
  }
  if (floating) {
    const planner = $('#widget-planner')
    const busy = status !== 'idle' || !!live || !!preferenceChange
    planner.disabled = $('#widget-voice').disabled = busy || state.prefs.local_only
    const voiceLabel = $('#widget-voice-label')
    if (voiceLabel.textContent !== 'Voice' &&
        (widgetView !== 'controls' || busy || state.prefs.local_only || state.prefs.voice !== 'text'))
      voiceLabel.textContent = 'Voice'
    const quickVoice = $('#widget-voice-quick')
    if (quickVoice) {
      const suggested = !busy ? configuredVoice(state.prefs, state.keys) : ''
      quickVoice.hidden = !suggested
      if (suggested) {
        quickVoice.dataset.voiceChoice = suggested
        quickVoice.textContent = 'Enable ' + voices[suggested]
      }
    }
    $('.widget-access').hidden = busy
    const mode = modeName(state.mode)
    const v = state.prefs.vessel
    const model = $('.quick-model')
    const preset = { astra_fast: ['Astra', 'Fast'], sol_ultrafast: ['Sol', 'Ultra'] }[
      executionChoice(state.prefs)
    ]
    const title = state.executor || providers[v]
    model.title = 'Execution model · ' + title
    model.querySelector('span').textContent =
      preset?.[0] ||
      {
        gemini: 'Neon',
        carbon: 'Carbon',
        helium: 'Helium',
        codex: state.prefs.codex_model || 'Codex',
        claude: state.prefs.claude_model || 'Claude',
      }[v] ||
      state.prefs[v + '_model'] ||
      providers[v]
    model.querySelector('small').textContent =
      preset?.[1] || { local: 'Local', codex: 'CLI', claude: 'CLI' }[v] || 'API'
    $('.quick-mode span').textContent = mode
    $('.quick-mode').setAttribute('aria-label', 'Mode · ' + mode)
    $('.quick-mode').classList.toggle('bypass', state.mode === 'yolo')
    const voiceBadge = $('.live-service')
    voiceBadge.hidden = !live || status !== 'idle' || !compact
    voiceBadge.textContent =
      {
        fish: 'Fish Audio',
        fish_realtime: 'Fish Audio',
        gemini: 'Gemini Live',
        gemini4: 'Gemini 4',
        duplex: 'Gemini Duplex',
      }[state.prefs.voice] || ''
    voiceBadge.title = voices[state.prefs.voice] || ''
    if (live && voiceBadge.textContent) {
      const engine = model.querySelector('span').textContent
      model.title = voiceBadge.title + ' · Execution model · ' + title
      model.querySelector('span').textContent = voiceBadge.textContent
      model.querySelector('small').textContent = engine
    }
    $('.mini-end').hidden = !live || status !== 'idle'
    updateWatchButton($('.new-request'), live)
    $('.summary-open').title = showResult ? line : mode + ' · Show conversation'
    $('.mini-status').classList.toggle('issue', showResult && compactError)
    $('.mini-status').hidden = status === 'idle' && !live && !setupStatus && !compact
    $('.instrument').classList.toggle('chat-model-visible', !chatModel.hidden)
    $('.instrument').classList.toggle('listening', !!live && !voice?.muted)
    const hold = $('.hold-talk')
    hold.title = voice?.service === 'duplex'
      ? 'Hold until the action starts. Duplex blocks new actions on mute. Maximum 30 seconds.'
      : 'Hold to talk for up to 30 seconds. Release to mute.'
    hold.hidden = !compact || status !== 'idle' || !voice?.ready || !(voice.muted || voice.hold)
    if (hold.hidden || !voice.hold) releaseTalk?.()
    if (compact) fitPill()
  }
  const mic = $('.mic')
  mic.title = live
    ? 'End voice session'
    : starting ? 'Cancel voice start'
    : state.prefs.voice === 'text'
      ? 'Choose a voice service'
      : 'Start voice'
  mic.setAttribute('aria-label', mic.title)
  if (!live && !starting && state.prefs.voice !== 'text')
    mic.title += ' · ' + voices[state.prefs.voice] + (state.prefs.direct_mic ? ' · Direct input' : '')
  mic.setAttribute('aria-pressed', String(!!live))
  const nextMicIcon = live || starting ? 'phone-disconnect' : 'microphone'
  if (nextMicIcon !== lastMicIcon) {
    lastMicIcon = nextMicIcon
    mic.innerHTML = icon(nextMicIcon)
  }
  if (main) {
    ui.callState(live)
    $('#screen-call-hint').hidden = !live
    $('#model-needed').hidden = (!state.needs && !state.keychain_wait) || !!live || status !== 'idle'
    $('#model-needed strong').textContent = state.keychain_wait ? 'Waiting for keychain' : 'Set up a model'
    $('#model-needed .primary').hidden = !!state.keychain_wait
    $('#setup').hidden = !!state.prefs.onboarded || !!live || status !== 'idle'
    $('#vessel').disabled = !!state.prefs.local_only || !!live || status !== 'idle'
    const duplex = state.prefs.voice === 'duplex'
    const fish = ['fish', 'fish_realtime'].includes(state.prefs.voice)
    $('#mode-hint').textContent =
      status === 'paused'
        ? 'Task paused. Resume to continue, or Stop to cancel.'
        : status === 'review'
          ? 'Review the highlighted action before it runs.'
          : status === 'running'
            ? 'Press Esc twice to stop.'
            : live && (floating ? voice?.muted : muted)
              ? 'Unmute to keep talking or end the call.'
              : live && fish
                ? 'Talk naturally. You can interrupt Fish Audio at any time.'
                : live && duplex
                  ? 'You can speak while Gemini replies.'
                  : modeHints[state.mode]
    $('#model-state').textContent = state.prefs.screen
      ? (state.prefs.pixels
          ? state.permissions.capture ? 'Screen + images' : 'Screen text · Capture off'
          : 'Screen text') +
        (state.prefs.incognito_shield !== false ? ' · Shield on' : '')
      : 'Screen off'
    $('.voice-screen-link span').textContent = $('#model-state').textContent
    for (const link of all('.screen-link')) link.classList.toggle('sharing', !!state.prefs.screen)
  }
  voiceUI?.update()
  waylandSelects?.sync()
}
function ensureWaylandSelects() {
  if (waylandSelects || !state?.wayland || !(floating || main)) return
  waylandSelects = installWaylandSelects({
    selects: affectedWaylandSelects(surface),
    preferDown: true,
    onOpen: ({ rect, desiredHeight }) => {
      if (!floating || widgetView !== 'controls') return
      const bottomMargin = 42
      const height = Math.min(520, Math.max(232, Math.ceil(rect.bottom + 4 + desiredHeight + bottomMargin)))
      send('resize_widget', { view: 'controls', height }).catch(() => {})
      return { viewportHeight: height, bottomMargin }
    },
    onClose: ({ restore }) => {
      if (!floating || !restore || widgetView !== 'controls') return
      send('resize_widget', { view: 'controls' }).catch(() => {})
    },
  })
}
const focusChoice = (selector) =>
  waylandSelects ? waylandSelects.focus(selector) : $(selector)?.focus({ preventScroll: true })
function renderSettings(data) {
  if (main && data.settings_recovery && !state?.settings_recovery)
    notify('Saved settings could not be read. Device only is on. Review Connections before saving. Hover will back up the original file.', true)
  const waitingForGrant = floating && widgetView === 'setup' && state && (!desktopReady() || !!state.needs)
  if (data.mode && data.mode !== 'dry_run' && pendingPreview) {
    pendingPreview = null
    renderFeed()
  }
  state = { ...state, ...data }
  ensureWaylandSelects()
  applyTheme(data.appearance)
  const { prefs: p, keys: k, cost } = state
  if (floating) document.body.classList.toggle('native-glass', !!state.native_glass)
  if ('voice_active' in data) connected = !!data.voice_active
  const decision = p.reflex && k.google
  if (floating) {
    if (data.widget_width && document.activeElement !== $('#bar-width')) {
      $('#bar-width').value = String(data.widget_width)
      $('.width-setting output').textContent = data.widget_width
    }
    $('#widget-planner').value = executionChoice(p)
    $('#widget-voice').value = p.voice
    waylandSelects?.sync()
  }
  if (main) {
    $('.voice-label').textContent = voices[p.voice]
    $('#vessel').value = executionChoice(p)
    waylandSelects?.sync()
    $('#code-provider').textContent = 'Send to ' + providers[p.vessel]
    $('#reflex-label').textContent = decision ? 'Decision 2' : 'Model targeting'
    $('.reflex-link').classList.toggle('on', !!decision)
    const launcher = $('.float-launch')
    if (state.shortcut) launcher.setAttribute('aria-keyshortcuts', state.shortcut)
    else launcher.removeAttribute('aria-keyshortcuts')
    $('#hotkey').textContent = (state.shortcut || 'Tray')
      .replace('Alt+', navigator.platform.includes('Mac') ? '⌥ ' : 'Alt ')
      .replace('+', ' ')
    $('#fire-status').textContent = k.firecrawl ? 'Firecrawl · Key available' : 'Connect Firecrawl'
    $('#memory-mode').textContent = p.embedding
      ? 'Local storage · Google embeddings'
      : 'Stored on this device'
    $('#price').textContent = cost?.[2] || 0 ? '$' + cost[2].toFixed(6) : '$0.00'
    $('#usage').textContent = cost?.[0]
      ? cost[0].toLocaleString() + ' in · ' + cost[1].toLocaleString() + ' out'
      : 'No recorded calls'
    ui.workspace(!!p.workspace && !p.local_only)
    ui.config.render(state)
  } else if (!elapsed) {
    $('.latency span').textContent = decision ? 'Decision 2' : 'Model targeting'
  }
  renderAccess()
  renderStatus()
  if (waitingForGrant && state.prefs.screen && desktopReady() && !state.needs) compose()
  if (floating && widgetView === 'welcome' && p.onboarded) compose()
  if (main && data.shortcut_fallback && !shortcutNoticed && !data.smoke) {
    shortcutNoticed = true
    const activeShortcut = state.shortcut
      ? state.shortcut.replace('Alt+', navigator.platform.includes('Mac') ? 'Option+' : 'Alt+')
      : 'the menu bar icon'
    notify('Default shortcut is used by another app. Use ' + activeShortcut + ' to open Hover.')
  }
}
async function refresh() {
  const serial = ++snapshotId
  const data = await send('snapshot')
  if (serial === snapshotId) renderSettings(data)
}
async function save(patch, expected = state.settings_id) {
  await send('prefs', { expected, draft: { ...state.prefs, ...patch } })
  await refresh()
}
function showConsole(tab, panel) {
  return send('show', { surface: 'console', tab, panel })
}
let restartingFishVoice
function endVoice() {
  // Stop also owns the gap between the old and replacement Fish calls.
  restartingFishVoice?.abort()
  return voice.end()
}
function muteVoice() {
  return restartingFishVoice ? endVoice() : voice.toggleMute()
}
async function restartFishVoice(id, next) {
  if (restartingFishVoice) throw Error('A voice change is already in progress.')
  const previous = state.prefs
  if (!voice.open || voice.id !== id || !fishService(previous.voice)) throw Error('The Fish Audio call has ended.')
  const { signal } = (restartingFishVoice = new AbortController())
  const muted = !!(voice.muted || voice.hold || voice.changingMute)
  releaseTalk?.()
  const setVoice = (from, to) => send('set_fish_voice', { service: previous.voice, previous: from, voice: to })
  const start = async (prefs) => {
    signal.throwIfAborted()
    await voice.start(prefs, navigator.platform.includes('Mac'), muted)
    for (let i = 0; i < 30 && voice.open && !voice.ready; i++) await new Promise(resolve => setTimeout(resolve, 100))
    signal.throwIfAborted()
    if (!voice.ready) throw Error('The Fish Audio call did not reconnect.')
  }
  let stopped = false
  let changed = false
  try {
    if (next === previous.fish_voice) {
      notify('That is already your default Fish voice.')
      return
    }
    voiceText = 'Switching Fish voice'
    renderStatus()
    await voice.end()
    signal.throwIfAborted()
    stopped = true
    await setVoice(previous.fish_voice, next)
    changed = true
    await refresh()
    await start(state.prefs)
    notify('Fish Audio reconnected. Voice saved as default.')
  } catch (error) {
    if (stopped && !signal.aborted) {
      try {
        if (voice.open) await voice.end()
        if (changed) await setVoice(next, previous.fish_voice)
        await refresh()
        await start(state.prefs)
      } catch (recovery) {
        throw Error('Could not restore the previous Fish call: ' + (recovery?.message || recovery))
      }
    }
    throw error
  } finally {
    restartingFishVoice = null
  }
}
// The console cannot see a call until the provider answers. Say that it is
// starting, and never let an impatient second click hang up a call.
async function consoleVoice() {
  if (voiceStarting && performance.now() - voiceStarting < 800) return
  const want = connected || voiceStarting ? 'end' : 'start'
  const at = want === 'start' ? performance.now() : 0
  voiceStarting = at
  renderStatus()
  try {
    await send('voice_toggle', { want })
  } finally {
    if (voiceStarting === at) voiceStarting = 0
    renderStatus()
  }
}
async function toggleVoice(want) {
  if (floating && want === 'start' && voice.open) return
  if (floating && want === 'end') {
    voiceTurn++
    return endVoice()
  }
  if (floating && restartingFishVoice) return endVoice()
  if (preferenceChange) await preferenceChange
  const p = state.prefs
  if (
    p.voice === 'text' ||
    (p.voice === 'fish' && (!p.agent_id || !state.keys.fish)) ||
    (p.voice === 'fish_realtime' && !state.keys.fish) ||
    (googleVoice(p.voice) && !state.keys.google)
  ) {
    if (main) await voiceUI.choose()
    else if (p.voice === 'text' && !p.local_only) {
      showControls()
      $('#widget-voice-label').textContent = 'Pick a voice, then press the mic'
      focusChoice('#widget-voice')
    } else
      await showConsole('connections', googleVoice(p.voice) || p.voice === 'fish_realtime' ? 'keys' : 'voice')
    return
  }
  if (main) return consoleVoice()
  if (voice.open) await voice.end()
  else {
    const turn = ++voiceTurn
    await dismissIntro()
    // A cancel or a second start can arrive while the first is still saving.
    if (turn !== voiceTurn) return
    compactResult = ''
    compactError = false
    permissionIssue = ''
    if (widgetView !== 'expanded') setWidgetView('compact')
    await voice.start(p, navigator.platform.includes('Mac'))
  }
}
function started({ req_id: id, goal, desktop, widget, pointOnly }) {
  if (!id || seenResults.has(id) || seen(seenPrompts, id)) return
  plan.start(id)
  renderMonitor()
  clearTimeout(noticeTimer)
  $('#notice').hidden = true
  if (floating) {
    if (desktop) minimizeForTask()
    else if (widget) {
      setWidgetView('expanded', true)
      workStatus()
    }
    elapsed = 0
    const chip = $('.latency')
    chip.disabled = true
    chip.onclick = null
    chip.removeAttribute('aria-expanded')
    chip.title = 'Timing appears after a target is selected.'
    $('.compact-timing').hidden = true
    $('.instrument').classList.remove('breakdown')
    $('.segments').hidden = true
    $('.latency span').textContent = state?.prefs.reflex && state.keys.google ? 'Decision 2' : 'Model'
  }
  if (pointOnly && submitted?.id === id) submitted = null
  lastRequest = pointOnly ? { id, pointOnly } : submitted?.id === id ? submitted : { id, goal }
  pendingPreview = null
  statusStep = 'Working'
  if (main) ui.answer('')
  else pushFeed({ kind: 'user', text: goal, id })
}
function failed(id, message) {
  if (seen(seenResults, id)) return
  if (plan.finish(id)) renderStatus()
  if (plain(message) === 'Stopped') {
    if (floating) pushFeed({ kind: 'step', phase: 'stopped', text: 'Stopped', id })
    else if (lastRequest?.id === id && lastRequest.pointOnly) ui.answer('Stopped')
    else if (editButton(id)) ui.answer('Stopped', { errorId: id, fixes: editButton(id) })
    return
  }
  // The console already has a terminal error row in Activity.
  if (main) {
    ui.answer(plain(message), { errorId: id, fixes: editButton(id) + connectionsButton(plain(message)) })
  } else {
    const text = plain(message)
    renderAccess(text)
    pushFeed({ kind: 'error', id, text })
    if (widgetView === 'compact' && !permissionIssue) {
      setWidgetView('expanded')
    } else if (!seenPrompts.has(id) && widgetView !== 'compact' && widgetView !== 'expanded') {
      notify(text)
    }
  }
}
const productPage = (url) =>
  typeof url === 'string' &&
  (/^https:\/\/www\.amazon\.(?:ca|com|co\.uk|com\.au|de|fr|es|it|in|co\.jp)\/dp\/[A-Z0-9]{10}$/.test(url) ||
    (/^https:\/\/www\.bestbuy\.ca\/en-ca\/product\/[A-Za-z0-9][A-Za-z0-9._-]{1,245}\/[0-9]{7,10}$/.test(
      url,
    ) &&
      !url.includes('..')))
function answer(payload) {
  const id = payload?.req_id
  if (seen(seenResults, id)) return
  if (plan.finish(id)) renderStatus()
  if (lastRequest?.id === id && !lastRequest.pointOnly) {
    pendingPreview =
      payload.needs_drive && state.mode === 'dry_run' && !/\[(?:private|address)\]/.test(lastRequest.goal)
        ? lastRequest
        : null
  }
  const text =
    payload.answer ||
    payload.matches?.map((m) => m.body).join('\n') ||
    (payload.saved
      ? 'Memory saved'
      : payload.proposed
        ? payload.message || 'Preview · ' + payload.proposed
        : payload.matches
          ? 'No matching memories'
          : payload.rows
            ? `${payload.rows.length} results ready in Research.`
            : payload.message)
  if (!text && !payload.image) return
  const listing =
    payload.listing_source === 'public_results' && productPage(payload.listing) ? payload.listing : ''
  if (main) {
    if (payload.answer || payload.matches || payload.proposed || payload.image)
      ui.answer(text, { image: payload.image, listing, via: payload.via, trace: payload.trace })
    else notify(text)
  } else {
    pushFeed({
      kind: 'assistant',
      id,
      text: text || 'Done',
      via: payload.via,
      trace: payload.trace,
      listing,
      alternatives:
        listing && Array.isArray(payload.alternatives)
          ? payload.alternatives
              .filter((a) => productPage(a.url) && new URL(a.url).origin === new URL(listing).origin)
              .slice(0, 2)
          : [],
      summary: listing && payload.summary,
      image: payload.image,
      needsDrive: !!payload.needs_drive,
      tab: payload.rows ? 'research' : payload.tab || '',
    })
    if (widgetView === 'compact' && payload.verified === false && !payload.summary && !payload.listing)
      setWidgetView('expanded')
  }
}
let draftWatch = null
let draftTimeWatch = null
let draftMonitor = null
let draftArea = null
let draftLocation = null
let pendingLocation = null
function layoutQuestion(goal) {
  return /^what (?:disappeared|was replaced|came back)[?.!]*$/i.test(goal)
}
function monitorQuestion(goal) {
  if (draftMonitor || plan.monitorId()) {
    if (/^what +can +i +ask[?.!]*$/i.test(goal)) return 'help'
    if (/^any +changes[?.!]*$/i.test(goal)) return 'lastChange'
    if (/^what(?:['’]s| +has)? +changed +so +far[?.!]*$/i.test(goal)) return 'recentChanges'
  }
  if (/^what\s+am\s+i\s+looking\s+at[?.!]*$/i.test(goal)) return 'overview'
  if (/^what\s+changed[?.!]*$/i.test(goal)) return 'lastChange'
  if (/^what\s+changed\s+recently[?.!]*$/i.test(goal)) return 'recentChanges'
  return null
}
function textCorrection(goal, pair) {
  const target = goal.match(/^watch for the text (.+) instead$/i)?.[1]
    ?.replace(/ in the (?:whole window|center|(?:top|bottom)[ -](?:left|center|right)|middle[ -](?:left|right))$/i, '')
  if (!target) return false
  const names = target.split(/ or the text /i)
  if (names.length !== (pair ? 2 : 1) || (pair && names[0].toLowerCase().replace(/ +/g, ' ') === names[1].toLowerCase().replace(/ +/g, ' '))) return false
  return names.every(target => target === target.trim() && /^[\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79}$/u.test(target) &&
    !/(?:^|[^\p{L}\p{N}_])(?:via|then|or|and|appears|instead)(?:$|[^\p{L}\p{N}_])/iu.test(target) &&
    !/ in the |(?:^|[^\p{L}\p{N}_])(?:button|link|checkbox|switch|tab|menu item)$/iu.test(target))
}
// Only canonical state requests cross the local command boundary.
function stateCorrection(goal) {
  const text = goal.toLowerCase().replace(/[?.!]+$/, '')
  const short = /^watch for (.+) instead$/.exec(text)?.[1]
  const full = /^actually,? (?:tell me when|let me know when|watch this window until) (.+)$/.exec(text)?.[1]
  for (const [name, phrase] of [
    ['100%', 'the progress bar reaches 100%'], ['loading to stop', 'loading stops'],
    ['an error', 'an error appears'], ['save failure', 'a save failure appears'],
    ['sync failure', 'a sync failure appears'], ['saved', 'it says saved'],
    ['saving', 'it says saving'], ['synced', 'it says synced'], ['syncing', 'it says syncing'],
  ]) {
    if (short === name || full === phrase) return 'tell me when ' + phrase
  }
}
let consoleTask = null
let controlDraft = null
function clearCommand(field) {
  field.value = ''
  controlDraft = null
}
function consoleControlEvent(kind, payload) {
  if (kind === 'request') {
    if (lastRequest?.id !== payload.req_id) return
    consoleTask = payload.controlTicket ? { id: payload.req_id, ticket: payload.controlTicket } : null
  } else if (kind === 'halt') {
    consoleTask = null
    // Halt leaves the field intact. Keep its obsolete binding until the draft clears.
    if (!$('#goal').value.trim()) controlDraft = null
  } else if (consoleTask && payload.req_id === consoleTask.id) {
    if (kind === 'settled') consoleTask = null
    else if (kind === 'find_target') {
      if (payload.ticket !== consoleTask.ticket || !payload.findToken) return
      if (payload.closed) {
        if (consoleTask.findToken === payload.findToken) consoleTask.findToken = null
      } else {
        consoleTask.nonce = null
        consoleTask.findToken = payload.findToken
        if (!controlDraft && $('#goal').value.trim()) controlDraft = { task: consoleTask }
      }
    } else if (!payload.closed) {
      consoleTask.findToken = null
      consoleTask.nonce = payload.nonce
    } else if (consoleTask.nonce === payload.nonce) consoleTask.nonce = null
  }
  updatePrompt()
}
async function submitControl(input, draft) {
  const task = consoleTask
  const bound = controlDraft
  const correction = /^actually,/i.test(draft.trim())
  if (!task || task.id !== lastRequest?.id || (currentReq && currentReq !== task.id)) {
    if (/^(stop|pause|cancel)[.!]*$/i.test(draft.trim())) {
      clearCommand(input)
      fitDraft()
      return stopTask()
    }
    notify('The task changed. Clear the draft and try again.')
    return
  }
  const nonce = correction && bound?.task === task && bound.nonce && task.nonce === bound.nonce ? bound.nonce : null
  const findToken = correction && bound?.task === task && bound.findToken === task.findToken && task.findToken
  if (findToken) {
    const match = /^actually, *(?:find|look for) ([a-z0-9][a-z0-9'_-]*(?: [a-z0-9][a-z0-9'_-]*)*) instead[.!]?$/i.exec(draft.trim())
    if (draft.length > 128 || /[^ -~]/.test(draft) || !match || match[1].length > 80) {
      notify('Type “Actually, look for Search instead” with one control name.')
      return
    }
  } else if (correction && !nonce) {
    notify('No matching checkpoint. Clear the draft and retype it when Change next step appears.')
    return
  }
  const result = await send('typed_control', { req_id: task.id, ticket: task.ticket, ...(findToken ? { findToken } : { nonce }), text: draft })
  if (consoleTask && consoleTask !== task) return
  if (findToken && (!result.acked || !result.redirected)) return
  if (result.paused === false && !result.acked) {
    notify('No running desktop task to pause.')
    return
  }
  if (!result.stopped && !result.acked && !result.paused) {
    notify('To change the next step, type “Actually, …” at a checkpoint. Otherwise stop or pause first.')
    return
  }
  if (findToken) {
    if (task.findToken === findToken) task.findToken = null
    updatePrompt()
    notify('Target changed. Review the new lookup.')
  } else if (result.acked) {
    if (task.nonce === nonce) task.nonce = null
    updatePrompt()
    notify(result.paused ? 'Change queued. Select Resume.' : 'Change queued for the next step.')
  }
  if (controlDraft === bound && input.value === draft) {
    clearCommand(input)
    fitDraft()
  }
}
function trackWatchDraft(event) {
  const goal = $('#goal').value.trim()
  if (main) {
    if (!goal) controlDraft = null
    else if ((event?.inputType === 'historyUndo' || event?.inputType === 'historyRedo') &&
             ((consoleTask && !plan.monitorId() && !plan.watchId()) || /^actually,/i.test(goal))) {
      controlDraft = { task: consoleTask, nonce: null }
    } else if (controlDraft) {
      // Even a same-text replacement must invalidate an in-flight acknowledgement.
      controlDraft = { ...controlDraft }
    } else if (consoleTask && !plan.monitorId() && !plan.watchId()) {
      controlDraft = { task: consoleTask, nonce: consoleTask.nonce, findToken: consoleTask.findToken }
    }
  }
  if (monitorSelection && floating && widgetView !== 'expanded') {
    monitorSelection = null
    renderMonitor()
  }
  if (!layoutQuestion(goal) && !/^(?:watch\s+(?:the|for)|actually)\b/i.test(goal)) draftArea = null
  // A fresh edit can follow a recheck within the same watch and area.
  else if (!draftArea || (areaWatch && draftArea.scope === areaWatch.scope && draftArea.retired === areaWatch.retired)) draftArea = areaWatch
  if (!/^(?:how|what|where)\b/i.test(goal)) draftTimeWatch = null
  else draftTimeWatch ??= activeWatch()
  if (!goal || !draftMonitor) draftLocation = null
  if (goal && main && plan.monitorId()) {
    draftLocation = draftLocation ? { ...draftLocation } : { watch: areaWatch, latest: activeMonitor()?.lastChange }
  }
  if (!goal) draftMonitor = null
  else draftMonitor ??= plan.monitorId()
  if (!/^(?:watch (?:for|the) |skip step\b|(?:pause|resume) the guide)/i.test(goal)) draftWatch = null
  else if (!draftWatch) draftWatch = activeWatch()
}
async function submitComposer() {
  const input = $('#goal')
  const draft = input.value
  const goal = draft.trim()
  if ((draftMonitor || plan.monitorId()) && /^watch\s+the\s+whole\s+window\s+again\b/i.test(goal)) {
    const watch = main && localVoiceWatch()
    if (!/^watch the whole window again[?.!]?$/i.test(goal) || !watch || draftArea !== watch ||
        draftMonitor !== watch.id || draftLocation?.watch !== watch || activeMonitor()?.canRestoreWindow !== true) {
      notify('After “Watch only there”, clear the draft and type “Watch the whole window again” by itself.')
      return
    }
    const bound = draftLocation
    if (await steerMonitor({ area: 'whole window', restore: true }) && input.value === draft && draftLocation === bound) {
      input.value = ''
      draftLocation = draftArea = draftMonitor = draftWatch = null
      fitDraft()
    }
    return
  }
  if (main && goal && (controlDraft || (consoleTask && !plan.monitorId() && !plan.watchId()))) {
    return submitControl(input, draft)
  }
  const focusLatest = /^(?:watch (?:only|just) (?:there|that (?:area|part|spot))|(?:just|only) watch there|(?:only|just) that (?:area|part|spot)|focus on (?:that area|there)|keep watching (?:just|only) there|keep an eye on that part|narrow (?:it )?to (?:that|there))[?.!]*$/i.test(goal)
  if (!focusLatest && (draftMonitor || plan.monitorId()) &&
      /^(?:(?:just |only )?watch (?:only |just )?there|watch (?:just|only) that (?:area|part|spot))\b/i.test(goal)) {
    notify('Use “Watch only there” by itself.')
    return
  }
  if ((focusLatest || /^(?:where did (?:it|that) change|show me where)[?.!]*$/i.test(goal)) && (draftMonitor || plan.monitorId())) {
    const watch = main && localVoiceWatch()
    const bound = draftLocation
    const monitor = activeMonitor()
    const latest = monitor?.lastChange
    const change = Number(/^Change (\d+)\./.exec(latest)?.[1])
    const retype = 'The watch changed. Clear the question and retype it for the latest change.'
    if (monitor?.watchState || (monitor?.watchMode && (monitor.watchMode !== 'Visual changes' || monitor.canLocateChange !== true))) {
      notify('This watch cannot locate changes. Start a local visual watch on the current window.')
      return
    }
    if (!watch || !change || !monitor?.watchMode) {
      notify('Wait for a stable visual change, then clear the question and retype it in the local console.')
      return
    }
    if (draftMonitor !== watch.id || bound?.watch !== watch || bound.latest !== latest) {
      notify(retype)
      return
    }
    if (focusLatest && (goal.length > 128 || watch.region || monitor.focusable !== true)) {
      notify(watch.region ? 'Use a whole-window visual watch.' : 'Choose one area, like “Watch the top right instead”.')
      return
    }
    const settings = state.settings_id
    const current = () => localVoiceWatch(focusLatest) === watch && settings === state.settings_id &&
      input.value === draft && draftLocation === bound && activeMonitor()?.canLocateChange === true
    if (pendingLocation === bound) return
    pendingLocation = bound
    // Reserve the area picker and restrict dictation to Stop during the fresh read.
    if (focusLatest) markMonitorPending(watch, 'focus')
    let reply
    try {
      reply = await send(focusLatest ? 'watch_focus_latest' : 'watch_location', { id: watch.id, revision: watch.revision, settings, change })
    } catch {
      if (current()) notify(activeMonitor()?.lastChange !== latest ? retype :
        'I could not recheck that change. Clear the question and retype it to try again.', true)
      return
    } finally {
      if (pendingLocation === bound) pendingLocation = null
      if (focusLatest && areaWatch === watch && watch.pending === 'focus') {
        watch.pending = reply?.queued && reply.areaChanged ? 'area' : false
        renderStatus()
      }
    }
    if (!current()) return
    if (activeMonitor()?.lastChange !== latest) {
      notify(retype)
      return
    }
    notify(reply.answer)
    input.value = ''
    draftLocation = draftMonitor = draftWatch = null
    fitDraft()
    return
  }
  if (layoutQuestion(goal) && (draftMonitor || plan.monitorId())) {
    const watch = main && localVoiceWatch()
    if (!watch || watch.watchMode !== 'Layout changes' || draftArea !== watch || draftMonitor !== watch.id) {
      notify('Ask during a verified layout watch in the local console.')
      return
    }
    const settings = state.settings_id
    const reply = await send('local_voice_watch', { id: watch.id, revision: watch.revision, settings, goal })
    if (localVoiceWatch() !== watch || settings !== state.settings_id || input.value !== draft) return
    notify(reply.answer)
    input.value = ''
    draftArea = draftMonitor = draftWatch = null
    fitDraft()
    return
  }
  if (main && /^compare window totals in /i.test(goal)) {
    if (currentReq || state?.state !== 'idle' || learnedDraft === draft || preferenceChange) {
      notify('Type the comparison in an idle console.')
      return
    }
    const generation = learningSession
    const result = await send('compare_totals', { goal })
    if (generation === learningSession) notify(result.message)
    return
  }
  if (/^pause the desktop task[?.!]*$/i.test(goal)) {
    if (main && consoleTask) return submitControl(input, draft)
    const result = await send('pause_desktop')
    if (!result.paused) notify('No running desktop task to pause.')
    if (input.value === draft) {
      input.value = ''
      fitDraft()
    }
    return
  }
  if (/^(pause|resume) the guide(?:,? please)?[?.!]*$/i.test(goal)) {
    const id = activeWatch()
    if (!id || (draftWatch && draftWatch !== id) || !plan.guideStep() || plan.textWatch() ||
        plan.guidePaused() !== /^resume/i.test(goal)) {
      notify('Use Pause the guide while a control guide is running, or Resume the guide while paused.')
      return
    }
    return sendWatchChange(input, draft, id, goal, goal)
  }
  if (/^skip\s+step\b/i.test(goal)) {
    const id = activeWatch()
    const current = plan.guideStep()
    const number = /^skip step ([1-5]|one|two|three|four|five)[?.!]*$/i.exec(goal)?.[1]
    const step = Number(number) || ['one', 'two', 'three', 'four', 'five'].indexOf(number?.toLowerCase()) + 1
    if (!id || (draftWatch && draftWatch !== id) || plan.textWatch() || !current ||
        step !== current.step || current.step >= current.count) {
      notify(number ? 'Only the current control step can be skipped, and another step must follow.' : 'Use “Skip step” with the current number, like “Skip step two”.')
      return
    }
    return sendWatchChange(input, draft, id, goal, goal)
  }
  const correction = stateCorrection(goal)
  if ((draftArea?.target || activeMonitor()?.watchState) && /^(?:actually|watch\s+for)\b/i.test(goal)) {
    const watch = areaWatch
    if (!correction || /[\x00-\x1f\x7f]/.test(draft)) {
      notify('Choose one state, like “Watch for sync failure instead”.')
      return
    }
    if (!watch?.target || watch.pending || draftArea !== watch || draftMonitor !== watch.id ||
        activeMonitor()?.areaRevision !== watch.revision || !plan.watchSeconds()) {
      notify('Wait for a verified screen state watch, then clear and retype the correction.')
      return
    }
    if (await steerMonitor({ goal: correction }) && input.value === draft && draftArea === watch) {
      input.value = ''
      draftArea = draftMonitor = draftWatch = null
      fitDraft()
    }
    return
  }
  if (correction && activeMonitor() && !activeMonitor().watchState) {
    notify('State changes only work during a screen state watch.')
    return
  }
  const askScope = /^(?:(?:what|where)\s+are\s+you\s+watching|what\s+are\s+you\s+waiting\s+for)[?.!]*$/i.test(goal)
  if (askScope || ((draftTimeWatch || draftMonitor || activeWatch() || plan.monitorId()) && /^how\s+(?:long|much\s+time)\s+is\s+left[?.!]*$/i.test(goal))) {
    const id = activeWatch() || activeMonitor()?.req_id
    const original = draftTimeWatch || draftMonitor
    if (askScope && !original && !id && !plan.monitorId()) {
      notify('No active watch.')
      return
    }
    if (!id && plan.monitorId() && (!original || original === plan.monitorId())) {
      notify('Rechecking this window. Try again when the watch resumes.')
      return
    }
    if (!id || (original && original !== id)) {
      if (id) draftTimeWatch = draftMonitor = id
      notify(id ? 'That watch is no longer available. Submit again to ask about the current watch.' : 'That watch is no longer available.')
      return
    }
    const seconds = plan.watchSeconds()
    if (!seconds) {
      notify(seconds === 0 ? 'Watch expired.' : 'Watch time is unavailable.')
      return
    }
    const scope = askScope && plan.watchScope()
    if (askScope && (!scope || areaWatch?.pending || (activeMonitor()?.watchState && !activeMonitor().areaRevision))) {
      notify('Rechecking this window. Try again when the watch resumes.')
      return
    }
    notify(`${scope ? scope + ' · ' : ''}${seconds} second${seconds === 1 ? '' : 's'} left.`)
    input.value = ''
    draftTimeWatch = draftMonitor = draftWatch = null
    fitDraft()
    return
  }
  draftTimeWatch = null
  if (/^watch\s+the\b.*\binstead\b/is.test(goal)) {
    if (draftWatch || (activeWatch() && !draftMonitor && !draftArea)) {
      const id = activeWatch()
      if (!id || draftWatch !== id) {
        if (id) draftWatch = id
        else if (activeMonitor()) {
          draftWatch = null
          draftMonitor = plan.monitorId()
          draftArea = areaWatch
        }
        notify(id || activeMonitor() ? 'That watch ended. Submit again to change the current area.' : 'That watch is no longer available.')
        return
      }
      const match = /^watch the (whole window|center|(?:top|bottom)[ -](?:left|center|right)|middle[ -](?:left|right))(?: for step ([1-5]|one|two|three|four|five))? instead[?.!]*$/i.exec(goal)
      if (!match) {
        notify('Choose one area, like “Watch the top right instead”.')
        return
      }
      if (match[2]) {
        const step = Number(match[2]) || ['one', 'two', 'three', 'four', 'five'].indexOf(match[2].toLowerCase()) + 1
        if (step !== plan.guideStep()?.step) {
          notify('That guide step is not active.')
          return
        }
        return sendWatchChange(input, draft, id, goal, 'Watch the ' + match[1] + ' instead')
      }
      return sendWatchChange(input, draft, id, goal)
    }
    const match = /^watch the ([a-z -]+) instead[?.!]*$/i.exec(goal.replace(/\s+/g, ' '))
    const area = match?.[1].toLowerCase().replaceAll('-', ' ')
    if (!area || ![...all('#monitor-area button')].some(b => b.dataset.area === area)) {
      if (!plan.monitorId()) {
        draftArea = draftMonitor = draftWatch = null
        return run()
      }
      notify('Choose one area, like “Watch the top right instead”.')
      return
    }
    const watch = areaWatch
    if (!watch || draftArea !== watch || draftMonitor !== watch.id ||
        activeMonitor()?.areaRevision !== watch.revision || $('#monitor-area').hidden) {
      draftArea = null
      draftMonitor = null
      notify('Open the conversation during a verified layout or visual watch, then edit the area request to retry.')
      return
    }
    if (watch.pending) {
      notify('Wait for the current area change to finish.')
      return
    }
    if (area === (watch.region ?? 'whole window')) {
      notify('Already watching that area.')
      return
    }
    if (await steerVisualArea(area) && input.value === draft && draftArea === watch) {
      input.value = ''
      draftArea = draftMonitor = draftWatch = null
      fitDraft()
    }
    return
  }
  const field = monitorQuestion(goal)
  if (field === 'recentChanges' && !draftMonitor && !plan.monitorId()) {
    notify('Start a layout or visual watch first.')
    return
  }
  if (field && (draftMonitor || plan.monitorId())) {
    const monitor = activeMonitor()
    if (!monitor || (draftMonitor && draftMonitor !== monitor.req_id)) {
      if (plan.monitorId() && (!draftMonitor || draftMonitor === plan.monitorId())) {
        notify('Rechecking this window. Try again when the watch resumes.')
      } else {
        draftMonitor = null
        notify('That watch ended. Submit again to ask about the current window.')
      }
      return
    }
    if (showMonitor(field) === false) return
    input.value = ''
    draftMonitor = null
    draftWatch = null
    return
  }
  draftMonitor = null
  if (!correction && !/^watch\s+for\s+.*\s+instead\b/is.test(goal)) {
    draftWatch = null
    if (main && consoleTask) return submitControl(input, draft)
    return run()
  }
  const id = activeWatch()
  if (!id || (draftWatch && draftWatch !== id)) {
    notify('That watch is no longer available.')
    return
  }
  const numbered = !plan.textWatch() && / for step ([1-5]|one|two|three|four|five) instead[?.!]*$/i.exec(goal)
  const targetGoal = numbered ? goal.slice(0, numbered.index) + ' instead' : goal
  if (numbered) {
    const step = Number(numbered[1]) || ['one', 'two', 'three', 'four', 'five'].indexOf(numbered[1].toLowerCase()) + 1
    if (plan.pairWatch() || step !== plan.guideStep()?.step) {
      notify('Name one control for the active guide step.')
      return
    }
  }
  if (plan.textWatch()) {
    if (!textCorrection(goal, plan.pairWatch())) {
      notify(plan.pairWatch() ? 'Name two phrases, like “Watch for the text Ready or the text Failed instead”.' : 'Name one text target, like “Watch for the text Ready instead”.')
      return
    }
  } else if (plan.pairWatch()) {
    const parts = goal.toLowerCase().replace(/^watch for the /, '').replace(/ instead$/, '')
      .replace(/ in the (?:whole window|center|(?:top|bottom)[ -](?:left|center|right)|middle[ -](?:left|right))$/, '').split(' or the ')
    if (!/^watch for the .+ instead$/i.test(goal) || parts.length !== 2 || parts[0] === parts[1] ||
      parts.some(s => !/^[\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79} (button|link|checkbox|switch|tab|menu item)$/u.test(s) ||
        /^(?:text )| (?:and|via|or|then|instead|appears) /.test(s))) {
      notify('Name two controls, like “Watch for the Ready button or the Retry link instead”.')
      return
    }
  } else if (
    !/^watch for the [\p{L}\p{N}][\p{L}\p{N} &'_-]{0,79} (button|link|checkbox|switch|tab|menu item)(?: in the (?:whole window|center|(?:top|bottom)[ -](?:left|center|right)|middle[ -](?:left|right)))? instead$/iu.test(targetGoal) ||
    / then | or the /i.test(goal)
  ) {
    notify('Name one control, like “Watch for the Preview button instead”. For timed or area watches, you can name a new area too.')
    return
  }
  return sendWatchChange(input, draft, id, goal, numbered ? targetGoal : undefined)
}
async function sendWatchChange(input, draft, id, goal, numberedGoal) {
  draftWatch = id
  const area = (numberedGoal ?? goal).match(/(?:^watch the| in the) (whole window|center|(?:top|bottom)[ -](?:left|center|right)|middle[ -](?:left|right)) instead[?.!]*$/i)?.[1]
  const region = area?.toLowerCase().replace('-', ' ')
  // A numbered correction without an area keeps the current scope.
  const undo = plan.guideStep() && !numberedGoal ? plan.expectRegion(null) : region && plan.expectRegion(region)
  try {
    const receipt = await send('steer_watch', { id, goal })
    if (receipt?.dropsSteps === true && activeWatch() === id) notify('Correction requested. This replaces the remaining steps and keeps the deadline.')
  } catch (error) {
    undo?.()
    throw error
  }
  if (input.value === draft && draftWatch === id) {
    input.value = ''
    draftWatch = null
    fitDraft()
  }
}
async function run(previewId = '', listing = '', spoken = null) {
  dictation?.silence()
  const input = $('#goal')
  const generation = learningSession
  const fromLibrary = !spoken && !listing && input.value === learnedDraft
  const rawGoal = spoken ? spoken.goal : listing ? `Open ${listing}` : input.value.trim()
  if (!rawGoal && !previewId) return
  if (!previewId && (/^(stop|pause|cancel)$/i.test(rawGoal) ||
      (!spoken && !listing && /^(stop|pause|cancel)[.!]+$/i.test(rawGoal) && plan.monitorId()))) {
    if (!spoken) input.value = ''
    await stopTask()
    return
  }
  // Never turn a busy console draft into a fresh request after a settings write.
  if (main && (currentReq || state?.state !== 'idle') && !previewId && !listing && !spoken) {
    notify('Finish or stop the current task first.')
    return
  }
  // A fast Return must use the new model or mode. If the settings write
  // failed, leave the command in place without running the old choice.
  if (preferenceChange) {
    try {
      await preferenceChange
    } catch {
      return
    }
  }
  if (currentReq || state?.state !== 'idle') {
    notify('Finish or stop the current task first.')
    return
  }
  if (previewId && pendingPreview?.id !== previewId) return
  const retry =
    !spoken && pendingPreview &&
    state.mode === 'dry_run' &&
    (previewId || /^(yes|yes go|go|do it|run it|proceed|run)[.!]?$/i.test(rawGoal))
  const goal = retry ? pendingPreview.goal : rawGoal
  const id = (currentReq = crypto.randomUUID())
  submitted = { id, goal }
  if (!spoken && !previewId && !listing) {
    input.value = ''
    learnedDraft = null
    fitDraft()
  }
  try {
    if (retry) {
      pendingPreview = null
      renderFeed()
      await send('mode', { mode: 'drive' })
      await refresh()
      if (id !== currentReq || state.mode !== 'drive') return
    }
    if (floating && !state.prefs.onboarded) await dismissIntro()
    if (currentReq !== id) return
    const result = spoken?.question
      ? await send('local_question', { id, goal, previous: spoken.previous, settings: spoken.settings })
      : await send(spoken ? 'local_voice_run' : 'run', { id, goal, ...(spoken?.finish ? { finish: spoken.finish } : {}) })
    if (id !== currentReq) return
    answer({ ...result, req_id: id })
    if (main && result.failedApp && result.verified === false) void protect(null, () => showConsole('session'))
    if (generation !== learningSession) return
    if (spoken && typeof result.answer === 'string' && result.answer_only === true)
      dictation.remember(goal, result.answer, spoken.settings)
    if (!result.pointOnly && !result.receipt_only && !fromLibrary && !previewId && !listing && !retry && !spoken?.automatic && !spoken?.previous &&
        !result.proposed && !result.needs_drive && !result.final_effect_only && result.verified !== false &&
        (result.verified === true || result.answer || result.saved)) lessons?.observe(goal)
    if (spoken?.aloud && !connected) dictation.speak(result.answer || result.message)
  } catch (err) {
    if (currentReq === id) {
      if (!spoken && !previewId && !listing && !input.value && !seenPrompts.has(id)) {
        input.value = goal
        fitDraft()
      }
      failed(id, err)
    }
  } finally {
    if (currentReq === id) currentReq = ''
    if (main && submitted?.routeOffered && submitted.id === id) routeEvent('settled', { req_id: id })
    if (submitted?.id === id) submitted = null
    if (main && generation === learningSession) void protect(null, refresh)
  }
}
function renderClocks(step) {
  const metrics = Object.entries(clockNames).map(([key, name], i) => ({
    name,
    ms: step.clocks[key] || 0,
    abbr: ['Cap', 'AX', 'Pick', 'Safe', 'Act', 'Check'][i],
  }))
  const chip = $('.latency')
  elapsed = step.clocks.decision
  $('.latency span').textContent =
    (step.pick?.model === 'gemini-decision-2' ? 'Decision 2' : 'Model') + ' · ' + Math.round(elapsed) + ' ms'
  chip.disabled = false
  chip.title =
    metrics.map(({ name, ms }) => name + ' ' + ms.toFixed(1) + ' ms').join('\n') +
    (step.elapsed_ms ? '\nElapsed ' + step.elapsed_ms.toFixed(1) + ' ms' : '')
  $('.compact-timing').innerHTML = metrics
    .map(
      ({ name, abbr, ms }) =>
        '<span title="' +
        name +
        '"><b>' +
        abbr +
        '</b> ' +
        (ms ? (ms < 1 ? ms.toFixed(1) : Math.round(ms)) : '·') +
        '</span>',
    )
    .join('')
  const bars = $('.segments')
  bars.hidden = false
  bars.replaceChildren(
    ...metrics.map(({ ms }) => {
      const bar = document.createElement('i')
      bar.style.flexGrow = String(Math.max(1, Math.sqrt(ms)))
      bar.style.opacity = String(ms ? 1 : 0.18)
      return bar
    }),
  )
  chip.onclick = () => {
    const open = $('.compact-timing').hidden
    $('.compact-timing').hidden = !open
    $('.instrument').classList.toggle('breakdown', open)
    chip.setAttribute('aria-expanded', String(open))
  }
}
function displayReview(card) {
  if (!card || card.nonce === reviewId) return
  editingTarget = false
  reviewId = card.nonce
  reviewExpires = Number.isFinite(card.expires) ? card.expires : 0
  confirmed = false
  $('#action-title').textContent = plain(card.label)
  $('#action-title').title = plain(card.label)
  const details = $('[data-action="details"]'),
    context = $('#review-context')
  const manual = card.manual === true
  const picking = !manual && Array.isArray(card.windows) && card.windows.length > 0
  const change = $('[data-action="change-target"]'),
    takeover = $('[data-action="take-over"]'),
    resume = $('[data-action="resume-navigation"]'),
    target = $('#navigation-target'),
    find = $('[data-action="redirect"]'),
    approve = $('[data-action="approve"]')
  const findLaunch = card.findLaunch === true
  const correcting = card.correctable === true
  change.textContent = correcting ? 'Change step' : 'Change target'
  find.textContent = manual ? 'Resume and find' : correcting ? 'Apply change' : findLaunch ? 'Review change' : 'Find instead'
  const canGoBack = () => correcting && card.finderBack === true && Date.now() < card.finderBackExpires
  const backHint = 'Enter a constraint or type “Go back” to review Finder Back once.'
  const constraintHint = 'Skip this action and give the local model one constraint. Review the next action separately.'
  function expireBack() {
    if (reviewId !== card.nonce || canGoBack()) return
    target.placeholder = 'Sort by lowest price'
    if (editingTarget && $('#reason').textContent === backHint) $('#reason').textContent = constraintHint
  }
  if (canGoBack()) setTimeout(expireBack, card.finderBackExpires - Date.now())
  target.placeholder = correcting
    ? canGoBack() ? 'Change or Go back' : 'Sort by lowest price'
    : manual || findLaunch ? 'Control name only' : 'Settings or Export in the top right'
  change.hidden = picking || (!manual && !correcting && card.steerable !== true)
  takeover.hidden = manual || picking || card.takeover !== true
  resume.hidden = !manual
  target.value = ''
  target.hidden = find.hidden = true
  approve.hidden = manual
  $('#pause-choice').hidden = card.pauseRoute !== true
  $('#pause-route').checked = false
  const picker = $('#window-picker')
  // A double click on a previous card must not approve the next one.
  const recheck = card.label === 'Review draft again'
  const enableAfter = recheck || !picker.hidden ? performance.now() + 650 : 0
  picker.replaceChildren()
  $('#window-choice').hidden = !picking
  picker.hidden = !picking
  context.hidden = picking
  if (picking) {
    const prompt = new Option('Select a window…', '', true, true)
    prompt.disabled = true
    picker.append(prompt)
    card.windows.forEach((label, index) => picker.append(new Option(label, String(index))))
  }
  details.hidden = picking || !card.details
  function expand(open) {
    details.textContent = open ? 'Summary' : 'Details'
    details.setAttribute('aria-expanded', String(open))
    context.classList.toggle('expanded', open)
    context.textContent = open ? card.details : plain(card.context)
    context.scrollTop = 0
    context.tabIndex = open ? 0 : -1
  }
  details.onclick = (e) => {
    if (e.isTrusted && !details.hidden && card.nonce === reviewId) expand(!context.classList.contains('expanded'))
  }
  // An app can give a real button the same name as either model request.
  const question =
    card.rect?.w === 0 && card.rect?.h === 0 && card.context === 'Text only · One question' &&
    (card.label === 'Ask Claude' || card.label === 'Ask Claude and Codex')
  const snapshot =
    card.rect?.w === 0 && card.rect?.h === 0 && card.context === 'Window snapshot' &&
    card.label === 'Share this window?'
  // Direct browser tasks supply a destination instead of a model risk estimate.
  const formEntry =
    card.probability === 0 && card.rect?.w === 0 && card.rect?.h === 0 &&
    /^Fill field [1-3] of [1-3]$/.test(card.label) && card.details?.startsWith('https://')
  const newTab =
    card.probability === 0 && card.label?.startsWith('Review and open “') &&
    card.details?.startsWith('Open in a new tab · https://')
  const report = card.rect?.w === 0 && card.rect?.h === 0 &&
    ['Research budget', 'Google Maps comparison'].includes(card.context)
  $('#review-verb').textContent = picking ? 'Scan locally' :
    report && card.context === 'Google Maps comparison' ? 'Done' : 'Approve once'
  const showDetails = report || formEntry || newTab || question || snapshot ||
    /^(Type in |Drag |Create item · |Open results · )/.test(card.details)
  expand(!!card.details && showDetails)
  $('#reason').textContent = manual
    ? plain(card.reason || 'Do this step in the same window, then select Resume navigation.')
    : plain(card.reason)
  const score = $('#risk-score')
  if (manual) score.textContent = ''
  else if (picking) score.textContent = 'Local only'
  else if (report) score.textContent = card.context === 'Research budget' ? 'Paid lookup' : 'View only'
  else if (formEntry) score.textContent = 'Form entry'
  else if (newTab) score.textContent = 'New tab'
  else if (snapshot) score.textContent = 'Screen read'
  else if (question) score.textContent = 'External request'
  else if (card.details?.startsWith('Create item · ')) score.textContent = 'Saved item'
  else {
    const p = card.probability
    const percent = Number.isFinite(p) && p >= 0 && p <= 1 ? Math.round(p * 100) : 0
    score.textContent = percent ? percent + '% risk' : 'Risk unknown'
  }
  score.hidden = manual
  const active = () => card.nonce === reviewId && !confirmed && Date.now() < reviewExpires
  let destination = ''
  const valid = () => destination !== '' && destination === target.value.trim() &&
    (correcting ? new TextEncoder().encode(target.value).length <= 128 : !/(^|\s)via(\s|$)/i.test(destination))
  change.onclick = function edit(e) {
    if (!e.isTrusted || change.hidden || editingTarget || !active()) return
    editingTarget = true
    $('#pause-choice').hidden = true
    expand(false)
    resume.hidden = takeover.hidden = details.hidden = context.hidden = score.hidden = approve.hidden = true
    change.hidden = !manual
    target.hidden = find.hidden = false
    $('#action-title').textContent = $('#action-title').title = change.textContent
    if (manual) {
      const reason = $('#reason').textContent
      change.textContent = 'Back'
      find.onclick = function submit(event) {
        if (find.onclick === submit) return redirect(event)
      }
      change.onclick = function back(event) {
        if (!event.isTrusted || !active() || change.onclick !== back) return
        target.value = destination = ''
        editingTarget = false
        target.hidden = find.hidden = true
        resume.hidden = context.hidden = false
        details.hidden = !card.details
        change.textContent = 'Change target'
        change.onclick = edit
        $('#action-title').textContent = $('#action-title').title = plain(card.label)
        $('#reason').textContent = reason
        tick()
        change.focus()
      }
    }
    $('#reason').textContent = manual
      ? 'Find one visible control in this window. No clicks. The old route ends.'
      : correcting
      ? canGoBack() ? backHint : constraintHint
      : findLaunch
        ? 'Enter a new name for the same app, control type and area. Review the change before opening the app.'
        : 'Find instead skips the pending click. Enter one destination without a “via” path.'
    tick()
    target.focus()
  }
  async function handoff(e, button, operation) {
    if (!e.isTrusted || button.hidden || editingTarget || !active()) return
    confirmed = true
    tick()
    try {
      await send(operation, { nonce: card.nonce })
    } catch (error) {
      if (reviewId !== card.nonce) return
      confirmed = false
      const focus = 'Return to the original window, then select Resume navigation.'
      $('#reason').textContent = manual
        ? error === focus ? focus : 'Could not resume navigation. Try again or cancel.'
        : 'Could not hand over navigation. Try again or cancel.'
      tick()
    }
  }
  takeover.onclick = (e) => handoff(e, takeover, 'take_over_navigation')
  resume.onclick = (e) => handoff(e, resume, 'resume_navigation')
  async function redirect(e) {
    if (!e.isTrusted || !editingTarget || !active() || !valid()) return
    confirmed = true
    tick()
    try {
      if (manual) {
        const data = { nonce: card.nonce, destination }
        target.value = destination = ''
        await send('resume_and_find', data)
      } else if (correcting) await send('correct_agent', { req_id: card.req_id, nonce: card.nonce, text: destination })
      else await send('redirect_navigation', { nonce: card.nonce, destination })
    } catch (error) {
      if (reviewId !== card.nonce) return
      confirmed = false
      $('#reason').textContent = manual
        ? error === 'Return to the original window, then select Resume navigation.'
          ? 'Return to the original window and enter the control name again.'
          : 'Use one safe visible control name or cancel.'
        : correcting
        ? typeof error === 'string' && error.includes('Finder') ? error : 'Change declined. Use one non-sensitive constraint within 128 UTF-8 bytes or cancel.'
        : findLaunch
          ? 'Enter just the control name. Leave out the app, type and area.'
          : 'Could not change the target. Check the destination or cancel.'
      tick()
      target.focus()
    }
  }
  find.onclick = redirect
  target.oninput = (e) => {
    if (!e.isTrusted || !editingTarget || !active()) return
    destination = target.value.trim()
    if (correcting) {
      $('#reason').textContent = new TextEncoder().encode(target.value).length > 128
        ? 'Shorten the constraint to 128 UTF-8 bytes.'
        : 'Skip this action and review the next action separately.'
    }
    find.disabled = !valid()
  }
  target.onkeydown = (e) => {
    if (e.key !== 'Enter' || e.isComposing) return
    e.preventDefault()
    if (!manual && !e.repeat) return redirect(e)
  }
  clearInterval(reviewTimer)
  function tick() {
    if (card.nonce !== reviewId) return
    if (correcting && card.finderBack === true) expireBack()
    const milliseconds = reviewExpires - Date.now()
    const remaining = Math.ceil(milliseconds / 1000)
    $('.confirm-card').style.setProperty(
      '--remaining',
      Math.max(0, Math.min(100, milliseconds / 450)) + '%',
    )
    $('.timer').textContent = remaining > 0 ? remaining + 's' : 'Expired'
    const locked = confirmed || remaining <= 0
    for (const b of all('button')) b.disabled = locked || b.hidden
    $('#pause-route').disabled = locked || $('#pause-choice').hidden
    picker.disabled = !picking || locked
    approve.disabled = locked || approve.hidden || (picking && !picker.value) || performance.now() < enableAfter
    target.disabled = locked || !editingTarget
    find.disabled = target.disabled || !valid()
    if (remaining <= 0) {
      if (manual) target.value = destination = ''
      clearInterval(reviewTimer)
    }
  }
  picker.onchange = picking ? tick : null
  reviewTimer = setInterval(tick, 200)
  tick()
  $('[data-action="cancel"]').focus({ preventScroll: true })
}
async function review(allow) {
  if (!reviewId || confirmed || Date.now() >= reviewExpires) return
  const approve = $('[data-action="approve"]')
  if (allow && (editingTarget || approve.hidden || approve.disabled)) return
  const picker = $('#window-picker')
  const data = { nonce: reviewId, allow }
  if (allow && !$('#pause-choice').hidden && $('#pause-route').checked) data.pauseRoute = true
  if (allow && !picker.hidden) {
    if (!picker.value) return
    data.windowIndex = Number(picker.value)
  }
  picker.disabled = true
  confirmed = true
  const nonce = reviewId
  if (!allow && editingTarget) $('#navigation-target').value = ''
  all('button, #navigation-target').forEach((b) => (b.disabled = true))
  try {
    await send('review', data)
  } catch {
    if (reviewId === nonce) $('#reason').textContent = 'This approval is no longer active.'
  }
}
function renderOverlay(kind, payload) {
  const markers = $('.field-markers')
  markers.replaceChildren()
  $('.reticle').hidden = kind !== 'focus_target'
  $('.label').hidden = kind !== 'label'
  if (kind === 'label') {
    $('.label').textContent = plain(payload.message)
  } else if (kind === 'focus_target') {
    $('.reticle span').textContent = String(payload.step || 1).padStart(2, '0')
    $('.reticle').dataset.phase = payload.phase
  } else if (kind === 'field_markers') {
    const rects = payload?.rects
    if (!Array.isArray(rects) || !rects.length || rects.length > 8) return
    const nodes = []
    for (const rect of rects) {
      const { x, y, w, h } = rect ?? {}
      if (![x, y, w, h].every(Number.isFinite) || x < 0 || y < 0 || w <= 0 || h <= 0) return
      const marker = document.createElement('div')
      marker.style.left = x + 'px'
      marker.style.top = y + 'px'
      marker.style.width = w + 'px'
      marker.style.height = h + 'px'
      const badge = document.createElement('span')
      const number = nodes.length + 1
      if (payload.active === number) marker.setAttribute('aria-current', 'true')
      badge.textContent = String(number)
      marker.append(badge)
      nodes.push(marker)
    }
    markers.replaceChildren(...nodes)
  }
}
function routeEvent(kind, payload) {
  const form = $('#route-change')
  if (kind === 'route_steer') {
    if (routeOffer || !currentReq || currentReq !== payload.req_id || !payload.revision ||
        submitted?.id !== currentReq || submitted.routeOffered ||
        state?.mode !== 'drive' || state.settings_id !== payload.settings || connected || preferenceChange) return
    submitted.routeOffered = true
    ui.tab('session')
    const offer = routeOffer = { id: currentReq, revision: payload.revision, settings: payload.settings, route: true }
    const field = $('#route-label')
    field.value = ''
    form.hidden = false
    field.focus()
    form.onsubmit = async event => {
      event.preventDefault()
      const goal = field.value.trim()
      if (!goal || routeOffer !== offer || currentReq !== offer.id || offer.pending || preferenceChange) return
      offer.pending = true
      try {
        const { id, revision, settings } = offer
        const result = await send('steer_route', { id, revision, settings, goal })
        if (routeOffer === offer) {
          form.hidden = true
          notify(result.answer)
        }
      } catch (error) {
        if (routeOffer !== offer) return
        offer.pending = false
        notify(String(error), true)
      }
    }
  } else if (routeOffer && (kind === 'halt' ||
      (['settled', 'review', 'dismiss'].includes(kind) && payload.req_id === routeOffer.id) ||
      (kind === 'settings' && (payload.settings_id !== routeOffer.settings || payload.mode !== 'drive')) ||
      (kind === 'state' && ['paused', 'idle'].includes(payload.state)))) {
    dictation?.endWatch(routeOffer.id)
    routeOffer = undefined
    form.hidden = true
    form.onsubmit = null
    $('#route-label').value = ''
  }
}
function event(kind, payload) {
  if (main && (routeOffer || kind === 'route_steer')) routeEvent(kind, payload)
  if (kind === 'theme') return applyTheme(payload)
  if (surface === 'overlay') return renderOverlay(kind, payload)
  if (surface === 'confirm') {
    if (kind === 'review') displayReview(payload)
    if (kind === 'dismiss' && (!payload.nonce || payload.nonce === reviewId)) {
      confirmed = true
      $('#navigation-target').value = ''
    }
    return
  }
  switch (kind) {
    case 'settings':
      snapshotId++
      renderSettings(payload)
      break
    case 'workflows_changed':
      ui?.refreshWorkflows()
      break
    case 'state':
      if (state) {
        snapshotId++
        state.state = payload.state
        if (floating && $('#agent-correct').queued) {
          $('#agent-edit').placeholder = payload.state === 'paused' ? 'Select Resume' : 'Waiting for planner'
        }
        renderStatus()
      }
      break
    case 'studio_start':
      if (main) ui.startImage(payload)
      else minimizeForTask('Generating in Studio')
      break
    case 'research_start':
      fireTask = payload.req_id
      if (floating) workStatus('Searching with Firecrawl')
      else renderStatus()
      break
    case 'voice_result':
      answer(payload)
      break
    case 'ui_request':
      if (main) protect(null, () => ui.control(payload))
      break
    case 'desktop':
      if (!seenResults.has(payload.req_id)) minimizeForTask(payload.activity)
      break
    case 'request':
      started(payload)
      if (main) consoleControlEvent(kind, payload)
      break
    case 'run_error':
      failed(payload.req_id, payload.message)
      break
    case 'step':
      if (payload.req_id && seen(seenSteps, payload.req_id + '|' + payload.sequence)) break
      if (main) ui.step(payload)
      else {
        statusStep = plain(payload.message)
        if (fireTask === payload.req_id && statusStep === 'Comparing evidence')
          statusStep = 'Firecrawl · Comparing sources'
        if (payload.clocks?.decision) {
          renderClocks(payload)
        }
        if (payload.phase === 'routing') {
          statusStep = payload.message?.startsWith('Generating image')
            ? 'Generating image'
            : payload.message === 'Answering'
              ? 'Answering'
              : 'Working'
        } else if (
          // Progress belongs in the live status. Keep the durable activity
          // record in the console without leaving "Checking..." in the chat.
          payload.phase &&
          !['complete', 'stopped', 'preview', 'observed', 'research', 'review'].includes(payload.phase) &&
          payload.message &&
          !(seenPrompts.has(payload.req_id) && ['blocked', 'unverified'].includes(payload.phase)) &&
          !(payload.source === 'System launcher' && ['verified', 'dispatched'].includes(payload.phase))
        ) {
          pushFeed({
            kind: 'step',
            phase: payload.phase,
            text: payload.reason ? `${payload.message} · ${payload.reason}` : payload.message,
            ms: payload.elapsed_ms || payload.clocks?.decision || 0,
          })
        } else if (payload.phase === 'stopped' && payload.message && !seenPrompts.has(payload.req_id)) {
          failed(payload.req_id, payload.message)
        }
        renderStatus()
      }
      break
    case 'find_target':
      if (main) consoleControlEvent(kind, payload)
      break
    case 'agent_checkpoint':
      if (main) consoleControlEvent(kind, payload)
      if (floating) agentCheckpoint(payload)
      break
    case 'plan':
    case 'plan_progress':
      updatePlan(kind, payload)
      break
    case 'settled':
      if (main) consoleControlEvent(kind, payload)
      if (floating && $('#agent-correct').taskId === payload.req_id) {
        const button = $('#agent-correct')
        if (button.nonceId) agentCheckpoint({ ...payload, nonce: button.nonceId, closed: true })
        button.taskId = null
      }
      dictation?.endWatch(payload.req_id)
      ui?.settle(payload.req_id)
      if (fireTask === payload.req_id) fireTask = ''
      if (plan.finish(payload.req_id) || lastRequest?.id === payload.req_id) {
        statusStep = ''
        renderStatus()
      }
      protect(null, refresh)
      break
    case 'finish_interrupted':
      if (main && lastRequest?.id === payload.req_id && !lastRequest.interrupted) {
        lastRequest.interrupted = true
        seen(seenResults, payload.req_id)
        ui.answer(plain(payload.answer))
        void protect(null, refresh)
      }
      break
    case 'halt':
      if (main) consoleControlEvent(kind, payload)
      dictation?.cancel()
      plan.start(null)
      fireTask = ''
      if (lastRequest?.id && !seenResults.has(lastRequest.id)) failed(lastRequest.id, 'Stopped')
      currentReq = ''
      ui?.halt()
      ui?.config.stopPreview()
      if (payload.end_voice !== false) {
        if (voice) endVoice()
        connected = false
        voiceSession = ''
        voiceText = ''
      }
      statusStep = ''
      if (state) {
        state.state = 'idle'
        renderStatus()
      }
      break
    case 'widget_blur':
      releaseTalk?.()
      leaveBar()
      break
    case 'widget_key':
      clearTimeout(restTimer)
      break
    case 'focus':
      if (!floating) break
      clearTimeout(restTimer)
      if (payload.view === 'compact') {
        lastPillWidth = 0
        setWidgetView('compact', true)
        fitPill()
      } else {
        if (payload.view) setWidgetView(payload.view, true)
        else compose()
        focusCommand()
      }
      break
    case 'voice_workspace_closed':
      if (main) ui?.tab('session')
      break
    case 'navigate':
      ui?.tab(payload.tab, payload.goal, payload.panel, payload.proposal)
      if (main && payload.tab === 'session' && payload.panel === 'choose-voice') protect(null, voiceUI.choose)
      break
    case 'dataset':
      ui?.dataset(payload)
      if (floating && payload.origin !== 'local') notify('Dataset ready in Research')
      break
    case 'research_summary':
      ui?.researchSummary(payload)
      break
    case 'result':
      answer(payload)
      break
    case 'notice':
      notify(payload.message, payload.error !== false)
      break
    case 'voice_mute':
      if (floating) protect(null, muteVoice)
      break
    case 'voice_toggle':
      if (floating) {
        const reqId = payload.reqId
        voiceEnded = ''
        toggleVoice(payload.want)
          .then(() =>
            // Setup can also end the call without throwing, such as on a timeout.
            // This view may be hidden, so the console needs the reason.
            send('ack', { reqId, acked: !voiceEnded, ...(voiceEnded ? { error: voiceEnded } : {}) }),
          )
          .catch(async (err) => {
            notify(err, true)
            await send('ack', { reqId, acked: false, error: plain(err) }).catch(() => {})
          })
      }
      break
    case 'fish_voice_restart':
      if (floating) {
        restartFishVoice(payload.id, payload.voice)
          .then(() => payload.reqId && send('ack', { reqId: payload.reqId, acked: true }))
          .catch(async (error) => {
            notify(error, true)
            if (payload.reqId)
              await send('ack', { reqId: payload.reqId, acked: false, error: plain(error) }).catch(() => {})
          })
      }
      break
    case 'voice_state':
      if (!payload.active && payload.id && voiceSession && payload.id !== voiceSession) break
      if (payload.active) voiceSession = payload.id || ''
      if (payload.active) dictation?.cancel()
      connected = payload.active
      if (connected) ui?.config.stopPreview()
      if (!connected) {
        voiceText = ''
        muted = false
        inputLevel = outputLevel = 0
        voiceBands = {}
      }
      renderStatus()
      break
    case 'voice_meter_tick':
      if (floating && voice?.open && (!payload.id || payload.id === voice.id)) {
        voice.nudgeDirect?.()
        voiceUI?.sampleMeter()
      }
      break
    case 'voice_meter':
      if (main && connected && (!payload.id || !voiceSession || payload.id === voiceSession)) {
        meterAt = performance.now()
        voiceBands = { mic: payload.mic_bands, reply: payload.reply_bands }
        inputLevel = payload.input ?? (payload.status === 'Speaking' ? 0 : payload.value)
        outputLevel = payload.output ?? (payload.status === 'Speaking' ? payload.value : 0)
        voiceUI?.redrawMeters()
        if (voiceText !== payload.status || muted !== !!payload.muted) {
          muted = !!payload.muted
          voiceText = payload.status
          renderStatus()
        }
      }
      break
    case 'turn_saved':
      if (main) protect(null, ui.restoreTurns)
      void protect(null, refreshChats)
      break
    case 'chat_changed':
      learningSession++
      dictation?.forget()
      lessons?.clearSession()
      if (learnedDraft && $('#goal').value === learnedDraft) clearCommand($('#goal'))
      learnedDraft = null
      plan.start(null)
      renderMonitor()
      feedVersion++
      if (main) ui.resetConversation()
      lastRequest = null
      pendingPreview = null
      feedItems = []
      seenPrompts.clear()
      seenResults.clear()
      if (payload.action !== 'clear_chat') clearCommand($('#goal'))
      fitDraft()
      showChats(payload)
      if (main) void protect(null, ui.restoreTurns)
      if (floating) {
        renderFeed()
        compactResult = ''
        permissionIssue = ''
        renderStatus()
        $('#goal').focus({ preventScroll: true })
        void protect(null, restoreFeed)
      }
      break
    case 'voice_asset':
      if (floating && payload.image)
        pushFeed({
          kind: 'assistant',
          text: payload.loaded
            ? 'Image ready in Studio.'
            : 'Image ready. Open it in Studio to retry the import.',
          image: payload.image,
        })
      break
    case 'voice':
      if (floating) {
        if (voice.open && (!payload.id || payload.id === voice.id) && !payload.final && !payload.segmentId)
          speechInFeed(payload)
        if (payload.type === 'ended' && !payload.id) restartingFishVoice?.abort()
        voice.receive(payload)
      } else if (!payload.id || !voiceSession || payload.id === voiceSession) {
        // The floating controls that report this can be hidden on the Voice page.
        if (payload.type === 'ended' && payload.message && payload.message !== 'Call ended')
          notify(payload.message, true)
        ui.speech(payload)
      }
      break
  }
}
async function init() {
  if (probing) {
    // Render the bundled widget and settings without attaching any live
    // actions, input handlers, history, voice services or event listeners.
    if (window.__HOVER_PROBE_BLOCKED__ !== true) throw Error('Missing input guard')
    await refresh()
    await document.fonts.ready
    return
  }
  if (main) ui = consoleUI({ send, notify, protect, ask, refresh, save, current: () => state })
  if (floating)
    voice = new Conversation(send, (msg, t) => {
      if (t) {
        if (state.prefs.voice !== 'fish_realtime') send('voice_transcript', t).catch(() => {})
        if (t.text) speechInFeed({ ...t, type: 'text' })
      }
      if (msg && (msg !== voiceText || !voice.open)) {
        voiceText = msg
        if (permissionIssue) renderAccess()
        if (!voice.open && !['Voice off', 'Call ended', 'Voice setup cancelled'].includes(msg)) {
          voiceEnded = msg
          notify(msg, true)
        }
        renderStatus()
      }
    })
  if (floating) {
    releaseTalk = holdToTalk($('.hold-talk'), voice)
    widgetGesture($('.instrument'), send, notify)
    $('#bar-width').oninput = (e) => {
      $('.width-setting output').textContent = e.target.value
    }
    $('#bar-width').onchange = (e) => {
      const width = Number(e.target.value)
      protect(null, async () => {
        await send('widget_size', { width })
        state.widget_width = width
      })
    }
    window.addEventListener('pagehide', endVoice)
    // WebKit may lay out the drawer one frame after the native resize.
    new ResizeObserver(scrollToReply).observe($('#widget-feed'))
  }
  await listen(
    'desk',
    (e) => {
      const kind = e.payload.kind
      if (surface !== 'overlay' && surface !== 'confirm' && !state && kind !== 'halt') return
      event(kind, e.payload.payload || {})
    },
    { target: surface },
  )
  if (surface === 'overlay') return
  if (surface === 'confirm') {
    document.onclick = (e) => {
      if (!e.isTrusted) return
      const b = e.target.closest('button')
      if (b && !b.disabled && ['approve', 'cancel'].includes(b.dataset.action))
        review(b.dataset.action === 'approve')
    }
    document.onkeydown = (e) => {
      if (e.isTrusted && e.key === 'Escape') review(false)
    }
    const initial = await send('card')
    if (!reviewId) displayReview(initial)
    return
  }
  if (main) {
    $('#local-open').hidden = !navigator.platform.includes('Mac')
    const root = $('#learning')
    const command = $('#goal')
    lessons = learning({ root, notify, draft: value => {
      if (command.value || currentReq || connected || state?.state !== 'idle') return false
      ui.tab('session')
      command.value = learnedDraft = value.replace(/[\r\n]+/g, ' ')
      fitDraft()
      command.focus()
      return true
    } })
    root.addEventListener('learning-profile-change', () => {
      learningSession++
      dictation.forget()
      if (command.value === learnedDraft) {
        clearCommand(command)
        fitDraft()
      }
      learnedDraft = null
    })
    dictation = localVoice({
      send, notify,
      queued: (watch, kind) => {
        if (!watch.route) return markMonitorPending(watch, kind)
        watch.pending = true
        $('#route-change').hidden = true
      },
      run: (goal, aloud, options) => protect(null, () => run('', '', { goal, aloud, ...options })),
      ready: () => {
        if (routeOffer && routeOffer.id === currentReq && !connected && !preferenceChange &&
            state.mode === 'drive' && routeOffer.settings === state.settings_id)
          return { mic: state.prefs.mic, settings: state.settings_id, watch: routeOffer,
            label: routeOffer.pending ? 'This route only · Say Stop' :
              'This route only · Say “Find General instead” or “Stop”. No more clicks.' }
        const watch = localVoiceWatch(true)
        if (watch?.watchMode === 'Layout changes') return { mic: state.prefs.mic, settings: state.settings_id, watch,
          label: 'Layout counts · Ask what disappeared, what was replaced or what came back, or say Stop.' }
        if (watch?.pending) return { mic: state.prefs.mic, settings: state.settings_id, watch,
          label: 'Updating this watch · Say Stop only, or use the console Stop button immediately.' }
        if (watch) return { mic: state.prefs.mic, settings: state.settings_id, watch,
          label: 'This watch only · ' + (watch.watchMode || watch.target) +
            ' · Ask for status, watch the center or whole window instead' +
            (watch.target ? ', change the state' : '') + ' or say Stop.' }
        if (!state || connected || currentReq || preferenceChange || state.state !== 'idle')
          return { error: 'Finish the current task or call first.' }
        if (state.mode === 'yolo') return { error: 'Switch to Safety or Preview first.' }
        const { vessel, answer_route: route, mic } = state.prefs
        if (!['codex', 'claude', 'local'].includes(vessel) || !['off', 'subscription', 'local'].includes(route))
          return { error: 'Choose Codex, Claude or Local and turn off Gemini answer routing in Connections.' }
        const finish = finishDestination(state)
        const label = route === 'subscription' && vessel !== 'local'
          ? (vessel === 'codex' ? 'Codex → Claude → Local' : 'Claude → Codex → Local')
          : providers[vessel]
        const ordinary = route === 'local' ? label + ' · Local answers only' : label
        return { mic, settings: state.settings_id, ordinary, label: ordinary, ...finish }
      },
    })
  }
  voiceUI = voiceControls({
    syncReply: floating && stopSpeakingControl($('.stop-speaking'), voice, activeWatch, fitPill),
    floating,
    send,
    state: () => state,
    save,
    config: ui?.config,
    notify,
    readSpectra: () => floating ? voice.visualSpectra() : performance.now() - meterAt < 400 ? voiceBands : {},
    read: () => {
      const { input, output } = floating
        ? voice.visualLevels()
        : performance.now() - meterAt < 400
          ? { input: inputLevel, output: outputLevel }
          : { input: 0, output: 0 }
      return {
        active: floating ? !!voice.open : connected,
        level: Math.max(input, output),
        input,
        output,
        id: floating ? voice.id : voiceSession,
        text: voiceText,
        muted: floating ? voice.muted : muted,
      }
    },
    navigate: (panel = 'voice') =>
      main
        ? ui.tab('connections', '', panel)
        : showConsole(panel === 'choose-voice' ? 'session' : 'connections', panel),
  })
  await refresh()
  void protect(null, refreshChats)
  $('#chat-picker').onchange = (e) => protect(null, async () => {
    try {
      await changeChat('switch_chat', Number(e.target.value))
    } finally {
      if (chats) $('#chat-picker').value = String(chats.active)
    }
  })
  if (main) protect(null, ui.history)
  else {
    // A slow or damaged history database must not block the microphone or composer.
    void protect(null, restoreFeed)
    for (const [id, field] of [
      ['#widget-planner', 'vessel'],
      ['#widget-voice', 'voice'],
    ])
      $(id).onchange = (event) => {
        const choice = event.target.value
        protect(null, () => chooseModel(field, choice))
      }
    const field = $('#goal')
    field.addEventListener('input', fitDraft)
    window.addEventListener('resize', fitDraft)
    field.addEventListener('keydown', (event) => {
      if (event.key !== 'Enter' || event.shiftKey || event.isComposing || event.keyCode === 229) return
      event.preventDefault()
      event.stopPropagation()
      if (!event.repeat) $('#composer').requestSubmit()
    })
    compose()
  }
  $('#goal').addEventListener('input', trackWatchDraft)
  $('#composer').onsubmit = (e) => {
    e.preventDefault()
    protect(null, submitComposer)
  }
  document.addEventListener('click', (e) => {
    const link = e.target.closest('.markdown-message a[href]')
    if (link) {
      e.preventDefault()
      if (e.isTrusted) protect(null, () => send('open_chat_link', { url: link.href }))
      return
    }
    const b = e.target.closest('button')
    if (!b || b.closest('#dialog,#connections,#studio')) return
    const { action, mode, perm, openTab } = b.dataset
    if (b.dataset.area && b.closest('#monitor-area')) {
      void steerVisualArea(b.dataset.area)
      return
    }
    if (b.dataset.monitor && activeMonitor()) {
      if (floating && widgetView === 'compact') setWidgetView('expanded')
      showMonitor(b.dataset.monitor)
      return
    }
    if (action === 'edit-request') {
      if (!lastRequest || lastRequest.pointOnly || b.dataset.request !== lastRequest.id) return
      const input = $('#goal')
      if (input.value && input.value !== lastRequest.goal) {
        notify('Finish your draft before editing this request.')
        return
      }
      input.value = lastRequest.goal
      fitDraft()
      input.focus()
      return
    }
    if (action === 'open-product' && e.isTrusted && productPage(b.dataset.listing)) {
      protect(b, () => run('', b.dataset.listing))
      return
    }
    if (action === 'open-asset') {
      const image = b.parentElement.querySelector('img')?.getAttribute('src')
      if (image) protect(b, () => send('open_asset', { image }))
      return
    }
    if (openTab) {
      protect(null, () => showConsole(openTab))
      return
    }
    if (action === 'reveal-app' && e.isTrusted) {
      protect(b, () => send('reveal_app'))
      return
    }
    if (perm) {
      protect(null, () => send('permission', { kind: perm }))
      return
    }
    if (action === 'keep-drive' && e.isTrusted) {
      protect(b, async () => {
        if (state.mode !== 'drive') await chooseMode('drive')
        await dismissIntro()
        if (state.prefs.screen) finishSetup()
        else setWidgetView('setup')
      })
      return
    }
    if (action === 'reset-place')
      return protect(b, async () => {
        await send('widget_size', { reset: true })
        $('#bar-width').value = '424'
        $('.width-setting output').textContent = '424'
        state.widget_width = 424
      })
    if (action === 'fold') return widgetView === 'pebble' ? compose() : fold()
    if (action === 'fold-rest') return fold()
    if (action === 'rest-mic') {
      compose()
      return protect(null, () => toggleVoice())
    }
    if (action === 'task-controls' && idleWidget()) return compose()
    if (action === 'controls' || action === 'task-controls')
      return widgetView === 'controls' ? compose() : showControls()
    if (action === 'model-controls') {
      if (widgetView === 'controls') return compose()
      setWidgetView('controls')
      focusChoice('#widget-planner')
      return
    }
    if (action === 'pick-model') return showModelPicker()
    if (action === 'history') return widgetView === 'expanded' ? compose() : setWidgetView('expanded')
    if (action === 'desktop-access') {
      setWidgetView(widgetView === 'setup' ? 'compose' : 'setup')
      return
    }
    if (action === 'start-yolo' && e.isTrusted) {
      protect(b, () => chooseMode('yolo', true))
      return
    }
    if (action === 'compose') return compose()
    if (action === 'minimize') return state.state !== 'idle' || voice.open ? setWidgetView('compact') : fold()
    if (action === 'show-conversation') return setWidgetView('expanded')
    if (action === 'connections') {
      protect(null, () => showConsole('connections', 'planner'))
      return
    }
    if (action === 'open-activity') {
      protect(null, () => showConsole('session', 'activity'))
      return
    }
    if (action === 'check-hover') {
      protect(null, () => showConsole('connections', 'check'))
      return
    }
    if (action === 'quit' && e.isTrusted) {
      protect(b, () => send('quit'))
      return
    }
    if (action === 'enable-voice-quick' && e.isTrusted) {
      const choice = b.dataset.voiceChoice
      if (choice && Object.hasOwn(voices, choice)) {
        protect(b, () => chooseModel('voice', choice))
      }
      return
    }
    if (action === 'new-chat') {
      protect(b, () => changeChat('new_chat'))
      return
    }
    if (action === 'clear-chat') {
      protect(b, async () => {
        if (await ask('Clear this chat?', 'This deletes the messages in the current chat.', 'Clear chat'))
          await changeChat('clear_chat')
      })
      return
    }
    if (action === 'toggle-feed') {
      if (widgetView === 'expanded') compose()
      else setWidgetView('expanded')
      return
    }
    if (action === 'end-for-setup' && floating && e.isTrusted) {
      protect(b, async () => {
        await endVoice()
        setWidgetView('setup')
      })
      return
    }
    if (action === 'screen-options' && floating && e.isTrusted) {
      protect(b, () => showConsole('connections', 'permissions'))
      return
    }
    if (action === 'enable-screen' && e.isTrusted && !(floating ? voice?.open : connected)) {
      protect(b, async () => {
        await send('enable_screen', { screen: true, pixels: false })
        await refresh()
        if (widgetView === 'setup' && desktopReady()) finishSetup()
      })
      return
    }
    if (action === 'drive-rerun') {
      protect(b, () => run(b.dataset.preview))
      return
    }
    if (mode && e.isTrusted) protect(null, () => chooseMode(mode, mode === 'yolo' && !state.prefs.onboarded))
    if (action === 'stop') {
      currentReq = ''
      protect(null, stopTask)
    }
    if (action === 'resume' && e.isTrusted) protect(null, resumeTask)
    if (action === 'console') protect(null, () => showConsole())
    if (action === 'widget') protect(null, () => send('show', { surface: 'widget' }))
    if (action === 'hide')
      protect(null, async () => {
        if (voice) await endVoice()
        await send('hide')
      })
    if (action === 'minimize-voice' && main) protect(null, () => send('voice_minimize'))
    if (action === 'mic') protect(null, () => toggleVoice())
    if (action === 'mute') protect(null, () => (floating ? muteVoice() : send('voice_mute')))
    if (action === 'choose-voice')
      protect(null, () => {
        if (main && state.prefs.voice === 'fish_realtime' && $('#session').dataset.view !== 'voice') {
          ui.tab('voice')
        } else return voiceUI.choose()
      })
    if (action === 'dismiss-voice') voiceUI.close()
    if (action === 'voice-settings') {
      voiceUI.close()
      ui.tab('connections', '', 'voice')
    }
    if (b.dataset.service) protect(b, async () => {
      const service = b.dataset.service
      await voiceUI.select(service)
      if (main && service === 'fish_realtime' && state.keys.fish && state.prefs.voice === service)
        ui.tab('voice')
    })
  })
  let lastEsc = -1000
  document.addEventListener('keydown', (e) => {
    if (e.repeat || !e.isTrusted) return
    if (
      floating &&
      ['compact', 'rest', 'pebble'].includes(widgetView) &&
      !e.metaKey &&
      !e.ctrlKey &&
      !e.altKey &&
      !e.isComposing &&
      !e.target.closest('button, #agent-edit') &&
      !$('#agent-correct').taskId &&
      (e.key === 'Enter' || (e.key.length === 1 && e.key !== ' '))
    ) {
      compose()
      if (e.key === 'Enter') e.preventDefault()
      return
    }
    if (e.key === 'Escape' && !e.isComposing) {
      if (main && !$('#local-silence').hidden) {
        e.preventDefault()
        dictation.silence()
        return
      }
      if ($('dialog[open]')) return
      if (main && state?.state === 'idle' && $('#session').dataset.view === 'voice') {
        e.preventDefault()
        ui.tab('session')
        return
      }
      if (floating && state?.state === 'idle' && !voice?.open) {
        e.preventDefault()
        if (['controls', 'setup', 'expanded'].includes(widgetView)) compose()
        else protect(null, () => send('hide'))
        return
      }
      const t = performance.now()
      if (t - lastEsc < 430) {
        protect(null, stopTask)
        lastEsc = -1000
      } else lastEsc = t
    }
    if (
      e.code === 'Space' &&
      !e.repeat &&
      !e.isComposing &&
      !e.altKey &&
      !e.ctrlKey &&
      !e.metaKey &&
      !e.shiftKey &&
      !e.target.closest('input,button,textarea,select,summary,a,[contenteditable],[role="button"],[role="log"]') &&
      !$('dialog[open]')
    ) {
      // Elsewhere in the console Space scrolls the page. It must not place a call.
      if (main && !connected && !['session', 'voice'].includes(ui.active())) return
      if (main && ui.active() === 'studio') return
      if (state?.prefs.voice === 'text') return
      e.preventDefault()
      if (floating && voice.open) {
        voice.stopSpeaking()
      } else if (main && connected) protect(null, () => send('voice_interrupt'))
      else protect(null, () => toggleVoice())
    }
  })
}
// An automated launch check asks for proof that this view really started.
const reportReady = (ready, error) => {
  if (!state?.smoke || !(floating || main)) return
  const missing = [...document.querySelectorAll('use')].filter((node) => {
    const id = (node.getAttribute('href') || '').slice(1)
    return !id || !document.getElementById(id)
  }).length
  if (state.widget_probe) {
    if (!floating) return
    const id = state.widget_probe
    const ping = async () => (await send('smoke_ready', { id, ping: true })).front
    const result = ready && !missing ? probeWidget(document, ping) : Promise.resolve('failed')
    result.catch(() => 'failed').then(status => send('smoke_ready', { id, status })).catch(() => {})
    return
  }
  send('smoke_ready', { ready, missing_icons: missing, error: error ? String(error.message || error) : '' }).catch(() => {})
}
init()
  .then(() => {
    document.body.dataset.ready = 'true'
    reportReady(true)
  })
  .catch((e) => {
    document.body.dataset.ready = 'failed'
    notify(e, true)
    reportReady(false, e)
  })
