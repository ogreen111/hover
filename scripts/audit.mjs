import { chromium, webkit } from 'playwright'
import { resolve, join, extname } from 'node:path'
import { mkdir, writeFile, readFile } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { fileURLToPath } from 'node:url'
import assert from 'node:assert/strict'
import { sampleContrast } from './contrast.mjs'

const axeSource = fileURLToPath(import.meta.resolve('axe-core/axe.min.js'))
const measureContrast = process.argv.includes('--contrast')
const contrastRows = []
const out = resolve(process.argv[2] || join(tmpdir(), 'reflex-audit-' + Date.now()))
await mkdir(out, { recursive: true })
const faults = [],
  results = [],
  checks = []
const only = process.env.ENGINE
const local = 'http://127.0.0.1:17773/'
const fixtures = (opts = 'light') => {
  const { theme: look = 'light', wayland = false } = typeof opts === 'string' ? { theme: opts } : opts || {}
  // Omarchy palettes as Hover sends them after its contrast check.
  const palettes = {
    'omarchy-dark': {
      name: 'Starship',
      dark: true,
      low_contrast: null,
      colors: {
        background: '#1c1c1e',
        foreground: '#f5f5f7',
        accent: '#ff9f0a',
        red: '#ff5f4a',
        green: '#ff9f0a',
        yellow: '#ffc27a',
        orange: '#ff6a3d',
        magenta: '#ff8fa3',
        cyan: '#a6dcef',
      },
    },
    'omarchy-light': {
      name: 'Paper',
      dark: false,
      low_contrast: null,
      colors: {
        background: '#ffffff',
        foreground: '#111111',
        accent: '#1d4ed8',
        red: '#b91c1c',
        green: '#15803d',
        yellow: '#a16207',
        orange: '#c2410c',
        magenta: '#a21caf',
        cyan: '#0e7490',
      },
    },
    'omarchy-low': { name: 'Flexoki Light', dark: false, low_contrast: 'interface text', colors: null },
  }
  const omarchy = palettes[look] || palettes['omarchy-dark']
  const theme = palettes[look] ? 'omarchy' : look
  const appearance = (theme) => ({ theme, omarchy: theme === 'omarchy' ? omarchy : null, omarchy_available: true })
  const surface = new URLSearchParams(location.search).get('surface')
  const callbacks = [],
    listeners = []
  const state = {
    wayland: !!wayland,
    prefs: {
      vessel: 'codex',
      local_only: false,
      answer_route: 'off',
      client_yolo: false,
      codex_profile: '',
      claude_profile: '',
      claude_use_token: false,
      codex_model: '',
      codex_preset:'standard',
      claude_model: '',
      openai_model: 'gpt-4.1-mini',
      anthropic_model: 'claude-sonnet-4-6',
      compatible_protocol: 'chat',
      local_protocol: 'chat',
      local_json: true,
      compatible_json: true,
      voice: 'fish',
      reflex: true,
      thumbnails: false,
      screen: false,
      incognito_shield: true,
      pixels: false,
      onboarded: false,
      workspace: false,
      embedding: false,
      display_name: '',
      timezone: 'local',
      budget: 1,
      theme,
      accent: '',
      highlight: 'corners',
      highlight_size: 'standard',
      cursor_size: 'standard',
      agent_id: '',
      fish_voice: '',
      gemini_voice: 'Aoede',
      gemini_locale: '',
      duplex_voice: 'Fola',
      mic: '',
      start_muted: false,
      local_url: 'http://127.0.0.1:11434/v1',
      local_model: 'test',
      compatible_url: 'https://example.org/v1',
      compatible_model: 'test',
    },
    can_reveal: true,
    permissions: { accessibility: true, capture: true, microphone: false, monitor: true },
    keys: { google: true, fish: true, firecrawl: true, google_places: false, anthropic: false, openai: false, compatible: false },
    mode: 'drive',
    settings_id: 'start',
    state: 'idle',
    shortcut: 'Alt+Space',
    cost: [0, 0, 0],
    appearance: appearance(theme),
  }
  const step = {
    at: '2026-12-01T19:02:01Z',
    req_id: 'case-one',
    sequence: 2,
    step: 1,
    mode: 'drive',
    phase: 'verified',
    message: 'Refresh metrics',
    reason: 'Control changed',
    source: 'Accessibility',
    elapsed_ms: 573.6,
    clocks: { capture: 36.4, ax_scan: 13.2, decision: 412.8, safety: 8.4, dispatch: 2, feedback: 99.1 },
    pick: {
      choice: 'el_010',
      confidence: 0.998,
      external: 0.003,
      injection: 0.001,
      model: 'gemini-decision-2',
    },
  }
  const card = {
    details: 'Click Approve transfer\n\nBookings\nReserve a venue · 5,000 deposit from the business account',
    nonce: 'one-shot',
    label: 'Approve transfer',
    context: 'Reserve a venue · 5,000 deposit from the business account',
    reason: 'Money, access, data or an external change',
    probability: 0.91,
    expires: Date.now() + 45000,
  }
  const calls = []
  let saved = [],
    phone = false,
    bridge = false,
    access = null
  let activeChat = 1, lastChat = 1
  const chatTurns = new Map([[1, surface === 'widget' ? [{id:'past',at:step.at,goal:'Earlier request',text:'Earlier reply',via:'Gemini 4 Neon · Google API'}] : []]])
  const currentTurns = () => lab.turns || chatTurns.get(activeChat) || []
  const chatIndex = () => ({active:activeChat, chats:[...chatTurns.keys()].reverse().filter(id=>id===activeChat || chatTurns.get(id).length).map(id=>{
    const turns = id === activeChat ? currentTurns() : chatTurns.get(id)
    return {id,title:turns[0]?.goal || 'Current chat',filled:!!turns.length}
  })})
  const fire = (kind, payload) => {
    for (const id of listeners) callbacks[id]({ payload: { kind, payload: structuredClone(payload) } })
  }
  window.lab = { disconnectPhone: () => { phone = false }, calls, fire, state, step, card, signed: new Set(), tests: [] }
  lab.background = { ready: false, approval_pending: false, jobs: [] }
  lab.briefing = {
    configured: false, enabled: false, at: '07:00', timezone: 'America/Chicago', last_tick: null, draft: null,
  }
  let pendingLogin, resolveLogin, rejectLogin
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: surface } },
    transformCallback: (cb) => callbacks.push(cb) - 1,
    invoke: async (cmd, args) => {
      if (cmd === 'plugin:event|listen') {
        if (args.target?.label !== surface) throw new Error('Expected a window-scoped subscription')
        listeners.push(args.handler)
        return 1
      }
      const { op, data } = args
      calls.push({ op, data })
      if (op === 'local_key') {
        if (data.expected !== state.settings_id) throw Error('Obsolete settings')
        state.keys.local = state.local_key_tested = data.action === 'test'
        return {}
      }
      if (op === 'snapshot') return structuredClone(state)
      if (op === 'appearance') return structuredClone(state.appearance)
      if (op === 'auth_status') {
        const snap = data.draft
        const session = (name) => snap[name + '_profile'] || ''
        const status = (name) =>
          session(name) === 'missing'
            ? { state: 'missing' }
            : session(name) === 'api'
              ? { state: 'api_key' }
              : session(name) && !lab.signed.has(name + '/' + session(name))
                ? { state: 'signed_out' }
                : { state: 'subscription', plan: name === 'codex' ? 'Plus' : 'Max' }
        return {
          accounts: { codex: status('codex'), claude: status('claude') },
          profiles: { codex: ['work', 'api', 'missing'], claude: ['work'] },
          gws: true,
          drafts: true,
          login: pendingLogin,
          offline: snap.local_only,
        }
      }
      if (op === 'login') {
        return new Promise((resolve, reject) => {
          pendingLogin = { id: data.id, name: data.name, can_reopen: true }
          resolveLogin = () => {
            lab.signed.add(data.name + '/' + data.draft[data.name + '_profile'])
            pendingLogin = null
            resolve({ ok: true, notice: lab.loginNotice })
          }
          rejectLogin = () => {
            pendingLogin = null
            reject(Error('Sign-in cancelled'))
          }
        })
      }
      if (op === 'login_state') return pendingLogin
      if (op === 'login_control') {
        if (pendingLogin.id !== data.id) throw Error('Mismatched sign-in')
        if (data.action === 'code') resolveLogin()
        if (data.action === 'cancel') rejectLogin()
        return { ok: true }
      }
      if (op === 'preview_voice') {
        if (data.preset === 'en-gb-demo') await new Promise((resolve) => setTimeout(resolve, 900))
        return { pcm: btoa('\0'.repeat(96000)) }
      }
      if (op === 'cancel_preview') return {}
      if (op === 'list_fish_voices')
        return {
          mine: [{ id: 'a'.repeat(32), name: 'Workspace clone' }],
          stock: [{ id: 'b'.repeat(32), name: 'Library speaker' }],
          owned_available: true,
        }
      if (op === 'list_voices')
        return {
          voices: [
            {
              id: 'en-ca-sample',
              name: 'Clear narrator',
              locale: 'en-CA',
              accent: 'Canadian',
              gender: 'female',
              pitch: 'mid',
              description: 'Calm, warm and clear.',
            },
            {
              id: 'en-gb-demo',
              name: 'Tutor',
              locale: 'en-GB',
              accent: 'British',
              gender: 'male',
              pitch: 'low',
              description: 'Measured pace and a gentle delivery.',
            },
            {
              id: 'fr-ca-example',
              name: 'Narration',
              locale: 'fr-CA',
              accent: 'Québec',
              gender: 'female',
              pitch: 'low',
              description: 'Warm and expressive.',
            },
            ...Array.from({ length: 24 }, (_, i) => ({
              id: 'en-sample-' + i,
              name: 'Sample ' + (i + 1),
              locale: 'en-US',
              accent: 'American',
              description: i === 9 ? '<img src=x>' : 'Natural pacing for conversation.',
            })),
          ],
        }
      if (op === 'voice_toggle' && lab.holdVoice)
        return new Promise((resolve, reject) => { lab.voiceAnswer = { resolve, reject } })
      if (op === 'key' && lab.keyFailure) throw Error(lab.keyFailure)
      if (op === 'list_models') return { models: ['local/first', 'local/second'] }
      if (op === 'check_hover') {
        if (data.expected !== state.settings_id || Object.keys(data).length !== 2) throw Error('Wrong revision')
        return { status: data.test === 'vision' ? 'image_rejected' : 'passed' }
      }
      if (op === 'test_provider') {
        if (data.draft.vessel === 'anthropic') throw Error('Messages API returned 401 Unauthorized')
        if (data.draft.local_model === 'pause-test')
          await new Promise((resolve) => {
            lab.finish = resolve
          })
        return { ok: true, ms: 84 }
      }
      if (op === 'enable_screen') {
        state.prefs.screen = data.screen
        state.prefs.pixels = data.pixels
        fire('settings', state)
      }
      if (op === 'dismiss_intro') {
        state.prefs.onboarded = true
        fire('settings', state)
      }
      if (op === 'card') return card
      if (op === 'mode') {
        state.mode = data.mode
        state.prefs.control_mode = data.mode
        if (data.setup) state.prefs.screen = state.prefs.onboarded = true
        fire('settings', state)
      }
      if (op === 'client_command')
        return { command: '/Applications/Hover.app/Contents/MacOS/reflexdesk', args: ['mcp'] }
      if (op === 'phone') {
        if (data.action !== 'status' && data.action !== 'show') phone = data.action === 'start'
        return { active: phone, paired: false, port: 17214, code: data.action === 'show' ? 'ABCDEF123456' : null }
      }
      if (op === 'bridge') {
        if (data.enabled) access = data.access
        if (data.enabled != null) bridge = data.enabled
        return {
          active: bridge,
          access: bridge ? access : null,
          port: 17213,
          pair: bridge ? 'mock-session' : '',
        }
      }
      if (op === 'select_model') {
        if (data.expected !== state.settings_id || !['vessel', 'voice', 'model'].includes(data.field))
          throw Error('Invalid choice')
        if(data.field ==='vessel' && ['astra_fast','sol_ultrafast','codex'].includes(data.choice)){
          state.prefs.vessel='codex'
          state.prefs.codex_preset=data.choice==='codex'?'standard':data.choice
        } else {
          if (data.field === 'model') {
            if (['gemini', 'carbon', 'helium'].includes(state.prefs.vessel)) throw Error('Fixed model')
            state.prefs[state.prefs.vessel + '_model'] = data.choice
            if (state.prefs.vessel === 'codex') state.prefs.codex_preset = 'standard'
          } else state.prefs[data.field] = data.choice
        }
        state.settings_id = String(calls.length)
        fire('settings', state)
      }
      if (op === 'prefs') {
        if (data.expected !== state.settings_id) throw Error('Obsolete settings')
        state.prefs = data.draft
        const { theme, accent, highlight, highlight_size, cursor_size } = state.prefs
        state.appearance = {
          ...appearance(theme), highlight, highlight_size, cursor_size,
          accent: accent ? { pick: accent, light: accent, dark: '#b681e8' } : null,
        }
        state.settings_id = String(calls.length)
        fire('settings', state)
      }
      if (op === 'conversation') return currentTurns()
      if (op === 'chat_index') return chatIndex()
      if (op === 'history' || op === 'datasets') return []
      if (op === 'forget_datasets') return { through: 3 }
      if (op === 'research') {
        const d = {
          id: 'first',
          serial: 1,
          origin: 'local',
          pages: 2,
          mode: 'dataset',
          rows: [
            { title: 'Sample entry', source: 'https://example.org/', summary: '<img onerror=alert(1)>' },
            { title: 'Second entry', source: 'https://example.com/', summary: 'A test entry' },
          ],
        }
        fire('dataset', d)
        return d
      }
      if (['background', 'background_start', 'background_cancel'].includes(op)) {
        if (lab.offline) throw Error('Service offline')
        if (op === 'background_start') {
          if (!lab.background.ready) throw Error('Unavailable')
          lab.background.jobs.unshift({
            id: 'desktop-1', origin: 'desktop', kind: 'briefing', state: 'queued',
            delivery: 'none', at: Math.floor(Date.now() / 1000), result: null,
          })
        }
        if (op === 'background_cancel') lab.background.jobs.find((job) => job.id === data.id).state = 'cancelled'
        return structuredClone(lab.background)
      }
      if (op === 'briefing_enabled') lab.briefing.enabled = data.enabled
      if (op === 'briefing' || op === 'briefing_enabled') return structuredClone(lab.briefing)
      if (op === 'workspace')
        return [
          { subject: 'Workshop booking', when: '2026-12-01T19:02:01Z', to: 'guest@example.org', id: 'abc' },
        ]
      if (op === 'memory') {
        if (data.save) {
          saved.push({ id: 1, body: data.query, at: '2026-12-01T19:02:01Z' })
          return { saved: true }
        }
        return { matches: saved }
      }
      if (op === 'workflows') return structuredClone(lab.workflows || [])
      if (op === 'forget') saved = []
      if (op === 'propose_code') return { code: 'export const sum = (a, b) => a + b;\n' }
      if (op === 'studio') {
        if (lab.hold)
          await new Promise((resolve) => {
            lab.finish = resolve
          })
        return { url: document.querySelector('#canvas').toDataURL() }
      }
      if (op === 'set_fish_voice' && lab.pauseSwitch)
        return new Promise((resolve) => { lab.finishSwitch = resolve })
      if (op === 'voice_open') return { id: data.id }
      if (['new_chat', 'switch_chat', 'clear_chat'].includes(op)) {
        chatTurns.set(activeChat, op === 'clear_chat' ? [] : currentTurns())
        delete lab.turns
        if (op === 'new_chat') chatTurns.set(activeChat = ++lastChat, [])
        if (op === 'switch_chat') activeChat = data.id
        fire('chat_changed', { ...chatIndex(), action: op })
      }
      if (op === 'local_voice_run') return { answer: 'Reviewed speech result', coding: false, answer_only: data.goal !== 'Read screen' }
      if (op === 'local_question') return { answer: 'Follow-up result', answer_only: true }
      if (op === 'run' && surface === 'widget') {
        const req_id = data.id
        const request = { req_id, goal: data.goal, desktop: !lab.runKind, widget: true }
        const receipt = { ...step, req_id, phase: 'routing', message: data.goal }
        for (let i = 0; i < 2; i++) {
          fire('request', request)
          fire('step', receipt)
        }
        if (lab.runKind === 'research') fire('research_start', { req_id, provider: 'firecrawl' })
        if (lab.progress) {
          fire('state', { state: 'running' })
          for (const [i, phase] of ['observed', 'research', 'review'].entries()) {
            fire('step', { ...receipt, phase, sequence: 2 + i, message: 'Checking results' })
          }
          fire('state', { state: 'idle' })
        }
        if (lab.hold) {
          fire('state', { state: 'running' })
          await new Promise((resolve) => {
            lab.finish = resolve
          })
        }
        if (lab.failure) {
          const message = lab.failure
          fire('step', { ...receipt, sequence: 3, phase: 'stopped', message })
          fire('run_error', { req_id, message })
          fire('settled', { req_id })
          throw new Error(message)
        }
        const answer = { ...(lab.output || { answer: 'Done' }), req_id }
        if (!lab.hold) {
          fire('result', answer)
          fire('result', answer)
        }
        fire('settled', { req_id })
        return answer
      }
      if (op === 'stop' && surface === 'widget') fire('halt', {})
      if (op === 'run') {
        fire('step', step)
        return { message: 'Checked' }
      }
      return { ok: true }
    },
  }
}
const run = async (engine) => {
  const browser = await engine.launch({ headless: true })
  const name = engine.name()
  const surfaces = { console: [1220, 806], widget: [472, 130], confirm: [424, 226], overlay: [207, 82] }
  try {
    for (const [surface, [width, height]] of Object.entries(surfaces)) {
      if (process.env.AUDIT_SURFACE && process.env.AUDIT_SURFACE !== surface) continue
      const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 1 })
      page.setDefaultTimeout(6500)
      let lastClick
      page.on('pageerror', (e) => faults.push([name, surface, 'script', e.message, e.stack, lastClick]))
      page.on('console', (m) => {
        if (m.type() === 'error') faults.push([name, surface, 'console', m.text().slice(0, 260)])
      })
      await page.route('**/*', (route) => {
        const u = route.request().url()
        if (!u.startsWith(local)) return route.abort()
        const file = new URL(u).pathname.slice(1)
        if (!/^[a-zA-Z0-9.-]+$/.test(file)) return route.abort()
        return route.fulfill({
          path: resolve('dist', file),
          contentType: {
            '.js': 'text/javascript',
            '.html': 'text/html',
            '.css': 'text/css',
            '.woff2': 'font/woff2',
            '.svg': 'image/svg+xml',
          }[extname(file)],
        })
      })
      await page.addInitScript({ path: axeSource })
      await page.addInitScript(fixtures, process.env.AUDIT_THEME || 'light')
      await page.goto(local + 'index.html?surface=' + surface)
      const snap = async (label) => {
        await page.evaluate(async () => {
          await document.fonts.ready
          await Promise.all(
            [...document.images]
              .filter((x) => x.getClientRects().length)
              .map(async (x) => {
                x.loading = 'eager'
                try {
                  await x.decode()
                } catch {
                  /* checked below */
                }
              }),
          )
          await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))
        })
        const row = await page.evaluate(() => {
          const visible = (e) => !!e.getClientRects().length && getComputedStyle(e).visibility !== 'hidden'
          const inputs = [...document.querySelectorAll('select,input,textarea')].filter(visible)
          const unstyled = inputs
            .filter((e) => !['none', 'textfield'].includes(getComputedStyle(e).appearance))
            .map((e) => e.id)
          const overflow = [
            ...document.querySelectorAll(
              'button,input,select,textarea,section,nav,header,form,.widget-strip,.review-actions,article,.telemetry,.desk-grid,.intro,.group,.stage,.composer,.page,.instrument,.confirm-card',
            ),
          ]
            .filter(visible)
            .filter((e) => {
              const rect = e.getBoundingClientRect()
              if (e.closest('.table-wrap') || e.closest('dialog')) return false
              if (rect.left < -0.9 || rect.right > innerWidth + 1) return true
              if (e.matches('select')) {
                const css = getComputedStyle(e)
                const textHeight = e.clientHeight - parseFloat(css.paddingTop) - parseFloat(css.paddingBottom)
                if (textHeight < parseFloat(css.fontSize) * 1.25) return true
              }
              if (e.matches('.instrument,.confirm-card') && e.scrollHeight > e.clientHeight + 1) return true
              if (
                e.matches('.widget-strip,.composer,.desk-grid,section,form,.group,.intro,.page,.telemetry') &&
                e.scrollWidth > e.clientWidth + 2
              )
                return true
              if (document.body.dataset.surface !== 'console' && rect.bottom > innerHeight + 1) return true
              return false
            })
            .map((e) => e.id || e.className || e.tagName)
          if (document.querySelector('.confirm-card')) {
            // The picker, destination and review text share one row. A hidden element
            // has a zero rect at the origin, outside the card layout.
            const card = document.querySelector('.confirm-card')
            const rows = Array.from(card.children).filter(visible)
            const boxes = rows.map((el) => el.getBoundingClientRect())
            if (rows.length !== 5 || rows.filter((el) => ['review-context', 'window-choice', 'navigation-target'].includes(el.id)).length !== 1)
              overflow.push('review-rows')
            if (
              boxes.some((b, i) => i > 0 && b.top < boxes[i - 1].bottom - 0.1) ||
              boxes.some((b) => b.left < 0 || b.right > innerWidth + 1)
            )
              overflow.push('review-content')
          }
          const covered = []
          let hitTests = 0
          const modal = document.querySelector('dialog[open]')
          for (const el of (modal || document).querySelectorAll(
            'button:enabled,select:enabled,textarea:enabled,input:enabled:not([type=checkbox]):not([type=file])',
          )) {
            if (!visible(el) || el.closest('[inert]') || el.closest('.table-wrap')) continue
            const r = el.getBoundingClientRect()
            const x = r.x + r.width / 2,
              y = r.y + r.height / 2
            if (x < 0 || x >= innerWidth || y < 0 || y >= innerHeight) continue
            // A scrolled-out result can be inside the viewport but outside its list.
            const scroll = el.closest('#voice-results, .license-list, #widget-feed')
            if (scroll) {
              const crop = scroll.getBoundingClientRect()
              if (x < crop.left || x >= crop.right || y < crop.top || y >= crop.bottom) continue
            }
            const top = document.elementFromPoint(x, y)
            if (
              !top ||
              (top.closest('.save-bar,#notice,.app-head,.choice-menu') &&
                !el.closest('.save-bar,#notice,.app-head,.choice-menu'))
            )
              continue
            if (el.closest('#scroll') && !top.closest('#scroll') && !modal) continue
            if (!el.contains(top))
              covered.push([
                el.id || el.dataset.action || el.className,
                top.id || top.className?.baseVal || top.tagName,
              ])
            hitTests++
          }
          const imageErrors = [...document.images].filter((x) => visible(x) && !x.naturalWidth).length
          const dashes = (document.body.innerText.match(/[\u2013\u2014]/g) || []).length
          const missing = [...document.querySelectorAll('use')].filter(
            (el) => !document.getElementById(el.getAttribute('href').slice(1)),
          ).length
          return {
            unstyled,
            covered,
            hitTests,
            imageErrors,
            overflow,
            dashes,
            missing,
            controls: inputs.length,
            ready: document.body.dataset.ready,
          }
        })
        const accessibility = await page.evaluate(async () => {
          const tags = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice']
          const { violations, incomplete } = await window.axe.run(document, {
            runOnly: { type: 'tag', values: tags },
            resultTypes: ['violations', 'incomplete'],
          })
          return {
            version: window.axe.version,
            issues: violations.map((r) => ({ rule: r.id, selectors: r.nodes.map((n) => n.target[0]) })),
            manual: incomplete.map((r) => r.id).sort(),
          }
        })
        if (measureContrast) {
          const sample = await sampleContrast(page)
          contrastRows.push({ name, surface, label, ...sample })
          if (sample.issues.length) faults.push([name, label, 'contrast', sample.issues.slice(0, 5)])
        }
        results.push({ name, surface, label, ...row, accessibility })
        if (
          accessibility.issues.length ||
          row.unstyled.length ||
          row.covered.length ||
          row.imageErrors ||
          row.overflow.length ||
          row.dashes ||
          row.missing ||
          row.ready !== 'true'
        )
          faults.push(results.at(-1))
        await page.screenshot({
          path: join(out, name + '-' + label + '.png'),
          omitBackground: true,
          animations: 'disabled',
        })
      }
      const click = (selector) => {
        lastClick = selector
        return page.locator(selector).first().click()
      }
      const action = (id) => click('[data-action="' + id + '"]:visible')
      const tab = (id) => click('nav [data-tab="' + id + '"]')
      const emit = (kind, payload) =>
        page.evaluate(([kind, payload]) => lab.fire(kind, payload), [kind, payload])
      const calls = (op) => page.evaluate((op) => lab.calls.filter((c) => c.op === op), op)
      await page.waitForSelector('body[data-ready]', { state: 'attached' })
      await snap(surface)
      if (surface === 'console') {
        assert.equal(await page.locator('[role="combobox"]').count(), 0)
        assert.equal(await page.locator('.choice-menu').count(), 0)
        await page.emulateMedia({ reducedMotion: 'reduce' })
        assert.equal(
          await page
            .getByRole('button', { name: 'Command bar', exact: true })
            .getAttribute('aria-keyshortcuts'),
          'Alt+Space',
        )
        // A system shortcut must never double as a call or microphone command.
        await page.evaluate(() => document.activeElement?.blur())
        for (const chord of ['Alt+Space', 'Alt+Shift+Space', 'Control+Space', 'Meta+Space', 'Shift+Space'])
          await page.keyboard.press(chord)
        assert.equal((await calls('voice_toggle')).length, 0)
        assert(await page.isHidden('.telemetry'))
        assert(await page.isVisible('.starters'))
        // Expose the Mac control on Linux browser runners without changing shortcut behavior.
        const macOnly = await page.isHidden('#local-open')
        await page.evaluate(() => { document.querySelector('#local-open').hidden = false })
        await page.fill('#goal', 'Keep this draft')
        await click('#local-open')
        await snap('local-voice-review')
        await page.fill('#local-transcript', 'Discard this text')
        await click('#local-cancel')
        assert.equal((await calls('local_voice_run')).length, 0)
        await click('#local-open')
        assert.equal(await page.inputValue('#local-transcript'), '')
        await page.fill('#local-transcript', 'Reviewed text')
        await click('#local-aloud + .switch')
        assert.equal(await page.isChecked('#local-aloud'), false)
        await click('#local-submit')
        await page.waitForFunction(() => lab.calls.some(c => c.op === 'local_voice_run'))
        assert.equal((await calls('local_voice_run'))[0].data.goal, 'Reviewed text')
        assert.equal(await page.inputValue('#goal'), 'Keep this draft')
        await page.fill('#goal', '')
        await click('#local-open')
        assert.equal(await page.isChecked('#local-auto'), false)
        await click('#local-follow + .switch')
        await page.fill('#local-transcript', 'Why?')
        await click('#local-submit')
        await page.waitForFunction(() => lab.calls.some(c => c.op === 'local_question'))
        const follow = (await calls('local_question'))[0].data
        assert.deepEqual(JSON.parse(follow.previous), ['Reviewed text', 'Reviewed speech result'])
        assert.equal(follow.settings, 'start')
        await click('#local-open')
        await page.fill('#local-transcript', 'Read screen')
        await click('#local-submit')
        await page.waitForFunction(() => lab.calls.filter(c => c.op === 'local_voice_run').length === 2)
        await click('#local-open')
        assert(await page.isHidden('#local-context'))
        await click('#local-cancel')
        await tab('memory')
        await page.selectOption('#learning select', 'Personal')
        await page.fill('#learning textarea[aria-label="Preference for future drafts"]', 'Keep it short')
        await click('#learning button:has-text("Save preference")')
        await tab('session')
        for (let i = 0; i < 2; i++) {
          await click('#local-open')
          assert.equal(await page.isVisible('#local-follow + .switch'), i === 1)
          await page.fill('#local-transcript', 'Describe London')
          await click('#local-submit')
          await page.waitForFunction(n => lab.calls.filter(c => c.op === 'local_voice_run').length === n, i + 3)
        }
        await tab('memory')
        await page.fill('#learning textarea[aria-label="Task template"]', 'Describe {{place}}')
        await click('#learning button:has-text("Save task")')
        await page.fill('#learning textarea[aria-label="place"]', 'Paris')
        await snap('learning-draft')
        await click('#learning button:has-text("Use draft")')
        assert.equal(await page.inputValue('#goal'), 'Describe Paris Preference: Keep it short')
        await tab('memory')
        await page.selectOption('#learning select', 'Work')
        assert.equal(await page.inputValue('#goal'), '')
        assert.equal(await page.locator('#learning textarea[aria-label="Task template"]').count(), 0)
        assert.equal((await calls('run')).length, 0)
        await tab('session')
        checks.push(name + ' follow-up context, learned draft and profile change')
        await page.evaluate(hidden => { document.querySelector('#local-open').hidden = hidden }, macOnly)
        checks.push(name + ' local voice cancellation, review and draft preservation')
        await page.evaluate(()=>{lab.turns=[{id:'past',at:lab.step.at,goal:'Earlier request',text:'**Earlier reply**\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n[Source](https://example.org) [Bad](javascript:alert(1))\n\n<img src="https://example.org/pixel" onerror="alert(1)">',via:'Gemini 4 Neon · Google API'}]})
        await emit('turn_saved',{id:'past'})
        await click('[data-log=history]')
        assert.match(await page.innerText('#conversation'),/Earlier reply/)
        assert.match(await page.innerText('#conversation'),/Neon · Google API/)
        assert.equal(await page.locator('#conversation strong').innerText(),'Earlier reply')
        assert.equal(await page.locator('#conversation table td').count(),2)
        assert.equal(await page.locator('#conversation img').count(),0)
        assert.equal(await page.locator('#conversation a[href]').count(),1)
        await click('#conversation a[href]')
        assert.equal((await calls('open_chat_link')).at(-1).data.url,'https://example.org/')
        await snap('conversation')
        await action('new-chat')
        assert(await page.isVisible('.chat-model'))
        await action('pick-model')
        await page.getByRole('dialog', { name: 'Codex model' }).waitFor()
        await click('#dialog [value=cancel]')
        await click('[data-starter="label Hello"]')
        assert.equal(await page.inputValue('#goal'), 'label Hello')
        assert.equal((await calls('run')).length, 0)
        await page.fill('#goal', '')
        await click('[data-starter=research]')
        assert.equal(await page.inputValue('#research-mode'), 'dataset')
        assert(await page.isVisible('#query'))
        await tab('session')
        await click('[data-starter=memory]')
        assert(await page.isVisible('#fact'))
        await tab('session')
        await action('choose-voice')
        await snap('voice-chooser')
        await action('dismiss-voice')
        await emit('navigate', { tab: 'session', panel: 'choose-voice' })
        assert(await page.isVisible('#voice-chooser'))
        assert.equal((await calls('voice_toggle')).length, 0)
        await action('dismiss-voice')
        for (const voice of ['gemini', 'duplex', 'gemini4', 'fish_realtime', 'text', 'fish']) {
          await action('choose-voice')
          await click('#voice-chooser [data-service="' + voice + '"]')
          await page.waitForFunction((v) => lab.state.prefs.voice === v, voice)
          if (voice === 'fish_realtime' && await page.evaluate(() => !!lab.state.keys.fish)) {
            await page.locator('#session[data-view="voice"]').waitFor()
            assert(await page.isVisible('.voice-room-title'))
            assert(await page.isVisible('#speech'))
            assert(await page.isHidden('#composer'))
            assert(await page.isVisible('.input-wave'))
            assert(await page.isVisible('.output-wave'))
            assert(await page.isHidden('.welcome .state'))
            const inputWave = await page.locator('.input-wave').boundingBox()
            const outputWave = await page.locator('.output-wave').boundingBox()
            const mic = await page.locator('.talk .mic').boundingBox()
            const left = await page.locator('.voice-stage').boundingBox()
            assert(inputWave.width > left.width * 0.7)
            assert(Math.abs(mic.x + mic.width / 2 - left.x - left.width / 2) < 1)
            assert(mic.y + mic.height / 2 > inputWave.y + inputWave.height)
            assert(mic.y + mic.height / 2 < outputWave.y)
            assert(await page.isVisible('#voice-tool-list'))
            await snap('voice-workspace-idle')
            await page.emulateMedia({ reducedMotion: 'no-preference' })
            await emit('voice_state', { active: true, id: 'voice-workspace' })
            assert.equal(await page.locator('#screen-call-hint').evaluate(el => el.hidden), false)
            assert(await page.isVisible('.welcome .state'))
            const tool = { id: 'voice-workspace', callId: 'research-5', name: 'research_with_firecrawl' }
            const bands = (level) => Array.from({ length: 20 }, (_, i) => Math.round(255 * level * (1 - i / 23)))
            const meters = (input, output, muted = false, micBands = bands(input)) =>
              emit('voice_meter', {
                id: tool.id, input, output, status: 'Speaking', muted, mic_bands: micBands, reply_bands: bands(output),
              })
            const checkLevels = async (input, output) => {
              await page.waitForFunction(([mic, reply]) => {
                const tall = (selector) => {
                  const canvas = document.querySelector(selector)
                  const { width, height } = canvas
                  const pixels = canvas.getContext('2d').getImageData(Math.floor(width / 2), 0, 1, height).data
                  for (let y = 0; y < height * 0.35; y++) {
                    if (pixels[4 * y + 3] > 105) return true
                  }
                  return false
                }
                return tall('.input-wave') === mic && tall('.output-wave') === reply
              }, [input, output])
            }
            await meters(0, 0)
            await checkLevels(false, false)
            await meters(0.85, 0)
            await checkLevels(true, false)
            // The scalar reading stays constant. With only a high frequency
            // band active, the visible peaks move from the center to the edges.
            await page.emulateMedia({ reducedMotion: 'reduce' })
            await meters(0.85, 0, false, bands(0).map((_, i) => i === 15 ? 255 : 0))
            await page.waitForFunction(() => {
              const canvas = document.querySelector('.input-wave')
              const { width, height } = canvas
              const top = Math.floor(height * 0.32)
              const graphics = canvas.getContext('2d')
              const left = graphics.getImageData(0, 0, Math.floor(width * 0.25), top).data
              const middle = graphics.getImageData(Math.floor(width / 2), 0, 1, top).data
              const hasBar = (data) => data.some((alpha, i) => i % 4 === 3 && alpha > 105)
              return hasBar(left) && !hasBar(middle)
            })
            await page.emulateMedia({ reducedMotion: 'no-preference' })
            await meters(0.85, 0.9, true)
            await checkLevels(false, true)
            await meters(0.55, 0.83)
            await checkLevels(true, true)
            await emit('voice', { id: tool.id, type: 'text', role: 'user', text: 'Find recent research on tidal energy.', final: true })
            await emit('voice', { ...tool, type: 'tool_started' })
            await page.locator('#voice-tool-list .voice-tool').getByText('Running').waitFor()
            await emit('voice', { ...tool, type: 'tool', ok: true, receipt: 'research' })
            await page.locator('#voice-tool-list .voice-tool').getByText('Done').waitFor()
            assert.equal(await page.locator('#voice-tool-list .voice-tool').count(), 1)
            assert(await page.isVisible('#voice-tool-list [data-tab="research"]'))
            await snap('voice-workspace-live')
            await emit('ui_request', { reqId: 'voice-activity', control: { action: 'navigate', tab: 'activity' } })
            assert(await page.isVisible('#session[data-view="voice"] #actions'))
            assert(await page.isHidden('#speech'))
            assert.deepEqual((await calls('ui_ack')).at(-1).data, { reqId: 'voice-activity', acked: true })
            await click('[data-log="speech"]')
            await meters(0, 0)
            await checkLevels(false, false)
            await page.setViewportSize({ width: 940, height: 660 })
            await snap('voice-workspace-compact')
            await page.setViewportSize({ width, height })
            await page.emulateMedia({ reducedMotion: 'reduce' })
            await emit('studio_start', { req_id: 'voice-image', prompt: 'Test artwork', ratio: '16:9', size: '1K' })
            assert(await page.isVisible('#session[data-view="voice"]'))
            await action('minimize-voice')
            assert.equal((await calls('voice_minimize')).length, 1)
            assert(await page.isVisible('#session[data-view="voice"]'))
            await emit('voice', { ...tool, callId: 'read-test', name: 'inspect_screen', type: 'tool', ok: false, receipt: 'screen_model_image' })
            assert(await page.isHidden('#voice-tool-list [data-destination=check]'))
            await emit('voice_state', { active: false, id: 'voice-workspace' })
            await page.waitForSelector('#voice-tool-list [data-destination=check]')
            assert.equal(await page.locator('#screen-call-hint').evaluate(el => el.hidden), true)
            await emit('chat_changed', { active: 1, chats: [] })
            await page.keyboard.press('Escape')
            assert(await page.isVisible('#session[data-view="session"]'))
            const catalogRequests = (await calls('list_fish_voices')).length
            await action('choose-voice')
            assert(await page.isVisible('#session[data-view="voice"]'))
            assert(await page.isHidden('#voice-chooser'))
            const workspaceRequests = (await calls('voice_workspace')).map(({ data }) => data.active)
            assert.deepEqual(workspaceRequests.slice(-3), [true, false, true])
            assert.equal((await calls('list_fish_voices')).length, catalogRequests)
          }
          assert.equal(await page.inputValue('#vessel'), 'codex')
          assert.equal((await calls('voice_toggle')).length, 0)
          if (voice === 'duplex') {
            await emit('voice_state', { active: true, id: 'fixture' })
            await emit('voice_meter', { status: 'Listening', value: 0.8, muted: false })
            assert(await page.isHidden('#setup'))
            assert(await page.isVisible('#speech'))
            assert(await page.isDisabled('#vessel'))
            await snap('duplex-live')
            assert(await page.isVisible('.billing'))
            assert(await page.isVisible('.call-time'))
            await page.evaluate(() => document.activeElement?.blur())
            await page.keyboard.press('Alt+Space')
            assert.equal((await calls('voice_interrupt')).length, 0)
            await page.keyboard.press('Space')
            assert.equal((await calls('voice_interrupt')).length, 1)
            await action('mute')
            assert.equal((await calls('voice_mute')).length, 1)
            await emit('voice_meter', { status: 'Muted', value: 0, muted: true })
            await snap('duplex-muted')
            assert.equal(await page.getAttribute('.mute', 'aria-pressed'), 'true')
            assert(await page.isDisabled('.voice-menu'))
            await emit('voice_state', { active: false, id: 'fixture' })
            assert(await page.isHidden('.call-time'))
          }
          if (voice === 'fish_realtime') {
            await action('choose-voice')
            await page.waitForFunction(() => document.querySelector('#output-voice optgroup[label="My Fish voices"] option')?.textContent === 'Workspace clone')
            await page.selectOption('#output-voice', 'a'.repeat(32))
            await page.waitForFunction(() => lab.state.prefs.fish_voice === 'a'.repeat(32))
            await page.selectOption('#output-voice', 'custom')
            await page.fill('#custom-fish-id', 'invalid')
            await click('#custom-output-voice button')
            assert.match(await page.textContent('#output-voice-status'), /32-character/)
            assert.equal((await page.evaluate(() => lab.state.prefs.fish_voice)), 'a'.repeat(32))
            await page.fill('#custom-fish-id', 'C'.repeat(32))
            await click('#custom-output-voice button')
            await page.waitForFunction(() => lab.state.prefs.fish_voice === 'c'.repeat(32))
            await action('dismiss-voice')
            await action('choose-voice')
            assert.equal(await page.inputValue('#output-voice'), 'c'.repeat(32))
            await page.selectOption('#output-voice', '933563129e564b19a115bedd57b7406a')
            await page.waitForFunction(() => lab.state.prefs.fish_voice === '933563129e564b19a115bedd57b7406a')
            await page.selectOption('#output-voice', '')
            await page.waitForFunction(() => lab.state.prefs.fish_voice === '')
            assert.equal((await calls('voice_toggle')).length, 0)
            await action('dismiss-voice')
          }
          if (voice === 'text') {
            await action('mic')
            assert(await page.isVisible('#voice-chooser'))
            await page.keyboard.press('Escape')
          }
        }
        await tab('session')
        await page.setViewportSize({ width: 940, height: 660 })
        await page.evaluate(() => {
          lab.state.prefs.display_name = 'Sample Person'
          lab.fire('settings', lab.state)
        })
        assert(await page.isVisible('#setup [data-action=enable-screen]'))
        assert(!/Ready/.test(await page.innerText('#access-steps')))
        await page.evaluate(() => document.querySelector('#setup [data-action=enable-screen]').click())
        assert.equal((await calls('enable_screen')).length, 0)
        await snap('welcome-minimum')
        assert(await page.locator('#session-name').evaluate((e) => e.scrollWidth <= e.clientWidth + 1))
        await page.evaluate(() => {
          lab.state.prefs.display_name = 'A long display name with spaces'
          lab.fire('settings', lab.state)
        })
        await snap('welcome-long')
        await page.evaluate(() => {
          lab.state.prefs.display_name = ''
          lab.fire('settings', lab.state)
        })
        await page.setViewportSize({ width: 1220, height: 806 })
        await page.evaluate(() => {
          lab.state.permissions.accessibility = lab.state.permissions.monitor = false
          lab.fire('settings', lab.state)
        })
        await click('#setup [data-action=enable-screen]')
        assert.deepEqual((await calls('enable_screen')).at(-1).data, {screen: true, pixels: false})
        assert.equal((await calls('mode')).length, 0)
        assert.equal((await calls('run')).length, 0)
        assert.equal((await calls('permission')).length, 0)
        await snap('setup-missing')
        assert(await page.isHidden('#model-needed'))
        const needs = 'Add a Google API key, or choose another model in Connections'
        await page.evaluate((needs) => {
          lab.state.needs = needs
          lab.fire('settings', lab.state)
        }, needs)
        assert.equal(await page.innerText('#model-hint'), needs)
        await snap('model-needed')
        await click('#model-needed button')
        assert(await page.isVisible('#settings-planner'))
        await tab('session')
        await page.evaluate(() => {
          lab.state.needs = ''
          lab.fire('settings', lab.state)
        })
        assert(await page.isHidden('#model-needed'))
        assert.equal(await page.locator('#setup [data-perm]').count(), 2)
        await click('#setup [data-perm=accessibility]')
        assert.equal((await calls('permission')).at(-1).data.kind, 'accessibility')
        await page.evaluate(() => {
          lab.state.permissions.accessibility = lab.state.permissions.monitor = true
          lab.fire('settings', lab.state)
          document.querySelector('[data-action=start-yolo]').click()
        })
        assert.equal((await calls('mode')).length, 0, 'Synthetic click cannot enable bypass')
        assert.equal(await page.locator('#setup [data-perm]').count(), 0)
        await action('start-yolo')
        await page.waitForSelector('#setup', { state: 'hidden' })
        assert.deepEqual((await calls('mode')).at(-1).data, { mode: 'yolo', setup: true })
        assert.equal(await page.getAttribute('[data-mode=yolo]', 'aria-pressed'), 'true')
        assert.equal(await page.evaluate(() => lab.state.prefs.screen), true)
        assert.equal(await page.evaluate(() => lab.state.prefs.pixels), false)
        await page.evaluate(() => {
          lab.state.prefs.screen = lab.state.prefs.onboarded = false
          lab.fire('settings', lab.state)
        })
        assert.deepEqual(await page.locator('[data-mode]').allTextContents(), ['Safety', 'YOLO'])
        await click('[data-mode=drive]')
        await action('skip')
        await page.waitForSelector('#setup', { state: 'hidden' })
        await page.evaluate(() => {
          document.querySelector('#notice').hidden = true
        })
        await snap('welcome')
        for (const [phase, heading] of [
          ['running', 'Working'],
          ['review', 'Review action'],
          ['paused', 'You’re in control'],
        ]) {
          await emit('state', { state: phase })
          assert((await page.innerText('#session-name')).includes(heading))
          assert(await page.isDisabled('#vessel'))
          assert(await page.isVisible('[data-action="stop"]'))
          await snap('session-' + phase)
        }
        await emit('state', { state: 'idle' })
        assert(await page.isEnabled('#vessel'))
        await click('[data-mode="drive"]')
        await page.fill('#goal', 'Refresh metrics')
        await page.keyboard.press('Enter')
        await click('[data-log="actions"]')
        await page.waitForSelector('.entry')
        assert.equal((await calls('run')).length, 1)
        await page.evaluate(() => {
          const s = lab.step
          lab.state.cost = [1948, 0, 0.0001948]
          lab.state.prefs.screen = true
          lab.fire('settings', lab.state)
          document.querySelector('#notice').hidden = true
          lab.fire('step', {
            ...s,
            sequence: 3,
            step: 2,
            message: 'Mark all threads read',
            clocks: { ...s.clocks, decision: 420.8, capture: 31.7 },
          })
        })
        await snap('session')
        assert(await page.isHidden('.telemetry'))
        await action('details-pane')
        assert(await page.isVisible('.telemetry'))
        assert.equal(await page.innerText('#total'), '574')
        await snap('session-inspect')
        await emit('run_error', { req_id: 'blocked-window', message: 'A different app is covering this control' })
        assert.match(await page.locator('#answer .stop-help').innerText(), /overlapping panels/)
        await snap('covered-control-help')
        await emit('run_error', {
          req_id: 'capture-unavailable', message: 'Screen capture unavailable. Check Screen Recording permission.',
        })
        assert.match(await page.locator('#answer .stop-help').innerText(), /Read screen via Accessibility/)
        await page.evaluate(() => {
          lab.fire('step', {
            ...lab.step, req_id: 'guard-check', sequence: 1, phase: 'blocked', pick: null, clocks: {},
            message: 'Input sent. Verification blocked', reason: 'Control label or context · system or developer instruction',
          })
        })
        await emit('run_error', {
          req_id: 'guard-check',
          message: 'Input sent. Untrusted instructions stopped verification. Check the result before repeating anything.',
        })
        const reason = page.locator('.phase.blocked + .entry-label small').first()
        assert.match(await reason.innerText(), /system or developer instruction/)
        assert(await reason.evaluate((el) => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight + 1))
        assert.match(await page.locator('#answer .stop-help').innerText(), /may have worked/)
        assert(await page.locator('.entry.selected .phase.blocked').isVisible())
        assert(await page.isHidden('.telemetry'))
        await snap('blocked-after-input')
        await page.evaluate(() => lab.fire('step', {
          ...lab.step, req_id: 'guard-control', sequence: 1, phase: 'blocked', pick: null, clocks: {},
          message: 'Untrusted instructions detected', reason: 'Control label or context · skipping a safety check',
        }))
        await emit('run_error', {
          req_id: 'guard-control',
          message: 'Untrusted instructions detected. See the blocked step in Activity before continuing.',
        })
        await click('[data-log="history"]')
        await tab('research')
        await emit('ui_request', { reqId: 'local-activity', control: { action: 'navigate', tab: 'activity' } })
        assert.deepEqual((await calls('ui_ack')).at(-1).data, { reqId: 'local-activity', acked: true })
        assert(await page.isVisible('#session[data-view="session"] #actions'))
        assert.match(await reason.innerText(), /permission menus and chat panels/)
        assert(await reason.evaluate((el) => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight + 1))
        await snap('activity-control')
        const typingStop = {
          req_id: 'typing-change', sequence: 2, at: new Date().toISOString(), phase: 'stopped', pick: null, clocks: {}, app: '',
          message: 'Typing stopped after review. Field position or size changed. No text sent for this step.',
          reason: 'Field position or size changed',
        }
        await emit('step', typingStop)
        await emit('run_error', { req_id: typingStop.req_id, message: typingStop.message })
        assert.match(await page.innerText('#answer'), /Field position or size changed.*No text sent/)
        const typingReason = page.locator('.phase.stopped + .entry-label small').first()
        assert.equal(await typingReason.innerText(), typingStop.reason)
        assert(await typingReason.evaluate((el) => el.scrollWidth <= el.clientWidth))
        // Select the earlier timed step again for the detail and replay checks.
        await page.locator('.entry').filter({ hasText: 'Mark all threads read' }).first().click()
        assert(await page.isVisible('.telemetry'))
        assert.equal(await page.innerText('#total'), '574')
        // A failed or stopped request can go back into the field, never straight to a run.
        for (const [id, message] of [['lost-request', 'Connect google in Connections'], ['stopped-request', 'Stopped']]) {
          const runs = (await calls('run')).length
          await emit('request', { req_id: id, goal: 'Summarize this page' })
          await emit('run_error', { req_id: id, message })
          assert.equal(await page.locator('#answer [data-action=connections]').count(), id === 'lost-request' ? 1 : 0)
          if (id === 'lost-request') await snap('failed-request')
          await click('#answer [data-action=edit-request]')
          assert.equal(await page.inputValue('#goal'), 'Summarize this page')
          assert.equal((await calls('run')).length, runs)
          await page.fill('#goal', '')
        }
        await emit('request', { req_id: 'redacted', goal: 'Email [address]' })
        await emit('run_error', { req_id: 'redacted', message: 'The model timed out' })
        assert.equal(await page.locator('#answer [data-action=edit-request]').count(), 0)
        await click('#answer [data-destination=check]')
        await page.waitForSelector('#check-hover[open]')
        await click('[data-check=close]')
        await tab('session')
        await page.evaluate(() => {
          lab.previousVoice = lab.state.prefs.voice
          lab.state.prefs.voice = 'gemini'
          lab.holdVoice = true
          lab.fire('settings', lab.state)
        })
        const callsBefore = (await calls('voice_toggle')).length
        await page.locator('.talk .mic').dblclick()
        assert.deepEqual((await calls('voice_toggle')).slice(callsBefore).map(c => c.data), [{ want: 'start' }])
        assert.equal(await page.innerText('.welcome .status'), 'Starting voice')
        assert.equal(await page.getAttribute('.talk .mic', 'aria-label'), 'Cancel voice start')
        await snap('voice-starting')
        const micReason = 'No microphone was found. Connect one, then start voice again.'
        await page.evaluate((reason) => lab.voiceAnswer.reject(reason), micReason)
        await page.waitForFunction((reason) => document.querySelector('#notice').textContent === reason, micReason)
        assert.equal(await page.getAttribute('.talk .mic', 'aria-label'), 'Start voice')
        await page.locator('.talk .mic').click()
        await page.waitForTimeout(850)
        await page.locator('.talk .mic').click()
        assert.deepEqual((await calls('voice_toggle')).at(-1).data, { want: 'end' })
        await page.evaluate(() => { lab.holdVoice = false; lab.voiceAnswer.resolve({}) })
        await page.waitForFunction(() => document.querySelector('.talk .mic').getAttribute('aria-label') === 'Start voice')
        await emit('voice_state', { active: true, id: 'dropped' })
        await emit('voice_state', { active: false, id: 'dropped' })
        await emit('voice', { type: 'ended', id: 'dropped', error: true, message: 'Gemini disconnected' })
        assert.equal(await page.innerText('#notice'), 'Gemini disconnected')
        await tab('connections')
        // The diagnostic dialog tests only saved settings, with explicit clicks.
        await page.evaluate(() => {
          lab.beforeChecks = structuredClone(lab.state)
          lab.state.supports = { platform: 'macos', desktop_control: true }
          lab.state.app_version = '0.9.12'
          lab.state.prefs.screen = true
          lab.state.prefs.pixels = true
          lab.state.permissions.monitor_allowed = true
          lab.state.permissions.monitor = false
          lab.fire('settings', lab.state)
        })
        await action('check-hover')
        await page.waitForSelector('#check-hover[open]')
        assert.match(await page.innerText('#result-access'), /Accessibility available.*offline/)
        for (const [accessibility, monitor, monitor_allowed, expected] of [
          [false, true, true, /Allow Accessibility/],
          [true, false, false, /Accessibility available.*Allow Input Monitoring/],
          [true, true, true, /Accessibility available.*running/],
          [true, false, true, /Accessibility available.*offline/],
        ]) {
          await page.evaluate((p) => {
            Object.assign(lab.state.permissions, p)
            lab.fire('settings', lab.state)
          }, { accessibility, monitor, monitor_allowed })
          assert.match(await page.innerText('#result-access'), expected)
        }
        await page.evaluate(() => document.querySelector('[data-check=vision]').click())
        assert.equal((await calls('check_hover')).length, 0)
        await click('[data-check=text]')
        await click('[data-check=vision]')
        assert.match(await page.innerText('#result-vision'), /rejected/)
        assert.equal(await page.innerText('#result-text'), 'Passed')
        await click('[data-check=capture]')
        assert.match(await page.innerText('#result-capture'), /Text and images · Sample captured locally/)
        await page.locator('#check-hover').screenshot({ path: join(out, name + '-check-hover.png'), animations: 'disabled' })
        await click('[data-check=practice]')
        await click('[data-check=deny]')
        assert.match(await page.innerText('#practice-result'), /No change/)
        await click('[data-check=practice]')
        await click('[data-check=allow]')
        assert(await page.isDisabled('[data-check=allow]'))
        assert.match(await page.innerText('#practice-result'), /added once/)
        await click('[data-check=summary]')
        assert.match(await page.innerText('#setup-summary pre'), /vision test · image_rejected/)
        assert.deepEqual((await calls('check_hover')).map(x=>x.data.test), ['text','vision','capture'])
        await page.evaluate(() => {
          lab.state.settings_id = 'another-model'
          lab.fire('settings', lab.state)
        })
        await page.waitForSelector('#check-hover', { state:'hidden' })
        await page.evaluate(() => {
          delete lab.state.supports
          Object.assign(lab.state,lab.beforeChecks)
          lab.fire('settings',lab.state)
        })
        checks.push(name + ' check Hover distinguishes text, images and input status, practice and stale settings')
        const spaceCalls = (await calls('voice_toggle')).length
        await page.evaluate(() => document.activeElement?.blur())
        await page.keyboard.press('Space')
        await click('[data-panel=permissions]')
        await page.keyboard.press('Space')
        assert.equal((await calls('voice_toggle')).length, spaceCalls)
        await click('[data-panel=planner]')
        await tab('session')
        await page.evaluate(() => document.activeElement?.blur())
        await page.keyboard.press('Space')
        assert.equal((await calls('voice_toggle')).length, spaceCalls + 1)
        await page.evaluate(() => {
          lab.state.prefs.voice = lab.previousVoice
          lab.fire('settings', lab.state)
          document.querySelector('#notice').hidden = true
        })
        await click('[data-log="actions"]')
        await action('details-pane')
        await action('replay')
        await action('replay')
        assert.equal((await calls('run')).length, 1)
        await emit('voice_state', { active: true, id: 'fixture' })
        await emit('voice_meter', { status: 'Listening', value: 0.57, muted: false })
        await emit('halt', { end_voice: false })
        assert(await page.isVisible('#voice-receipts'))
        assert.equal(await page.locator('.mic').getAttribute('aria-label'), 'End voice session')
        await emit('voice', {
          type: 'text',
          role: 'user',
          text: 'Remember that the spare keys are in the blue drawer.',
          final: true,
        })
        await click('[data-log="speech"]')
        assert.match(await page.locator('#speech').innerText(), /blue drawer/)
        await emit('voice', { type: 'text', role: 'agent', text: 'Saved.', final: true })
        assert.equal(await page.locator('#speech .receipt').count(), 0)
        assert.equal(await page.locator('#voice-receipts').innerText(), 'No tool results yet')
        await emit('voice', { type: 'tool', name: 'save_memory', receipt: 'saved', ok: true })
        assert.equal(
          await page.locator('#speech .receipt[data-tone="success"] p').innerText(),
          'Saved to Memory',
        )
        assert.equal(await page.locator('#voice-receipts').innerText(), '1 tool result')
        await snap('voice-receipt')
        await emit('voice', { type: 'tool', name: 'run_desktop_task', receipt: 'preview', ok: true })
        assert.match(await page.locator('#speech .receipt').first().innerText(), /No input sent/)
        await emit('voice', { type: 'tool_cancelled', name: 'control_studio' })
        assert.match(await page.locator('#speech').innerText(), /Studio change cancelled/)
        await emit('voice', { type: 'tool', name: 'save_memory', receipt: 'saved', ok: false })
        assert.equal(
          await page.locator('#speech .receipt[data-tone="stopped"] p').innerText(),
          'Save to Memory stopped',
        )
        assert.equal(await page.locator('#voice-receipts').innerText(), '4 tool results')
        await emit('voice_state', { active: false })
        assert(await page.isHidden('#voice-receipts'))
        await emit('voice_state', { active: true, id: 'second' })
        await emit('voice', { type: 'tool', id: 'fixture', ok: true, name: 'save_memory', receipt: 'saved' })
        await emit('voice_meter', { id: 'fixture', status: 'Muted', value: 0, muted: true })
        await emit('voice_state', { active: false, id: 'fixture' })
        assert(await page.isVisible('#voice-receipts'))
        assert.equal(await page.locator('#speech .receipt').count(), 4)
        assert.equal(await page.locator('#voice-receipts').innerText(), 'No tool results yet')
        assert.equal(await page.locator('#speech .voice-history').innerText(), 'Earlier calls')
        for (const [text, final] of [['Wrong', false], ['Hello', false], ['Hello.', true]]) {
          await emit('voice', { type: 'text', role: 'agent', segmentId:'fish-one', text, final })
        }
        assert.doesNotMatch(await page.locator('#speech').innerText(), /Wrong|HelloHello/)
        assert.equal(await page.locator('#speech > div:nth-child(2)').innerText(), 'Earlier calls')
        await emit('voice_state', { active: false })
        await page.selectOption('#vessel','sol_ultrafast')
        await page.waitForFunction(()=>lab.state.prefs.codex_preset==='sol_ultrafast')
        assert.equal(await page.inputValue('#codex_preset'),'sol_ultrafast')
        await page.selectOption('#vessel', 'claude')
        await page.waitForFunction(() => lab.state.prefs.vessel === 'claude')
        await tab('connections')
        for (const p of ['planner', 'voice', 'permissions', 'keys', 'integrations']) {
          await click('[data-panel="' + p + '"]')
          await snap('connections-' + p)
          if (p === 'voice') {
            const opens = (await calls('voice_open')).length
            await page.evaluate(() => {
              const original = Object.getOwnPropertyDescriptor(navigator, 'mediaDevices')
              const Context = window.AudioContext
              lab.stopCount = 0
              const track = { addEventListener() {}, stop() { lab.stopCount++ } }
              Object.defineProperty(navigator, 'mediaDevices', {
                configurable: true,
                value: {
                  enumerateDevices: async () => lab.granted
                    ? [{ kind: 'audioinput', deviceId: 'usb', label: 'USB microphone' }] : [],
                  getUserMedia: async () => {
                    if (lab.deny) throw new DOMException('Denied', 'NotAllowedError')
                    lab.granted = true
                    return { getTracks: () => [track], getAudioTracks: () => [track] }
                  },
                },
              })
              window.AudioContext = class {
                async resume() {}
                async close() {}
                sampleRate = 48000
                createMediaStreamSource() { return { connect() {}, disconnect() {} } }
                createAnalyser() {
                  return { frequencyBinCount: 512, disconnect() {}, getFloatTimeDomainData(x) { x.fill(.0625) } }
                }
              }
              lab.restoreMic = () => {
                window.AudioContext = Context
                if (original) Object.defineProperty(navigator, 'mediaDevices', original)
                else delete navigator.mediaDevices
              }
              document.querySelector('#check-input').click()
            })
            assert.equal(await page.innerText('#check-input'), 'Test mic')
            await page.locator('#notice').waitFor({ state: 'hidden' })
            await click('#check-input')
            await page.waitForSelector('.mic-level[aria-valuenow="63"]')
            await page.waitForFunction(() => document.querySelector('#mic option[value=usb]')?.textContent === 'USB microphone')
            await snap('mic-check')
            await click('#check-input')
            assert.equal(await page.evaluate(() => lab.stopCount), 1)
            await page.evaluate(() => { lab.deny = true })
            await click('#check-input')
            await page.waitForSelector('#mic-settings')
            await page.evaluate(() => { lab.deny = false })
            await click('#check-input')
            await page.waitForSelector('.mic-level[aria-valuenow="63"]')
            await click('#choose-permissions')
            assert.equal(await page.evaluate(() => lab.stopCount), 2)
            await action('check-hover')
            await page.waitForSelector('#check-hover[open]')
            assert(await page.isHidden('[data-check=capture]'))
            await click('[data-check=mic]')
            await page.waitForFunction(() => document.querySelector('#result-mic').textContent === 'Sound detected')
            await click('[data-check=close]')
            await page.waitForFunction(() => lab.stopCount === 3)
            await page.evaluate(() => lab.restoreMic())
            await click('#choose-voice')
            assert.equal((await calls('voice_open')).length, opens)
          }
          if (p === 'permissions') {
            assert(await page.isChecked('#screen'))
            assert(await page.isChecked('#incognito_shield'))
            assert(!await page.isChecked('#pixels'))
            assert(!await page.isChecked('#thumbnails'))
            await page.locator('#settings-permissions .group').first().screenshot({
              path: join(out, name + '-desktop-access.png'), animations: 'disabled',
            })
            await page.evaluate(() => {
              lab.state.permissions.capture = false
              lab.fire('settings', lab.state)
            })
            assert.match(await page.innerText('#permission-capture'), /quit and reopen/)
            assert(await page.isHidden('#capture-restart'))
            await click('[data-permission=capture]')
            await page.waitForSelector('#capture-restart')
            await page.locator('#capture-restart').scrollIntoViewIfNeeded()
            await snap('capture-restart')
            await page.evaluate(() => {
              lab.state.permissions.capture = true
              lab.fire('settings', lab.state)
            })
            assert(await page.isHidden('#capture-restart'))
            for (const [canReveal, monitor, visible] of [[true, false, true], [false, false, false], [true, true, false]]) {
              await page.evaluate(([canReveal, monitor]) => {
                lab.state.can_reveal = canReveal
                lab.state.permissions.monitor = monitor
                lab.fire('settings', lab.state)
              }, [canReveal, monitor])
              await page.waitForSelector('#repair-access', { state: visible ? 'visible' : 'hidden' })
            }
          }
          if (p === 'integrations') {
            const initial = await page.inputValue('#theme')
            await click('.swatch[aria-label="Teal"]')
            assert.equal(await page.inputValue('#accent'), '#0d9488')
            await click('#discard-settings')
            assert.equal(await page.inputValue('#accent'), '')
            await page.locator('#accent-custom').fill('#8e4ec6')
            assert.equal(await page.inputValue('#accent'), '#8e4ec6')
            await page.selectOption('#highlight', 'tinted')
            await page.selectOption('#highlight_size', 'large')
            await page.selectOption('#cursor_size', 'small')
            await click('.save-bar .primary')
            await page.waitForFunction(() => document.documentElement.dataset.highlight === 'tinted')
            assert.equal(await page.getAttribute('html', 'data-highlight-size'), 'large')
            assert.equal(await page.getAttribute('html', 'data-cursor-size'), 'small')
            if (initial !== 'omarchy') assert.equal(await page.getAttribute('html', 'data-accent'), '#8e4ec6')
            assert.equal(await page.getAttribute('.swatch[aria-label="Violet"]', 'aria-pressed'), 'true')
            await page.locator('.group:has(#theme)').screenshot({
              path: join(out, name + '-appearance-violet.png'), animations: 'disabled',
            })
            await click('.swatch[aria-label="Hover blue"]')
            await page.selectOption('#highlight', 'corners')
            await page.selectOption('#highlight_size', 'standard')
            await page.selectOption('#cursor_size', 'standard')
            await click('.save-bar .primary')
            await page.waitForFunction(() => document.documentElement.dataset.highlight === 'corners')
            assert.equal(await page.getAttribute('html', 'data-accent'), null)
            for (const choice of [initial === 'light' ? 'dark' : 'light', ...(initial === 'omarchy' ? [] : [initial])]) {
              await page.selectOption('#theme', choice)
              await click('.save-bar .primary')
              await page.waitForFunction((theme) =>
                lab.state.prefs.theme === theme && document.documentElement.dataset.theme === theme, choice)
              await page.waitForSelector('#discard-settings', { state: 'hidden' })
            }
            for (const choice of initial === 'omarchy' ? ['light', 'omarchy'] : ['omarchy', initial]) {
              await page.selectOption('#theme', choice)
              await click('.save-bar .primary')
              await page.waitForFunction((theme) => {
                const { omarchy } = lab.state.appearance
                const root = document.documentElement
                const painted = root.style.getPropertyValue('--theme-background')
                if (lab.state.prefs.theme !== theme) return false
                if (theme !== 'omarchy') return !painted
                return root.dataset.theme === (omarchy.dark ? 'dark' : 'light') && painted === (omarchy.colors?.background || '')
              }, choice)
              await page.waitForSelector('#discard-settings', { state: 'hidden' })
              assert.equal(await page.isHidden('#theme-hint'), choice !== 'omarchy')
              if (choice === 'omarchy') {
                const { name, low_contrast } = await page.evaluate(() => lab.state.appearance.omarchy)
                const hint = await page.textContent('#theme-hint')
                assert(hint.includes(name) && hint.includes('built-in') === !!low_contrast, hint)
              }
            }
            await page.evaluate(() => {
              lab.state.appearance.omarchy_available = false
              lab.fire('settings', lab.state)
            })
            assert.equal(await page.locator('#theme [value=omarchy]').count(), initial === 'omarchy' ? 1 : 0)
            await page.evaluate(() => {
              lab.state.appearance.omarchy_available = true
              lab.fire('settings', lab.state)
            })
            assert.equal(await page.locator('#theme [value=omarchy]').count(), 1)
            await page.locator('#theme').scrollIntoViewIfNeeded()
            await page.locator('.group:has(#theme)').screenshot({
              path: join(out, name + '-appearance.png'), animations: 'disabled',
            })
          }
          if (p === 'planner') {
            for (const w of [1050, 1090, 1112, 1140, 1176, 1400, 1850]) {
              await page.setViewportSize({ width: w, height: 896 })
              await snap('accounts-' + w)
            }
            await page.setViewportSize({ width, height })
            // Choosing an account saves it, unless the form holds other edits.
            await click('[data-use=codex]')
            await page.waitForFunction(() => lab.state.prefs.vessel === 'codex')
            assert(await page.isDisabled('[data-use=codex]'))
            assert.equal(await page.innerText('[data-use=codex]'), 'Selected')
            await page.selectOption('#planner', 'claude')
            await page.fill('#claude_model', 'draft')
            const savesBefore = (await calls('prefs')).length
            await page.selectOption('#planner', 'gemini')
            await click('[data-use=codex]')
            assert.equal((await calls('prefs')).length, savesBefore)
            await page.selectOption('#planner', 'gemini')
            await click('[data-use=claude]')
            assert.equal(await page.innerText('[data-use=claude]'), 'Save to use')
            await snap('connections-save-to-use')
            await action('discard')
            await page.waitForSelector('#discard-settings', { state: 'hidden' })
            await page.selectOption('#codex_preset','astra_fast')
            assert(await page.isHidden('#codex_model'))
            assert(await page.isVisible('#speed-hint'))
            await snap('connections-fast')
            await page.selectOption('#codex_preset','standard')
            assert(await page.isVisible('#codex_model'))
            assert(await page.isEnabled('[data-use=claude]'))
            await click('[data-use=claude]')
            await click('.save-bar .primary')
            await page.waitForFunction(() => lab.state.prefs.vessel === 'claude')
            assert(await page.isDisabled('[data-use=claude]'))
            await page.waitForSelector('#discard-settings', { state: 'hidden' })
          }
          if (p === 'voice') {
            for (const service of ['gemini', 'duplex', 'gemini4']) {
              await page.selectOption('#voice', service)
              assert(await page.isVisible(service === 'duplex' ? '#duplex_voice' : '#gemini_voice'))
              if (service === 'gemini') {
                await action('browse-voices')
                await page.waitForSelector('.voice-result')
                assert.equal(await page.locator('#voice-results img').count(), 0)
                assert.equal(await page.locator('.voice-result').count(), 20)
                await snap('voice-library')
                const before = await page.inputValue('#gemini_voice')
                await click('[data-preview="0"]')
                await page.waitForSelector('[data-preview="0"][data-state="playing"]')
                assert.equal(await page.inputValue('#gemini_voice'), before)
                await click('[data-preview="0"]')
                await click('[data-preview="0"]')
                await page.waitForSelector('[data-preview="0"][data-state="playing"]')
                assert.equal((await calls('preview_voice')).length, 1)
                await click('[data-preview="1"]')
                await page.waitForFunction(
                  () => lab.calls.filter((c) => c.op === 'preview_voice').length === 2,
                )
                await click('[data-preview="1"]')
                assert.equal((await calls('cancel_preview')).length, 1)
                assert.equal((await calls('voice_open')).length, 0)
                assert(await page.isVisible('#voice-library'))
                await click('[data-page="1"]')
                assert.equal(await page.locator('.voice-result').count(), 7)
                await page.fill('#voice-search', 'calm canadian')
                await page.selectOption('#voice-filter', 'en-CA')
                assert.equal(await page.locator('.voice-result').count(), 1)
                await click('.voice-result')
                assert.equal(await page.inputValue('#gemini_voice'), 'en-ca-sample')
                assert.equal(await page.inputValue('#gemini_locale'), 'en-CA')
                assert.equal(await page.evaluate(() => lab.state.prefs.voice), 'fish')
              }
              if (service === 'duplex') assert.equal(await page.inputValue('#duplex_voice'), 'Fola')
              assert(await page.isHidden('#agent'))
              if (service === 'duplex') assert.match(await page.innerText('#gemini-mode'), /even on mute/i)
              await snap('settings-' + service)
            }
            await action('discard')
            assert.equal(await page.inputValue('#voice'), 'fish')
          }
        }
        checks.push(name + ' voice choices, independent planning, mute, duration, onboarding, small windows')
        assert.equal(await page.isChecked('#client-desktop'), true)
        assert.equal(await page.isChecked('#client-research'), false)
        assert.equal(await page.isChecked('#client_yolo'), false)
        await click('label:has(#client_yolo)')
        assert.equal(await page.isVisible('#discard-settings'), true)
        await page.evaluate(() => lab.fire('settings', lab.state))
        assert.equal(await page.isChecked('#client_yolo'), true)
        assert.equal(await page.evaluate(() => lab.state.prefs.client_yolo), false)
        await action('discard')
        assert.equal(await page.isChecked('#client_yolo'), false)
        for (const enabled of [true, false]) {
          await click('label:has(#client_yolo)')
          await click('.save-bar .primary')
          await page.waitForFunction((v) => lab.state.prefs.client_yolo === v, enabled)
          await page.waitForSelector('#discard-settings', { state: 'hidden' })
          assert.equal(await page.isChecked('#client_yolo'), enabled)
        }
        await page.locator('#client-access').screenshot({
          path: join(out, name + '-client-approvals.png'), animations: 'disabled',
        })
        await click('label:has(#client-desktop)')
        await click('label:has(#client-research)')
        assert.equal(await page.isVisible('#discard-settings'), false)
        await action('licenses')
        await page.waitForSelector('.license-list')
        assert.equal(await page.locator('.license-list details').count(), 16)
        assert.match(await page.textContent('.license-list'), /markdown-it/)
        assert.match(await page.textContent('.license-list'), /dompurify/)
        assert.match(await page.textContent('.license-list'), /SIL Open Font License/)
        await click('.license-list summary')
        await snap('interface-licenses')
        await click('#dialog button')
        await action('link')
        await page.waitForSelector('#pair')
        assert.equal(await page.isDisabled('#client-desktop'), true)
        assert.equal(await page.isDisabled('#client_yolo'), true)
        assert.deepEqual((await calls('bridge')).at(-1).data.access, { desktop: false, research: true })
        await snap('bridge-access')
        await click('#phone-toggle')
        await page.waitForSelector('#phone-command')
        await page.locator('#phone-panel').evaluate((panel) => panel.scrollIntoView({ block: 'center' }))
        await snap('phone-setup')
        await page.locator('#phone-panel').screenshot({
          path: join(out, name + '-phone-panel.png'),
          animations: 'disabled',
        })
        assert.match(await page.textContent('#phone-command'), /127\.0\.0\.1:17214/)
        assert.equal(await page.textContent('#phone-code'), '')
        await click('#phone-reveal')
        await page.waitForFunction(() => document.querySelector('#phone-code').textContent === 'ABCD EF12 3456')
        await page.evaluate(() => window.dispatchEvent(new Event('blur')))
        assert.equal(await page.textContent('#phone-code'), '')
        await page.evaluate(() => window.lab.disconnectPhone())
        await page.waitForSelector('#phone-cleanup')
        assert.match(await page.textContent('#phone-cleanup'), /Ctrl\+C/)
        await click('#phone-dismiss')
        assert(await page.isHidden('#phone-cleanup'))
        await click('#phone-toggle')
        await page.waitForSelector('#phone-setup')
        await click('#phone-toggle')
        await page.waitForSelector('#phone-setup', { state: 'hidden' })
        await page.waitForSelector('#phone-cleanup')
        await click('#phone-dismiss')
        await action('config')
        await page.waitForSelector('#config-text')
        for (const format of ['desktop', 'editor', 'toml', 'command']) {
          await page.selectOption('#format-choice', format)
          const config = await page.inputValue('#config-text')
          assert.match(config, /Hover.app/)
          assert.doesNotMatch(config, /mock-session|[Tt]oken|17213/)
          if (format === 'desktop') {
            assert.deepEqual(JSON.parse(config).mcpServers.reflexdesk.args, ['mcp'])
            await snap('client-config')
          }
        }
        await click('#close-config')
        await action('reveal')
        assert.equal(await page.getAttribute('#pair', 'type'), 'text')
        await click('[data-panel=voice]')
        assert.equal(await page.getAttribute('#pair', 'type'), 'password')
        await click('[data-panel=integrations]')
        await action('link')
        await page.waitForSelector('#pair', { state: 'hidden' })
        assert.equal(await page.inputValue('#pair'), '')
        assert.equal(await page.isDisabled('#client_yolo'), false)
        await click('[data-panel=planner]')
        const saveCount = (await calls('prefs')).length
        await page.selectOption('#planner', 'anthropic')
        await action('probe')
        await page.waitForSelector('#probe-result[data-tone=bad]')
        assert.match(await page.innerText('#probe-result'), /401/)
        assert.equal((await calls('prefs')).length, saveCount)
        assert.equal(await page.inputValue('#vessel'), 'claude')
        await page.selectOption('#planner', 'local')
        await click('[data-preset=cliproxy]')
        assert.equal(await page.inputValue('#local_url'), 'http://127.0.0.1:8317/v1')
        assert.equal(await page.inputValue('#local_protocol'), 'chat')
        assert.equal((await calls('prefs')).length, saveCount)
        await snap('cli-proxy')
        await click('[data-preset=studio]')
        assert.equal(await page.inputValue('#local_url'), 'http://127.0.0.1:1234/v1')
        await click('[data-preset=ollama]')
        assert.equal(await page.inputValue('#local_protocol'), 'ollama')
        await action('models')
        await page.selectOption('#discovered-models', 'local/second')
        assert.equal(await page.inputValue('#local_model'), 'local/second')
        await action('probe')
        await page.waitForSelector('#probe-result[data-tone=good]')
        await snap('providers-local')
        const keyCountBeforeReset = (await calls('key')).length
        assert.equal(await page.isVisible('#compatible-edits'), false)
        await page.selectOption('#planner', 'compatible')
        await page.evaluate(() => {
          lab.state.router_key = true
          lab.fire('settings', lab.state)
        })
        await click('[data-preset=router]')
        assert.match(await page.innerText('#planner-key'), /Available/)
        await click('[data-preset=trustedrouter]')
        assert.equal(await page.inputValue('#compatible_url'), 'https://api.trustedrouter.com/v1')
        assert.equal(await page.inputValue('#compatible_protocol'), 'chat')
        assert.match(await page.innerText('#planner-key'), /Add API key/)
        await page.evaluate(() => {
          lab.state.trustedrouter_key = true
          lab.fire('settings', lab.state)
        })
        await page.waitForFunction(() => document.querySelector('#planner-key').textContent.includes('Available'))
        await action('models')
        await page.waitForSelector('#discovered-models')
        assert.equal((await calls('list_models')).at(-1).data.draft.compatible_url, 'https://api.trustedrouter.com/v1')
        await snap('providers-trustedrouter')
        await page.fill('#compatible_url', 'https://api.trustedrouter.com.example.org/v1')
        assert.match(await page.innerText('#planner-key'), /Add API key/)
        await page.evaluate(() => {
          delete lab.state.router_key
          delete lab.state.trustedrouter_key
          lab.fire('settings', lab.state)
        })
        await page.fill('#compatible_url', 'https://127.0.0.1:11434')
        await page.fill('#compatible_model', 'unfinished')
        await page.selectOption('#compatible_protocol', 'responses')
        await page.selectOption('#planner', 'local')
        await page.waitForSelector('#compatible-edits')
        await action('models')
        await page.waitForSelector('#discovered-models')
        await action('probe')
        await page.waitForSelector('#probe-result[data-tone=good]')
        const localCheck = (await calls('test_provider')).at(-1).data.draft
        assert.equal(localCheck.vessel, 'local')
        assert.equal(localCheck.compatible_url, 'https://127.0.0.1:11434')
        await snap('ollama-recovery')
        await action('reset-compatible')
        assert.equal(await page.isVisible('#compatible-edits'), false)
        assert.equal(await page.inputValue('#compatible_url'), 'https://example.org/v1')
        assert.equal(await page.inputValue('#compatible_model'), 'test')
        assert.equal(await page.inputValue('#compatible_protocol'), 'chat')
        assert.equal(await page.inputValue('#local_url'), 'http://127.0.0.1:11434')
        assert.equal(await page.inputValue('#local_protocol'), 'ollama')
        assert.equal(await page.inputValue('#local_model'), 'local/second')
        assert.equal((await calls('prefs')).length, saveCount)
        assert.equal((await calls('key')).length, keyCountBeforeReset)

        await page.fill('#local_model', 'pause-test')
        await action('probe')
        await page.waitForFunction(() => !!lab.finish)
        await page.selectOption('#planner', 'compatible')
        await page.evaluate(() => lab.finish())
        await page.waitForSelector('[data-action=probe]:enabled')
        assert.equal(await page.isVisible('#probe-result'), false)
        await page.fill('#compatible_model', 'chosen-model')
        await page.selectOption('#compatible_protocol', 'responses')
        await action('refresh')
        assert.equal(await page.inputValue('#compatible_model'), 'chosen-model')
        assert.equal(await page.inputValue('#compatible_protocol'), 'responses')
        await page.selectOption('#vessel', 'gemini')
        assert.equal(await page.inputValue('#vessel'), 'claude')
        assert.equal(await page.inputValue('#compatible_model'), 'chosen-model')
        assert.equal((await calls('prefs')).length, saveCount)
        await snap('providers-custom')
        await action('discard')
        assert.equal(await page.inputValue('#planner'), 'claude')
        await page.selectOption('#codex_profile', 'missing')
        await page.waitForSelector('[data-guide=codex]')
        await page.selectOption('#codex_profile', 'api')
        await page.waitForFunction(() =>
          document.querySelector('#codex-auth').innerText.includes('API billing'),
        )
        assert.equal(await page.isVisible('[data-use=codex]'), false)
        await page.selectOption('#codex_profile', 'work')
        await click('[data-login=codex]')
        await page.waitForSelector('#login-stage')
        // WebKit's Playwright interceptor can receive a keyboard-originated
        // event with no pointer coordinates when sign-in opens. Check the
        // rendered hit target and click its measured center directly.
        const reopen = page.locator('[data-auth=reopen]')
        await reopen.scrollIntoViewIfNeeded()
        const center = await reopen.evaluate((el) => {
          const rect = el.getBoundingClientRect()
          const x = rect.left + rect.width / 2
          const y = rect.top + rect.height / 2
          if (!el.contains(document.elementFromPoint(x, y))) throw Error('Reopen browser is covered')
          el.addEventListener('click', (e) => { if (e.isTrusted) el.dataset.clicked = 'true' }, { once: true })
          return { x, y }
        })
        await page.mouse.click(center.x, center.y)
        assert.equal(await reopen.getAttribute('data-clicked'), 'true')
        await click('[data-auth=cancel]')
        await page.waitForSelector('#login-stage', { state: 'hidden' })
        await click('[data-add-account=claude]')
        await page.fill('#profile-slug', 'team-2')
        await click('#profile-form .primary')
        await page.waitForSelector('#profile-form', { state: 'hidden' })
        assert.equal(await page.inputValue('#claude_profile'), 'team-2')
        await click('[data-login=claude]')
        await click('#one-time summary')
        await snap('providers-sign-in')
        const switched = 'Hover now uses Claude CLI, because Local was not ready. You can change this in Connections.'
        await page.evaluate((notice) => { lab.loginNotice = notice }, switched)
        await page.fill('#sign-in-code', 'fixture')
        await click('[data-auth=code]')
        await page.waitForSelector('#login-stage', { state: 'hidden' })
        assert.equal(await page.inputValue('#sign-in-code'), '')
        await page.waitForFunction(() =>
          document.querySelector('#claude-auth').innerText.includes('Signed in'),
        )
        await page.waitForFunction((notice) => document.querySelector('#notice').textContent === notice, switched)
        assert.equal((await calls('prefs')).length, saveCount)
        assert.equal(await page.inputValue('#answer_route'), 'off')
        assert.match(await page.innerText('#answer-health'), /No answers/)
        const testsBeforeRefresh = (await calls('test_provider')).length
        await page.selectOption('#answer_route', 'local_fallback')
        assert.match(await page.innerText('#route-detail'), /configured local server/)
        await page.selectOption('#answer_route', 'retry')
        assert.match(await page.innerText('#route-detail'), /Native Gemini/)
        await page.selectOption('#answer_route', 'helium')
        assert.match(await page.innerText('#route-detail'), /Codex.*Google.*Helium/)
        await page.selectOption('#answer_route', 'rescue')
        assert.equal(await page.innerText('#answer_route option:checked'), 'Helium with local recovery')
        const recovery = await page.innerText('#route-detail')
        assert.match(recovery, /Neon or Carbon.*Helium.*configured local server.*Helium alone falls back to local/)
        assert.match(recovery, /Codex selected.*Helium.*local.*Codex.*Without a Google key.*Codex runs directly/)
        assert.match(recovery, /refused local connection.*Codex.*forward requests.*60 seconds.*Test bypasses/)
        assert.match(await page.innerText('#route-scope'), /standalone.*Voice and Decision.*three distinct attempts.*two cloud attempts.*429, 500, 502, 503 or 504 without Retry-After/)
        await page.evaluate(() => {
          lab.state.answer_health = [
            { model: 'Local', status: 'ok', kind: 'rescue', latency_ms: 90, age_secs: 1, attempts: 1, failures: 0, cooldown_secs: 0 },
            { model: 'Neon', status: '429', kind: 'primary', latency_ms: 70, age_secs: 2, attempts: 1, failures: 1, cooldown_secs: 58 },
            { model: 'Helium', status: 'ok', kind: 'test', latency_ms: 240, age_secs: 3, attempts: 2, failures: 1, cooldown_secs: 0 },
          ]
        })
        await action('refresh')
        await page.waitForSelector('#answer-health .provider-line')
        assert.match(await page.innerText('#answer-health'), /Helium · ok\s+test · 240 ms · 3 s ago · Attempts 2 · Failures 1/)
        assert.match(await page.innerText('#answer-health'), /Local · ok\s+rescue[\s\S]*Neon · 429[\s\S]*skips this model for 58 s/)
        await page.evaluate(() => { lab.state.answer_health[1].cooldown_secs = 0 })
        await action('refresh')
        await page.waitForFunction(() => !document.querySelector('#answer-health').innerText.includes('skips this model'))
        assert.equal((await calls('test_provider')).length, testsBeforeRefresh)
        assert.equal(await page.inputValue('#answer_route'), 'rescue')
        await page.selectOption('#answer_route', 'subscription')
        assert.equal(await page.innerText('#answer_route option:checked'), 'Subscription first')
        const subscription = await page.innerText('#route-detail')
        assert.match(subscription, /opt in.*Codex selected.*Codex, then Claude Code, then the configured local server/)
        assert.match(subscription, /Claude selected.*Claude Code, then Codex, then local.*Other execution models are unchanged/)
        assert.match(subscription, /subscription sign-in.*API keys and tokens do not qualify.*no paid API routes.*charge for extra usage/)
        assert.match(subscription, /missing or unavailable CLI.*usage limit.*60 seconds/)
        assert.match(await page.innerText('#route-scope'), /never retries actions.*Subscription first.*three distinct attempts/)
        assert.equal(await page.evaluate(() => lab.state.prefs.answer_route), 'off')
        await click('#local_only + .switch')
        assert.equal(await page.isDisabled('#answer_route'), true)
        assert.match(await page.innerText('#route-detail'), /Device only overrides/)
        assert.equal(await page.inputValue('#planner'), 'local')
        assert.equal(await page.inputValue('#voice'), 'text')
        for (const id of ['reflex', 'embedding', 'allow-workspace']) {
          assert.equal(await page.isChecked('#' + id), false)
          assert.equal(await page.isDisabled('#' + id), true)
        }
        await snap('providers-local-only')
        await action('discard')
        assert.equal(await page.inputValue('#planner'), 'claude')
        assert.equal(await page.inputValue('#voice'), 'fish')
        assert.equal(await page.isDisabled('#answer_route'), false)
        assert.equal(await page.inputValue('#answer_route'), 'off')
        await page.selectOption('#planner', 'helium')
        assert(await page.isVisible('#planner-key'))
        assert.match(await page.innerText('#planner-hint'), /Google AI/)
        await action('probe')
        await page.waitForSelector('#probe-result[data-tone=good]')
        assert.equal((await calls('test_provider')).at(-1).data.draft.vessel, 'helium')
        assert.equal(await page.inputValue('#vessel'), 'claude')
        await page.selectOption('#planner', 'gemini')
        await page.evaluate(() => {
          lab.state.settings_id = 'different'
          lab.state.prefs.vessel = 'anthropic'
          lab.fire('settings', lab.state)
        })
        assert.match(await page.innerText('#save-hint'), /Discard this draft/)
        await click('.save-bar .primary')
        assert.equal(await page.inputValue('#vessel'), 'anthropic')
        await action('discard')
        // A field changed only elsewhere joins the draft instead of blocking it.
        await page.waitForSelector('#discard-settings', { state: 'hidden' })
        await page.fill('#budget', '2')
        await page.selectOption('#answer_route', 'local')
        assert.match(await page.innerText('#route-detail'), /Ollama.*no cloud fallback.*Decision and voice/)
        await page.evaluate(() => {
          lab.state.settings_id = 'connected-elsewhere'
          lab.state.prefs.vessel = 'claude'
          lab.fire('settings', lab.state)
        })
        assert.equal(await page.inputValue('#planner'), 'claude')
        assert.equal(await page.innerText('#save-hint'), 'Unsaved changes')
        await click('.save-bar .primary')
        await page.waitForFunction(() => lab.state.prefs.budget === 2)
        assert.equal(await page.evaluate(() => lab.state.prefs.answer_route), 'local')
        assert.equal(await page.evaluate(() => lab.state.prefs.vessel), 'claude')
        await page.waitForSelector('#discard-settings', { state: 'hidden' })
        await page.selectOption('#answer_route', 'rescue')
        await click('.save-bar .primary')
        await page.waitForFunction(() => lab.state.prefs.answer_route === 'rescue')
        await page.waitForSelector('#discard-settings', { state: 'hidden' })
        assert.equal(await page.inputValue('#answer_route'), 'rescue')
        await page.selectOption('#answer_route', 'subscription')
        await click('.save-bar .primary')
        await page.waitForFunction(() => lab.state.prefs.answer_route === 'subscription')
        await page.waitForSelector('#discard-settings', { state: 'hidden' })
        assert.equal(await page.inputValue('#answer_route'), 'subscription')
        await page.selectOption('#planner', 'codex')
        await page.selectOption('#codex_preset','standard')
        await page.fill('#codex_model', 'example-model')
        // A mode change elsewhere is not on this form, so the draft can still be saved.
        await page.evaluate(() => {
          lab.state.settings_id = 'mode-changed'
          lab.state.prefs.control_mode = 'yolo'
          lab.fire('settings', lab.state)
        })
        assert.equal(await page.innerText('#save-hint'), 'Unsaved changes')
        await click('.save-bar .primary')
        await page.waitForFunction(() => lab.state.prefs.vessel === 'codex')
        assert.equal(await page.inputValue('#vessel'), 'codex')
        assert.equal(await page.evaluate(() => lab.state.prefs.codex_model), 'example-model')
        await page.evaluate(() => {
          lab.previous = structuredClone(lab.state)
          Object.assign(lab.state.prefs, {
            vessel: 'local',
            voice: 'text',
            local_only: true,
            reflex: false,
            workspace: false,
            embedding: false,
          })
          lab.fire('settings', lab.state)
        })
        await tab('session')
        await action('choose-voice')
        for (const id of ['gemini', 'duplex', 'gemini4', 'fish'])
          assert(await page.isDisabled('[data-service=' + id + ']'))
        assert(await page.isEnabled('[data-service=text]'))
        assert(await page.isDisabled('#vessel'))
        await snap('local-voice')
        await action('dismiss-voice')
        await page.evaluate(() => {
          Object.assign(lab.state, lab.previous)
          lab.fire('settings', lab.state)
        })
        await tab('connections')
        checks.push(
          name +
            ' subscription profiles, login cancellation, model discovery, isolated checks, local-only policy, stale drafts',
        )
        await click('[data-panel=integrations]')
        await action('link')
        assert.ok(await page.isVisible('#pair'))
        await action('link')
        await click('[data-panel="keys"]')
        await click('[data-key="google"]')
        await snap('credential')
        await click('#cancel-key')
        await page.waitForSelector('#credential', { state: 'detached' })
        await click('[data-key="google"]')
        await page.evaluate(() => { lab.keyFailure = 'Could not save the key in your system credential store' })
        await page.fill('#credential input', 'pasted-fixture')
        await click('#credential .primary')
        await page.getByText('Could not save the key in your system credential store').waitFor()
        assert.equal(await page.inputValue('#credential input'), 'pasted-fixture')
        await snap('credential-failed')
        await page.evaluate(() => { lab.keyFailure = '' })
        await click('#credential .primary')
        await page.waitForSelector('#credential', { state: 'detached' })
        assert.deepEqual((await calls('key')).at(-1).data.value, 'pasted-fixture')
        await click('[data-key="local"]')
        assert.equal(await page.inputValue('#credential input'), '')
        await snap('local-key')
        await page.fill('#credential input', 'cancel-fixture')
        await click('#cancel-key')
        await page.waitForSelector('#credential', { state: 'detached' })
        assert.equal((await calls('local_key')).length, 0)
        await click('[data-key="local"]')
        assert.equal(await page.inputValue('#credential input'), '')
        await click('#credential button.primary')
        await page.waitForFunction(() => document.querySelector('#key-local').textContent.includes('Tested this session'))
        assert.equal((await calls('local_key')).at(-1).data.value, '')
        await click('[data-key="local"]')
        assert.equal(await page.inputValue('#credential input'), '')
        await click('#remove-key')
        await page.waitForFunction(() => document.querySelector('#key-local').textContent === 'No key')
        assert.equal((await calls('local_key')).at(-1).data.action, 'forget')
        checks.push(name + ' local key dialog, cancellation, session test and removal')
        await tab('research')
        await page.fill('#query', 'Collect two samples')
        await page.fill('#columns', 'title, summary')
        await click('#lookup button')
        await page.waitForSelector('[data-row]')
        await snap('research-results')
        const firstCell = page.locator('[data-row="0"]').first()
        assert.match(await firstCell.getAttribute('aria-description'), /^Row 1, /)
        assert(
          await page
            .getByRole('button', { name: await firstCell.innerText(), exact: true })
            .first()
            .isVisible(),
        )
        assert.equal((await calls('research')).at(-1).data.columns, 'title, summary')
        assert.equal(await page.locator('#results img').count(), 0)
        await click('[data-row="0"]')
        await click('#dialog button')
        await tab('studio')
        await emit('dataset', {
          id: 'second',
          serial: 2,
          origin: 'mcp',
          mode: 'scrape',
          pages: 1,
          rows: [{ title: 'New client result' }],
        })
        assert(await page.isVisible('#studio'))
        await tab('research')
        assert.equal(await page.inputValue('#table-choice'), 'first')
        for (const format of ['csv', 'tsv', 'ndjson', 'json']) {
          await click('[data-format=' + format + ']')
          assert.deepEqual((await calls('export')).at(-1).data, { format, id: 'first' })
        }
        await page.selectOption('#table-choice', 'second')
        assert.match(await page.innerText('#results tbody'), /New client result/)
        await click('[data-format=csv]')
        assert.deepEqual((await calls('export')).at(-1).data, { format: 'csv', id: 'second' })
        await emit('dataset', {
          id: 'third',
          serial: 3,
          origin: 'voice',
          mode: 'dataset',
          pages: 2,
          rows: Array.from({ length: 123 }, (_, n) => ({ title: 'Row ' + n, code: n })),
        })
        assert.equal(await page.locator('#results tbody tr').count(), 60)
        await click('[data-page="1"]')
        await click('[data-page="1"]')
        assert.equal(await page.locator('#results tbody tr').count(), 3)
        await snap('research-pages')
        await click('[data-clear-tables]')
        await click('#dialog button[value=yes]')
        await page.waitForSelector('#table-choice', { state: 'detached' })
        await emit('dataset', {
          id: 'first',
          serial: 1,
          origin: 'local',
          mode: 'dataset',
          rows: [{ title: 'Old message' }],
        })
        assert.equal(await page.locator('#table-choice').count(), 0)
        await tab('studio')
        await snap('studio')
        await page.fill('#title-text', 'A sample headline')
        await action('add-title')
        await action('pin')
        await click('#canvas')
        await page.selectOption('#resolution', '4K')
        await page.fill('#prompt', 'Example')
        await click('#render button')
        await page.waitForSelector('[data-version]')
        assert.equal(await page.inputValue('#resolution'), '1K')
        await action('circle')
        await click('#canvas')
        await action('undo')
        await snap('studio-edited')
        const apply = async (reqId, control) => emit('ui_request', { reqId, control })
        await apply('cmp', { action: 'compare' })
        await apply('grade1', { action: 'color_grade', field: 'warmth', delta: 16 })
        await apply('grade1', { action: 'color_grade', field: 'warmth', delta: 16 })
        assert.equal(await page.inputValue('[data-filter=warmth]'), '16')
        assert.equal((await calls('ui_ack')).filter((e) => e.data.reqId === 'grade1').length, 1)
        await apply('pin1', { action: 'drop_pin', x: 0.25, y: 0.75 })
        await apply('circle1', { action: 'draw_circle', x: 0.75, y: 0.25 })
        assert((await calls('ui_ack')).every((e) => e.data.acked))
        await snap('studio-voice')
        const importVersion = async (id, url) => {
          await apply(id, { action: 'load_image', url, prompt: '' })
          await page.waitForFunction(
            (id) => lab.calls.some((c) => c.op === 'ui_ack' && c.data.reqId === id && c.data.acked),
            id,
          )
        }
        const versions = await page.evaluate(() =>
          ['blue', 'red'].map((color) => {
            const source = document.createElement('canvas')
            const ctx = source.getContext('2d')
            ctx.fillStyle = color
            ctx.fillRect(0, 0, source.width, source.height)
            return source.toDataURL()
          }),
        )
        await page.fill('#prompt', 'An unsent idea')
        await tab('session')
        await emit('studio_start', {req_id: 'make-one', size: '1K', ratio: '1:1', prompt: 'A blue boat'})
        assert(await page.isVisible('#busy'))
        assert.match(await page.innerText('#busy'), /Generating · 1K/)
        assert.equal(await page.inputValue('#prompt'), 'An unsent idea')
        assert.equal(await page.getAttribute('#busy', 'title'), 'A blue boat')
        await emit('settled', {req_id: 'previous-image'})
        assert(await page.isVisible('#busy'))
        await snap('studio-live-task')
        await emit('settled', {req_id: 'make-one'})
        await page.waitForSelector('#busy', {state:'hidden'})
        await importVersion('first', versions[0])
        await apply('layer-on-first', { action: 'add_text', text: 'Keep me' })
        const pixels = () => page.evaluate(() => document.querySelector('#canvas').toDataURL())
        const firstPaint = await pixels()
        await importVersion('second', versions[1])
        await apply('revise-current', { action: 'color_grade', field: 'warmth', delta: 14 })
        await importVersion('same-current', versions[1])
        assert.equal(await page.inputValue('[data-filter=warmth]'), '14')
        await importVersion('reopen-first', versions[0])
        assert.equal(await page.locator('[data-version]').count(), 3)
        assert.equal(await page.locator('[data-version][aria-pressed=true]').innerText(), 'V2')
        assert.equal(await pixels(), firstPaint)
        await click('[data-version="2"]')
        assert.equal(await page.inputValue('[data-filter=warmth]'), '14')
        await action('undo')
        assert.equal(await pixels(), firstPaint)
        assert.deepEqual(
          await page.evaluate(() => [
            ...document.querySelector('#canvas').getContext('2d').getImageData(1, 1, 1, 1).data,
          ]),
          [0, 0, 255, 255],
        )
        await page.evaluate(() => {
          lab.hold = true
        })
        await click('#render button')
        await page.waitForFunction(() => !!lab.finish)
        await apply('blocked', { action: 'add_text', text: 'Do not add' })
        assert.equal((await calls('ui_ack')).at(-1).data.acked, false)
        await page.evaluate(() => {
          lab.hold = false
          lab.finish()
        })
        await page.waitForSelector('#busy', { state: 'hidden' })
        await apply('navigate', { action: 'navigate', tab: 'code' })
        await page.waitForSelector('#code-job')
        await page.setInputFiles('#source-file', {
          name: 'sample.js',
          mimeType: 'text/javascript',
          buffer: Buffer.from('export const sum = (a, b) => a - b;\n'),
        })
        await page.fill('#code-goal', 'Fix the addition operator')
        await click('#propose')
        assert.equal((await calls('propose_code')).length, 0)
        await click('#dialog [value=yes]')
        await page.waitForSelector('#proposal .plus')
        assert.match(await page.locator('#proposal').textContent(), /a \+ b/)
        await snap('code-diff')
        await action('export-code')
        assert.equal((await calls('export')).at(-1).data.format, 'patch')
        await action('toggle-diff')
        assert.equal(await page.textContent('#proposal'), 'export const sum = (a, b) => a + b;\n')
        await action('clear-code')
        await page.evaluate(() => {
          lab.workflows = [{
            name: 'Weekly "report" for Ops',
            request: 'Refresh the current report',
            steps: [{ operation: 'Read the visible report', check: 'Verify the project' }],
            follow_up: [{ operation: 'Close the report tabs', check: 'Keep the original tab' }],
          }]
        })
        await tab('memory')
        await page.waitForSelector('.workflow-row summary')
        await click('.workflow-row summary')
        assert.match(await page.textContent('.workflow-row details'), /Close the report tabs/)
        await page.fill('#find-note', 'unknown')
        assert.match(await page.textContent('#saved-workflows'), /No matching workflows/)
        await page.fill('#find-note', 'report')
        assert.equal(await page.locator('.workflow-row').count(), 1)
        await click('[data-workflow]')
        assert.equal(await page.inputValue('#goal'), 'Use workflow "Weekly \\"report\\" for Ops" for Refresh the current report')
        await page.fill('#goal', '')
        await tab('memory')
        await page.evaluate(() => {
          lab.workflows.push({ name: 'Refresh pricing', request: 'Read the current prices', steps: [] })
          lab.fire('workflows_changed', {})
        })
        await page.fill('#find-note', '')
        await page.waitForFunction(() => document.querySelectorAll('.workflow-row').length === 2)
        await page.fill('#fact', 'Save this sample')
        await click('#notes button')
        await page.waitForSelector('[data-action=forget]')
        await action('forget')
        await click('#dialog [value=yes]')
        await page.waitForSelector('[data-action=forget]', { state: 'hidden' })
        await tab('workspace')
        assert(await page.isHidden('#inbox'))
        await page.waitForFunction(() => document.querySelector('#briefing-status').textContent.includes('hermes-briefing.py'))
        assert(await page.isDisabled('#briefing-toggle'))
        assert.equal((await calls('briefing_enabled')).length, 0)
        await snap('workspace-setup')
        const jobs = page.locator('#background-jobs')
        assert(await page.isDisabled('#background-start'))
        assert.deepEqual((await calls('background')).at(-1).data, {})
        await page.evaluate(() => { lab.offline = true })
        await click('#background-refresh')
        await page.waitForFunction(() => document.querySelector('#background-status').textContent.includes('Retrying'))
        await page.evaluate(() => {
          lab.offline = false
          lab.background = {
            ready: true, approval_pending: true, jobs: [
              { id: 't', origin: 'telegram', kind: 'research', state: 'running', delivery: 'none', at: 1700000002, result: null },
              { id: 's', origin: 'schedule', kind: 'weather', state: 'completed', delivery: 'sent', at: 1700000001, result: '<button>Approve</button><img src=x>' },
              { id: 'f', origin: 'telegram', kind: 'briefing', state: 'failed', delivery: 'failed', at: 1700000000, result: 'Feed unavailable' },
            ],
          }
        })
        await page.waitForSelector('#background-start:enabled')
        assert.match(await page.textContent('#background-status'), /Approval pending.*locally/)
        assert.match(await jobs.textContent(), /research · telegram · running.*weather · schedule · completed.*Delivery: sent.*<button>Approve.*Delivery: failed.*Feed unavailable/)
        assert.equal(await jobs.locator('button,img,a').count(), 1)
        await click('#background-start')
        await page.waitForFunction(() => document.querySelector('#background-jobs').textContent.startsWith('briefing · desktop · queued'))
        assert.deepEqual((await calls('background_start')).map((x) => x.data), [{}])
        assert.equal((await calls('briefing_enabled')).length, 0)
        assert.equal(await jobs.locator('button').count(), 2)
        await snap('background-tasks')
        await jobs.locator('button').first().click()
        await page.waitForFunction(() => document.querySelector('#background-jobs').textContent.includes('cancelled'))
        assert.equal(await jobs.locator('button').count(), 1)
        await click('#background-jobs button')
        assert.deepEqual((await calls('background_cancel')).map((x) => x.data), [{ id: 'desktop-1' }, { id: 't' }])
        await page.evaluate(() => { lab.background = { ready: true, approval_pending: false, jobs: [] } })
        await click('#background-refresh')
        await page.waitForFunction(() => document.querySelector('#background-jobs').textContent.includes('No recent tasks'))
        checks.push(name + ' background tasks, offline recovery, local approval notice, inert results, one-time start and cancellation')
        await page.evaluate(() => {
          lab.briefing.configured = true
          lab.briefing.last_tick = Math.floor(Date.now() / 1000)
          lab.briefing.draft = {
            day: '2026-12-29', calendar: ['09:00 <button>Sample meeting</button>'],
            news: [{ title: '<img src=x> Sample', url: 'https://example.invalid/news' }], missing: [],
          }
        })
        await click('#briefing-refresh')
        await click('#briefing-toggle')
        await page.waitForSelector('#briefing-draft')
        const briefingDraft = page.locator('#briefing-draft')
        assert.match(await briefingDraft.textContent(), /Pending review.*Sample calendar.*<button>Sample meeting.*Public news.*<img src=x> Sample.*example.invalid/)
        assert.equal(await briefingDraft.locator('a,button,img').count(), 0)
        await page.evaluate(() => {
          lab.briefing.draft.news = [
            { topic: 'Technology', title: 'New chip', url: 'https://example.invalid/chip', summary: 'Chip details' },
            { topic: 'World', title: '<img src=x> Summit', url: '<a href="#">Source</a>', summary: '<button>Read more</button>' },
            { topic: 'Technology', title: 'New phone', url: 'https://example.invalid/phone' },
          ]
        })
        await click('#briefing-refresh')
        await page.waitForFunction(() => document.querySelector('#briefing-draft').textContent.includes('New phone'))
        assert.match(await briefingDraft.textContent(), /World<img src=x> Summit.*<a href="#">Source<\/a>.*<button>Read more<\/button>.*TechnologyNew chip.*Chip details.*New phone/)
        assert.equal(await briefingDraft.locator('a,button,img').count(), 0)
        await snap('briefing-review')
        await page.evaluate(() => {
          const draft = lab.briefing.draft
          draft.news = draft.news.filter((item) => item.topic === 'Technology')
          draft.missing = ['World']
        })
        await click('#briefing-refresh')
        await page.waitForFunction(() => document.querySelector('#briefing-draft').textContent.includes('Missing World'))
        assert.match(await briefingDraft.textContent(), /Missing World.*Sample meeting.*TechnologyNew chip.*Chip details.*New phone/)
        assert.doesNotMatch(await briefingDraft.textContent(), /Summit/)
        await page.evaluate(() => {
          lab.briefing.last_tick -= 240
          Object.assign(lab.briefing.draft, { day: '2001-01-01', news: [], missing: ['news'] })
        })
        await click('#briefing-refresh')
        await page.waitForFunction(() => document.querySelector('#briefing-status').textContent.includes('Run the Hermes companion'))
        assert.match(await briefingDraft.textContent(), /Stale draft.*Partial draft · Missing news.*Sample meeting/)
        await click('#briefing-toggle')
        await page.waitForFunction(() => document.querySelector('#briefing-status').textContent.startsWith('Off'))
        assert(await briefingDraft.isHidden())
        assert.deepEqual((await calls('briefing_enabled')).map((x) => x.data), [{ enabled: true }, { enabled: false }])
        assert.deepEqual((await calls('briefing')).at(-1).data, {})
        checks.push(name + ' morning briefing setup, legacy and grouped news, inert summaries, partial draft and disable')
        await click('#workspace-setup button')
        assert(await page.isVisible('#allow-workspace'))
        await click('#allow-workspace + .switch')
        await click('.save-bar .primary')
        await page.waitForFunction(() => lab.state.prefs.workspace)
        await tab('workspace')
        assert(await page.isVisible('#inbox'))
        assert(await page.isHidden('#workspace-setup'))
        await snap('workspace-ready')
        await action('calendar')
        await page.waitForSelector('#matches .result-row')
        await snap('workspace')
        await page.fill('#mail-search', 'workshop')
        await click('#inbox button[type=submit],#inbox button:not([type])')
        await click('[data-reply]')
        await page.fill('#reply', 'Thank you for the details.')
        await click('#draft button')
        await click('#dialog [value=no]')
        assert(!(await calls('workspace')).some((x) => x.data.kind === 'draft'))
        await page.evaluate(() => {
          lab.state.prefs.workspace = false
          lab.fire('settings', lab.state)
        })
        assert(await page.isHidden('#draft'))
        assert.equal(await page.inputValue('#reply'), '')
        assert.equal(await page.inputValue('#mail-search'), '')
        assert.equal(await page.innerText('#matches'), '')
        await tab('session')
        await page.setViewportSize({ width: 940, height: 660 })
        await snap('minimum')
        for (const id of ['research', 'studio', 'memory', 'workspace', 'code', 'connections']) {
          await tab(id)
          await snap('minimum-' + id)
        }
        await click('[data-panel=planner]')
        for (const id of ['compatible', 'local', 'claude', 'openai']) {
          await page.selectOption('#planner', id)
          await snap('minimum-provider-' + id)
        }
        checks.push(name + ' console switching, replay, export, studio, memory, workspace, secure text')
      } else if (surface === 'widget') {
        assert.equal(await page.locator('[role="combobox"]').count(), 0)
        assert.equal(await page.locator('.choice-menu').count(), 0)
        const size = (width, height) => page.setViewportSize({ width, height })
        const bar = async () => {
          await size(424, 52)
          await page.waitForSelector('.instrument.bar:not(.first-use)')
          assert(await page.isVisible('#goal'))
          assert.equal(await page.evaluate(() => document.activeElement.id), 'goal')
          assert(await page.isHidden('.widget-strip'))
          assert(await page.isHidden('#widget-drawer'))
          assert(await page.isHidden('#widget-banner'))
        }
        const settings = async () => {
          await action('controls')
          await size(472, 232)
          await page.waitForSelector('[data-mode=drive]')
        }
        const pill = async () => {
          await page.waitForSelector('.compact')
          await page.evaluate(
            () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done))),
          )
          const resize = (await calls('resize_widget')).at(-1).data
          assert.equal(resize.view, 'compact')
          assert(resize.width >= 100 && resize.width <= 332)
          await size(resize.width, 72)
          assert(await page.isVisible('.task-mark'))
          assert(await page.isHidden('#goal'))
        }
        assert(await page.isVisible('.welcome-line'))
        assert.equal((await calls('show')).length, 0)
        assert.equal((await calls('permission')).length, 0)
        assert.equal((await calls('voice_open')).length, 0)
        await page.evaluate(() => document.querySelector('[data-action=start-yolo]').click())
        assert.equal((await calls('mode')).length, 0)
        await action('keep-drive')
        await size(472, 204)
        await snap('widget-screen-choice')
        await page.waitForSelector('#widget-banner [data-action=enable-screen]')
        assert.equal((await calls('enable_screen')).length, 0)
        assert.equal((await calls('permission')).length, 0)
        assert.equal((await calls('run')).length, 0)
        // With access settled, setup moves on to a model that cannot answer yet.
        await page.evaluate(() => {
          lab.state.needs = 'Hover could not read the saved Anthropic key. Allow access in your system credential store, then press Refresh in Connections'
          lab.fire('settings', lab.state)
        })
        await action('enable-screen')
        await page.getByText(/could not read the saved Anthropic key/).waitFor()
        assert.equal(await page.innerText('.status'), 'Set up a model')
        await snap('widget-model-needed')
        await click('#widget-banner [data-action=connections]')
        assert.deepEqual((await calls('show')).at(-1).data, { surface: 'console', tab: 'connections', panel: 'planner' })
        await page.evaluate(() => {
          lab.state.needs = ''
          lab.state.prefs.screen = false
          lab.fire('settings', lab.state)
          const keep = lab.calls.filter((c) => c.op !== 'show' && c.op !== 'enable_screen')
          lab.calls.splice(0, lab.calls.length, ...keep)
        })
        await click('#widget-banner [data-action=compose]')
        await bar()
        assert.equal((await calls('dismiss_intro')).length, 1)
        assert.equal(await page.innerText('.quick-mode'), 'Safety')
        await snap('widget-bar')
        const cursor = await page.locator('.cursor-button').boundingBox()
        const x = cursor.x + cursor.width / 2
        const y = cursor.y + cursor.height / 2
        await page.mouse.move(x, y)
        await page.mouse.down()
        await page.mouse.move(x + 80, y + 12, { steps: 6 })
        await page.mouse.up()
        await page.waitForFunction(() => lab.calls.some(({ op, data }) => op === 'move_widget' && data.done))
        const moves = await calls('move_widget')
        assert(moves.length > 1 && moves.at(-1).data.done)
        assert.equal(moves.filter((m) => m.data.done).length, 1)
        assert(await page.isVisible('#goal'), 'Dragging should not trigger fold')
        await action('fold')
        await size(44,44)
        await page.waitForSelector('.instrument.pebble')
        assert(await page.isHidden('#goal'))
        await snap('widget-cursor')
        await action('fold')
        await bar()
        await emit('widget_blur', {})
        await page.mouse.move(1,1)
        await page.waitForSelector('.instrument.resting')
        await size(254,42)
        await snap('widget-rest')
        await action('compose')
        await bar()
        for (const width of [316, 640]) {
          await size(width,52)
          await snap('widget-width-'+width)
        }
        await bar()
        assert.match(await page.innerText('.quick-model'),/Codex/)
        await page.fill('#goal', 'Unsent draft')
        await action('history')
        await size(472, 368)
        await page.waitForSelector('#widget-drawer')
        assert(await page.evaluate(() => document.activeElement.id === 'goal'))
        assert.equal(await page.locator('.feed-msg').count(),2)
        assert.match(await page.innerText('#widget-feed'), /Earlier reply/)
        await snap('widget-conversation')
        // Empty surfaces move the panel. Chat text stays selectable and buttons stay clickable.
        const dragFrom = async (x, y) => {
          const before = (await calls('move_widget')).length
          await page.mouse.move(x, y)
          await page.mouse.down()
          await page.mouse.move(x + 60, y + 10, { steps: 6 })
          await page.mouse.up()
          await page.waitForTimeout(50)
          return (await calls('move_widget')).slice(before)
        }
        const toolbar = await page.locator('.chat-toolbar').boundingBox()
        const lastControl = await page.locator('.chat-toolbar > *:visible').last().boundingBox()
        const blank = await dragFrom((lastControl.x + lastControl.width + toolbar.x + toolbar.width) / 2, toolbar.y + toolbar.height / 2)
        assert(blank.length > 1 && blank.at(-1).data.done, 'Dragging an empty toolbar area should move the panel')
        await page.evaluate(() => getSelection().removeAllRanges())
        const text = await page.locator('.feed-msg p').last().boundingBox()
        assert.equal((await dragFrom(text.x + 2, text.y + text.height / 2)).length, 0, 'Dragging chat text should select it')
        assert.notEqual(await page.evaluate(() => getSelection().toString()), '')
        await page.evaluate(() => getSelection().removeAllRanges())
        const newChat = await page.locator('.new-chat').boundingBox()
        assert.equal((await dragFrom(newChat.x + newChat.width / 2, newChat.y + newChat.height / 2)).length, 0, 'Buttons should not move the panel')
        assert(await page.isHidden('.mini-status'))
        await size(316,368)
        await snap('widget-conversation-narrow')
        await action('pick-model')
        await snap('widget-model-picker')
        await page.selectOption('#model-chat-choice','astra_fast')
        await click('#dialog [value=apply]')
        await page.waitForFunction(()=>document.querySelector('.chat-model').textContent.includes('Astra'))
        await action('pick-model')
        await click('#model-chat-list')
        await page.selectOption('#model-chat-choice','model:local/first')
        await click('#dialog [value=apply]')
        await page.waitForFunction(()=>document.querySelector('.chat-model').textContent.includes('local/first'))
        await action('pick-model')
        await page.selectOption('#model-chat-choice','custom')
        await click('#dialog [value=cancel]')
        assert(await page.isHidden('#dialog'))
        await action('pick-model')
        await page.selectOption('#model-chat-choice','custom')
        await page.fill('#model-chat-custom', 'fixture-model')
        await click('#dialog [value=apply]')
        await page.waitForFunction(() => document.querySelector('.chat-model').textContent.includes('fixture-model'))
        await action('pick-model')
        await page.selectOption('#model-chat-choice','default')
        await click('#dialog [value=apply]')
        await page.waitForFunction(()=>document.querySelector('.chat-model').textContent.includes('Codex CLI default'))
        await page.evaluate(() => { lab.state.prefs.vessel = 'claude'; lab.state.prefs.claude_model = '' })
        await page.evaluate(() => lab.fire('settings', lab.state))
        await page.waitForFunction(()=>document.querySelector('.chat-model').textContent.includes('Claude CLI default'))
        await action('pick-model')
        await page.getByRole('dialog', { name: 'Claude model' }).waitFor()
        await snap('widget-claude-model')
        assert.equal(await page.locator('#model-chat-list').count(), 0)
        await page.selectOption('#model-chat-choice','opus')
        await click('#dialog [value=apply]')
        await page.waitForFunction(()=>document.querySelector('.chat-model').textContent.includes('opus'))
        assert.deepEqual((await calls('select_model')).at(-1).data.field, 'model')
        await action('pick-model')
        await page.selectOption('#model-chat-choice', 'haiku')
        const priorSaves = (await calls('select_model')).length
        await page.evaluate(() => {
          lab.state.prefs.vessel = 'gemini'
          lab.state.settings_id = 'switched-provider'
          lab.fire('settings', lab.state)
        })
        await page.waitForFunction(() => document.querySelector('.chat-model').hidden)
        await click('#dialog [value=apply]')
        await page.getByText('Settings changed. Reopen the model picker.').waitFor()
        assert.equal((await calls('select_model')).length, priorSaves)
        await click('#dialog [value=cancel]')
        await page.evaluate(() => { lab.state.prefs.vessel = 'codex' })
        await page.evaluate(() => lab.fire('settings', lab.state))
        await page.waitForFunction(() => !document.querySelector('.chat-model').hidden)
        await action('new-chat')
        assert.equal(await page.inputValue('#goal'),'')
        assert.equal(await page.locator('.feed-msg').count(),0)
        await page.selectOption('#chat-picker','1')
        await page.getByText('Earlier reply', { exact: true }).waitFor()
        await action('new-chat')
        await size(472,368)
        await page.fill('#goal', 'Unsent draft')
        await page.keyboard.type(' here')
        assert.equal(await page.inputValue('#goal'), 'Unsent draft here')
        await page.keyboard.press('Backspace')
        await page.fill('#goal','Unsent draft')
        await emit('focus', { view: 'compose' })
        await bar()
        assert.equal(await page.inputValue('#goal'), 'Unsent draft')
        const draft = 'Open these posts in the original browser window, skip the pinned ones, and leave the feed open so I can return to it.'
        const n = (await calls('resize_widget')).length
        await page.fill('#goal', draft)
        await page.waitForFunction((before) => lab.calls.filter(x => x.op === 'resize_widget')
          .slice(before).some(x => x.data.view === 'compose' && x.data.height > 52), n)
        const grown = (await calls('resize_widget')).at(-1).data
        assert(grown.width > 424)
        await size(grown.width, grown.height)
        assert.equal(await page.inputValue('#goal'), draft)
        await page.waitForFunction(() => {
          const field = document.querySelector('#goal')
          return field.scrollHeight <= field.clientHeight + 1
        })
        await page.fill('#goal', '')
        await page.waitForFunction(() => lab.calls.filter(x => x.op === 'resize_widget').at(-1)?.data.height === 52)
        await size(424, 52)
        await page.fill('#goal', '')
        await page.keyboard.press('Escape')
        assert.equal((await calls('hide')).length, 1)
        await emit('focus', { view: 'compose' })
        await bar()
        await settings()
        await snap('widget-controls')
        const widthChanges = (await calls('widget_size')).length
        await page.dispatchEvent('#bar-width', 'input')
        assert.equal((await calls('widget_size')).length,widthChanges)
        await page.locator('#bar-width').press('ArrowRight')
        await page.waitForFunction(() => lab.calls.some(({ op, data }) => op === 'widget_size' && data.width === 428))
        await action('reset-place')
        assert((await calls('widget_size')).at(-1).data.reset)
        assert.equal(await page.inputValue('#bar-width'), '424')
        checks.push(name + ' widget drag, click, resize and reset')
        const beforeChoices = (await calls('show')).length
        const beforeModelChoices = (await calls('select_model')).length
        for (const [field, value] of [
          ['voice', 'duplex'],
          ['planner','astra_fast'],
          ['planner','sol_ultrafast'],
          ['planner', 'carbon'],
          ['voice', 'text'],
        ]) {
          await page.selectOption('#widget-' + field, value)
          await page.waitForFunction(() => !document.querySelector('#widget-voice').disabled)
          if (value==='astra_fast'||value==='sol_ultrafast') {
            assert.equal(await page.inputValue('#widget-planner'),value)
            assert.match(await page.textContent('.quick-model'),value==='astra_fast'?/AstraFast/:/SolUltra/)
          }
        }
        assert.equal(await page.inputValue('#widget-voice'), 'text')
        assert.equal(await page.inputValue('#widget-planner'), 'carbon')
        assert.equal((await calls('select_model')).length, beforeModelChoices + 5)
        assert.equal((await calls('show')).length, beforeChoices)
        assert.equal((await calls('permission')).length, 0)
        assert.equal((await calls('voice_open')).length, 0)
        // A saved provider key is not a request to change the user's voice setting.
        const savedKeys = await page.evaluate(() => ({ ...lab.state.keys }))
        for (const keys of [savedKeys, { ...savedKeys, google: false, fish: false }]) {
          await emit('focus', { view: 'compose' })
          assert.equal(await page.textContent('#widget-voice-label'), 'Voice')
          await page.evaluate((keys) => {
            lab.state.keys = keys
            lab.fire('settings', lab.state)
          }, keys)
          await action('mic')
          assert(await page.isVisible('#widget-voice-label'))
          assert.match(await page.innerText('#widget-voice-label'), /Pick a voice, then press the mic/)
          assert.equal(await page.inputValue('#widget-voice'), 'text')
          assert.equal(await page.evaluate(() => document.activeElement.id), 'widget-voice')
          assert.equal((await calls('select_model')).length, beforeModelChoices + 5)
          assert.equal((await calls('voice_open')).length, 0)
          assert.equal((await calls('permission')).length, 0)
        }
        await snap('widget-voice-off')
        assert.equal((await calls('run')).length, 0)
        await page.evaluate((keys) => {
          lab.state.keys = keys
          lab.fire('settings', lab.state)
          lab.fire('state', { state: 'running' })
          lab.fire('step', lab.step)
          document.querySelector('#notice').hidden = true
        }, savedKeys)
        assert.equal(await page.textContent('#widget-voice-label'), 'Voice')
        await snap('widget-active')
        await click('.latency')
        await snap('widget-timing')
        assert.equal(await page.locator('.compact-timing span').count(), 6)
        await click('.latency')
        await emit('state', { state: 'paused' })
        await snap('widget-paused')
        await action('resume')
        await action('stop')
        assert.equal((await calls('stop')).length, 1)
        checks.push(name + ' widget hot path')
        await emit('state', { state: 'idle' })
        assert(!/Check access|Screen off|Accessibility/.test(await page.innerText('.instrument')))
        const history = async () => {
          await action('show-conversation')
          await size(472, 368)
          await page.waitForSelector('#widget-drawer')
          await page.waitForFunction(() => {
            const el = document.querySelector('#widget-feed')
            return el.scrollHeight - el.scrollTop - el.clientHeight < 3
          })
        }
        const next = async () => {
          await action('compose')
          await bar()
        }
        await action('desktop-access')
        await size(472, 204)
        assert(await page.isVisible('[data-action=enable-screen]'))
        await snap('widget-setup')
        await page.evaluate(() => {
          lab.state.prefs.screen = true
          lab.state.permissions.accessibility = lab.state.permissions.monitor = false
          lab.fire('settings', lab.state)
        })
        assert.equal(await page.locator('#widget-banner [data-perm]').count(), 2)
        assert.equal(await page.innerText('.status'), 'Check Accessibility')
        await snap('widget-setup-existing')
        await action('reveal-app')
        assert.equal((await calls('reveal_app')).length, 1)
        assert.equal((await calls('permission')).length, 0)
        await page.evaluate(() => {
          lab.state.permissions.accessibility = lab.state.permissions.monitor_allowed = true
          lab.fire('settings', lab.state)
        })
        assert.equal(await page.locator('#widget-banner [data-perm]').count(), 0)
        assert.match(await page.innerText('#widget-banner'), /Restart Hover/)
        assert.equal(await page.innerText('.status'), 'Reconnecting input')
        await snap('widget-reconnecting')
        await page.evaluate(() => {
          lab.state.permissions.monitor = true
          lab.state.prefs.screen = false
          lab.fire('settings', lab.state)
        })
        const beforeModes = (await calls('mode')).length
        await page.evaluate(() => {
          lab.state.prefs.screen = true
          lab.fire('settings', lab.state)
          document.querySelector('[data-mode=yolo]').click()
        })
        assert.equal((await calls('mode')).length, beforeModes)
        await next()
        await settings()
        await page.evaluate(() => {
          lab.state.permissions.accessibility = false
          lab.fire('settings', lab.state)
        })
        await click('[data-mode=yolo]')
        await bar()
        assert.equal(await page.getAttribute('[data-mode=yolo]', 'aria-pressed'), 'true')
        assert.equal(await page.innerText('.quick-mode'), 'YOLO')
        assert(await page.isHidden('#widget-banner'))
        assert.equal((await calls('permission')).length, 0)
        await snap('widget-yolo')
        await settings()
        assert.deepEqual(await page.locator('[data-mode]').allTextContents(), ['Safety', 'YOLO'])
        await click('[data-mode=drive]')
        await bar()
        await settings()
        await action('connections')
        assert.deepEqual((await calls('show')).at(-1).data, {
          surface: 'console',
          tab: 'connections',
          panel: 'planner',
        })
        const enter = async (goal, keyboard = true) => {
          if (await page.isVisible('.compact')) await next()
          const before = (await calls('run')).length
          await page.fill('#goal', goal)
          if (keyboard) await page.keyboard.press('Enter')
          else await action('go')
          await page.waitForFunction((n) => lab.calls.filter((c) => c.op === 'run').length > n, before)
          assert.equal((await calls('run')).length, before + 1)
          if (await page.evaluate(() => lab.runKind)) {
            await page.waitForSelector('.instrument.expanded')
            await size(472, 368)
            assert(await page.isVisible('#widget-drawer'))
            assert(await page.isVisible('#goal'))
          } else {
            await page.waitForSelector('.instrument.compact').catch(async (error) => {
              const widget = await page.evaluate(() => ({
                view: document.querySelector('.instrument').className,
                status: document.body.dataset.status,
              }))
              throw new Error(`${goal} left the widget in ${widget.view} with status ${widget.status}`, { cause: error })
            })
            await pill()
            assert(await page.isHidden('#widget-drawer'))
            assert(await page.isHidden('#goal'))
          }
        }
        const messages = async (kind) => page.locator('.feed-msg.' + kind + ' p').allTextContents()
        await page.evaluate(() => {
          lab.runKind = 'chat'
          lab.output = { answer: 'A repeated answer.' }
        })
        await enter('A question')
        assert.equal(await page.evaluate(() => document.activeElement.id), 'goal')
        await enter('A question', false)
        assert.deepEqual(await messages('user'), ['A question', 'A question'])
        assert.deepEqual(await messages('assistant'), ['A repeated answer.', 'A repeated answer.'])
        assert(await page.isHidden('[data-action=stop]'))
        assert(await page.isVisible('.instrument.expanded'))
        assert(await page.isHidden('.mini-status'))
        assert.equal(await page.inputValue('#goal'), '')
        assert.equal(await page.getAttribute('#goal', 'placeholder'), 'Follow up')
        await snap('widget-conversation')
        await page.evaluate(() => {
          lab.runKind = 'research'
          lab.output = { answer: 'Sources found.' }
        })
        await enter('Research the topic')
        assert(await page.getByText('Sources found.', { exact: true }).isVisible())
        assert(await page.isHidden('.compact'))
        await page.evaluate(() => {
          delete lab.runKind
          lab.progress = true
          lab.output = { answer: 'Found the video.' }
        })
        await enter('Find the video')
        assert.equal(await page.getByText('Checking results', { exact: true }).count(), 0)
        assert.equal((await messages('assistant')).filter((line) => line === 'Found the video.').length, 1)
        assert(await page.isHidden('[data-action=stop]'))
        assert.equal(await page.innerText('.status'), 'Found the video.')
        await snap('widget-compact-result')
        await page.evaluate(() => {
          lab.progress = false
          // Preview-only settings can still be restored from older profiles.
          lab.state.mode='dry_run'
          lab.fire('settings',lab.state)
          lab.output = {
            message: 'Dry run · Open a new page.',
            proposed: 'Open a new page',
            needs_drive: true,
          }
        })
        await enter('Open a new page')
        await history()
        await page.waitForSelector('[data-action=drive-rerun]')
        await snap('widget-preview')
        await page.fill('#goal', 'Unsent draft')
        await page.evaluate(() => {
          lab.output = { answer: 'New page opened.' }
        })
        await action('drive-rerun')
        await page.waitForFunction(() => lab.state.mode === 'drive')
        assert.equal((await calls('run')).at(-1).data.goal, 'Open a new page')
        assert.equal(await page.inputValue('#goal'), 'Unsent draft')
        assert.equal(await page.locator('[data-action=drive-rerun]').count(), 0)
        await page.evaluate(() => {
          lab.output = {
            answer: 'My pick from the public results is Ridge quadcopter at $499 (4.7/5 from 1,340 ratings).\nReviewers praise the stable camera but mention that battery life drops in strong wind.\nCompared 12 listings, checked 3 product pages and read 15 review excerpts.',
            alternatives: [
              {name:'Summit drone kit with a long product name and additional controllers and batteries',price:'$599',stars:4.6,url:'https://www.amazon.ca/dp/B12345QXYA'},
              {name:'Outside store',stars:5,url:'https://www.amazon.com/dp/B12345QXYB'},
              {name:'Coast quadcopter',price:'$449',stars:4.4,url:'https://www.amazon.ca/dp/B12345QXYC'}
            ],
            summary: 'Ridge · 4.7/5',
            verified: false,
            listing_source: 'public_results',
            listing: 'https://www.amazon.ca/dp/B12345QXYZ',
          }
        })
        await enter('Find a good quadcopter on Amazon')
        assert.equal(await page.innerText('.status'), 'Ridge · 4.7/5')
        await history()
        assert.equal(await page.locator('.other-picks button').count(), 2)
        assert.equal(await page.getByText('Outside store', {exact:true}).count(),0)
        assert(await page.evaluate(() => document.activeElement.id === 'goal'))
        await page.keyboard.type('Keep this draft')
        assert.equal(await page.inputValue('#goal'),'Keep this draft')
        await snap('widget-comparison')
        await page.evaluate(() => {
          lab.output = {
            answer: 'Opened listing.',
            verified: true,
            listing_source: 'public_results',
            listing: 'https://www.amazon.ca.evil.invalid/dp/B12345QXYZ',
          }
        })
        await action('open-product')
        await pill()
        assert.equal((await calls('run')).at(-1).data.goal, 'Open https://www.amazon.ca/dp/B12345QXYZ')
        assert.equal(await page.inputValue('#goal'), 'Keep this draft')
        assert.equal(await page.locator('[data-action=open-product]').count(), 3)
        checks.push(name + ' verified listing, same-site address and preserved draft')
        await page.evaluate(() => {
          lab.state.permissions.accessibility = false
          lab.failure = 'Enable Accessibility to use this control.'
          lab.fire('settings', lab.state)
        })
        assert(!(await page.innerText('.instrument')).includes('Check access'))
        await enter('Click Search')
        assert(await page.isHidden('#widget-banner'))
        assert.equal(await page.innerText('.compact .status'), 'Check Accessibility')
        await history()
        await page.waitForSelector('[data-perm=accessibility]')
        await page.evaluate(() => lab.fire('settings', lab.state))
        assert(await page.isVisible('#widget-banner'))
        assert.deepEqual(await messages('error'), ['Enable Accessibility to use this control.'])
        assert(await page.isHidden('#notice'))
        assert(
          await page.locator('.feed-msg.error').evaluate((el) => {
            const feed = document.querySelector('#widget-feed').getBoundingClientRect()
            const rect = el.getBoundingClientRect()
            return rect.top >= feed.top - 1 && rect.bottom <= feed.bottom + 1
          }),
        )
        assert.equal(await page.inputValue('#goal'), '')
        await snap('widget-permission')
        const runsBeforeEdit = (await calls('run')).length
        await page.fill('#goal', 'Keep this draft')
        await action('edit-request')
        assert.equal(await page.inputValue('#goal'), 'Keep this draft')
        await page.fill('#goal', '')
        await action('edit-request')
        assert.equal(await page.inputValue('#goal'), 'Click Search')
        assert.equal((await calls('run')).length, runsBeforeEdit)
        await page.evaluate(() => {
          lab.state.permissions.accessibility = true
          lab.failure = ''
          lab.fire('settings', lab.state)
        })
        assert(await page.isHidden('#widget-banner'))
        assert.equal((await calls('run')).length, runsBeforeEdit)
        assert.equal(await page.inputValue('#goal'), 'Click Search')
        await page.evaluate(() => {
          lab.runKind = 'route'
          lab.hold = true
          lab.output = { answer: 'Late answer' }
        })
        await settings()
        await click('[data-mode=yolo]')
        await bar()
        await enter('Test cancellation')
        assert.equal(await page.getAttribute('[data-mode=yolo]', 'aria-pressed'), 'true')
        assert(await page.isVisible('.expanded .stop'))
        await emit('desktop', { req_id: (await calls('run')).at(-1).data.id, activity: 'Opening app' })
        await pill()
        assert(await page.isVisible('.compact .stop'))
        assert.equal(await page.innerText('.status'), 'Opening app')
        await snap('widget-compact-running')
        await emit('state', { state: 'paused' })
        await pill()
        await snap('widget-compact-paused')
        await emit('state', { state: 'running' })
        await page.waitForSelector('[data-action=stop]')
        await action('stop')
        await page.evaluate(() => {
          lab.finish()
          lab.hold = false
          delete lab.runKind
        })
        await page.waitForFunction(() => document.querySelector('[data-action=stop]').hidden)
        assert(!(await messages('assistant')).includes('Late answer'))
        assert.equal(await page.locator('.feed-step[data-phase=stopped]').count(), 1)
        const runsBeforeStopEdit = (await calls('run')).length
        await history()
        await snap('widget-stopped')
        await action('edit-request')
        assert.equal(await page.inputValue('#goal'), 'Test cancellation')
        assert.equal((await calls('run')).length, runsBeforeStopEdit)
        await page.fill('#goal', '')
        // A sign-in problem leads to the page where it can be finished or cancelled.
        await emit('notice', { message: 'Finish or cancel the sign-in in Connections' })
        await page.waitForSelector('.feed-msg.error [data-action=connections]')
        await snap('widget-sign-in-pending')
        await action('history')
        await bar()
        await page.evaluate(() => {
          const source = document.createElement('canvas')
          source.width = 640
          source.height = 360
          const ctx = source.getContext('2d')
          ctx.fillStyle = '#467072'
          ctx.fillRect(0, 0, 640, 360)
          lab.output = { answer: 'Generated and loaded into Studio.', image: source.toDataURL() }
        })
        await enter('Generate an image')
        await history()
        await page.waitForSelector('.feed-media img')
        await page.evaluate(() => document.querySelector('.feed-media img').decode())
        await page.waitForFunction(() => {
          const feed = document.querySelector('#widget-feed')
          return feed.scrollHeight - feed.clientHeight - feed.scrollTop < 3
        })
        await snap('widget-asset')
        await action('open-asset')
        assert.equal(
          (await calls('open_asset')).at(-1).data.image,
          await page.evaluate(() => lab.output.image),
        )
        await action('clear-chat')
        await click('#dialog [value=yes]')
        await page.waitForSelector('#dialog', { state: 'hidden' })
        await action('history')
        await bar()
        assert(await page.isHidden('#widget-drawer'))
        assert.deepEqual(await messages('user'), [])
        assert.deepEqual(await messages('assistant'), [])
        checks.push(
          name +
            ' chat and research stay open, desktop routes collapse, repeat requests, preview, stop and image recovery',
        )
        // Exercise the actual widget listener and Conversation lifecycle. Supply
        // a silent synthetic source and inject transport events, never a live mic.
        await page.evaluate(() => {
          lab.state.prefs.voice = 'gemini'
          lab.state.prefs.screen = false
          lab.fire('settings', lab.state)
          Object.defineProperty(navigator, 'mediaDevices', {
            configurable: true,
            value: {
              getUserMedia: async () => ({
                getTracks: () => [
                  {
                    stop: () => {
                      lab.released = true
                    },
                  },
                ],
                getAudioTracks: () => [],
              }),
            },
          })
          window.AudioContext = class {
            audioWorklet = { addModule: async () => {} }
            async resume() {}
            async close() {}
            sampleRate = 48000
            createAnalyser() {
              return {
                get frequencyBinCount() { return this.fftSize / 2 },
                getByteFrequencyData(bins) { bins.fill(0) },
                getFloatTimeDomainData(frame) { frame.fill(0) },
              }
            }
            createMediaStreamSource() {
              return {
                connect: (node) => {
                  if (!node.port) return
                  lab.listen = () => {
                    for (let i = 0; i < 45; i++) node.port.onmessage({ data: new Int16Array(16) })
                  }
                  lab.listening = true
                },
                disconnect: () => {},
              }
            }
          }
          window.AudioWorkletNode = class {
            port = {}
            disconnect() {}
          }
        })
        await action('mic')
        await page.waitForFunction(() => lab.listening)
        await page.waitForFunction(() => {
          lab.listen()
          return document.querySelector('.status').textContent === 'Listening'
        }, null, { polling: 25, timeout: 4000 })
        await pill()
        assert.equal(await page.innerText('.status'), 'Listening')
        await action('task-controls')
        await size(472, 232)
        await action('mute')
        assert.equal(await page.innerText('.status'), 'Muted')
        assert.equal(await page.innerText('.quick-model span'), 'Gemini Live')
        await action('mute')
        assert.equal(await page.innerText('.status'), 'Listening')
        await action('minimize')
        await pill()
        assert(await page.isVisible('.mini-end'))
        assert(await page.isVisible('.compact .wave'))
        assert(await page.isVisible('.compact .mute'))
        assert(await page.isHidden('.compact .stop'))
        const call = (await calls('voice_open')).at(-1).data.id
        const speech = (data) => emit('voice', { id: call, ...data })
        await emit('desktop', { req_id: 'voice-task', mode: 'yolo', activity: 'Searching Amazon' })
        await pill()
        assert.equal(await page.innerText('.status'), 'Searching Amazon')
        assert(await page.isVisible('.compact .stop'))
        await emit('state', { state: 'idle' })
        assert(await page.isVisible('.mini-end'))
        await pill()
        assert.equal(await page.innerText('.status'), 'Listening')
        assert.equal(await page.innerText('.live-service'), 'Gemini Live')
        await snap('widget-compact-voice')
        await action('mute')
        await pill()
        const hold = page.locator('.hold-talk')
        await hold.waitFor()
        await snap('widget-hold-to-talk')
        await hold.hover()
        await page.mouse.down()
        assert.equal(await page.innerText('.status'), 'Listening')
        await page.mouse.move(1, 1)
        await page.mouse.up()
        assert.equal(await page.innerText('.status'), 'Muted')
        await hold.focus()
        await page.keyboard.down('Space')
        assert.equal(await page.innerText('.status'), 'Listening')
        await emit('widget_blur', {})
        assert.equal(await page.innerText('.status'), 'Muted')
        await page.keyboard.up('Space')
        await action('mute')
        await pill()
        assert.equal(await page.innerText('.status'), 'Listening')
        checks.push(name + ' timed local microphone test and hold to talk release on blur')
        await emit('research_start', {req_id:'lookup'})
        await pill()
        assert(await page.isVisible('.live-fire'))
        assert.match(await page.innerText('.status'), /Firecrawl/)
        await snap('widget-firecrawl-call')
        await emit('settled', {req_id: 'lookup'})
        await emit('state', {state: 'idle'})
        assert(await page.isHidden('.live-fire'))
        await speech({ type: 'text', role: 'user', text: 'Find ' })
        await speech({ type: 'text', role: 'user', text: 'the moon.' })
        await speech({ type: 'turn' })
        await speech({ type: 'text', role: 'agent', text: 'Looking ' })
        await speech({ type: 'text', role: 'agent', text: 'now.' })
        await speech({ type: 'interrupt' })
        await speech({ type: 'text', role: 'agent', text: 'Stopped looking.' })
        await speech({ type: 'tool', name: 'run_desktop_task', ok: true, receipt: 'unconfirmed' })
        await speech({ type: 'text', role: 'agent', text: 'Stale', id: 'previous' })
        for (const [text, final] of [['A wrong guess',false], ['A new',false], ['A new question',true]]) {
          await speech({ type: 'text', role: 'user', segmentId:'user-4', text, final })
        }
        assert(await page.isHidden('#widget-drawer'))
        await history()
        assert.deepEqual(await messages('user'), ['Find the moon.', 'A new question'])
        assert.deepEqual(await messages('assistant'), ['Looking now.', 'Stopped looking.'])
        const transcript = await calls('voice_transcript')
        assert.equal(transcript.length, 3)
        assert.deepEqual(transcript.map((v)=>v.data.final), [false,false,true])
        assert.equal(await page.locator('.feed-step').count(), 1)
        assert.match(await page.locator('.feed-step').innerText(), /unconfirmed/)
        await speech({ type: 'tool', name: 'generate_image', ok: true, receipt: 'studio' })
        await emit('voice_asset', { image: await page.evaluate(() => lab.output.image), loaded: true })
        assert.equal(await page.locator('.feed-media img').count(), 1)
        assert.equal(await page.locator('.feed-step').count(), 1)
        await speech({type:'tool',name:'research_with_firecrawl',ok:true,receipt:'research'})
        assert.equal(await page.locator('.feed-step').count(), 2)
        assert.match(await page.locator('.feed-step').last().innerText(), /Firecrawl sources ready/)
        await action('minimize')
        await pill()
        const rebuilds = await page.evaluate(async () => {
          let count = 0
          const watch = new MutationObserver((rows) => { count += rows.length })
          watch.observe(document.querySelector('#widget-feed'), { childList: true, subtree: true })
          const id = lab.calls.filter((c) => c.op === 'voice_open').at(-1).data.id
          for (const text of ['Partial', 'Partial reply', 'Partial reply grows']) {
            lab.fire('voice', { id, type: 'text', role: 'user', segmentId: 'user-4', text, final: false })
            await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))
          }
          watch.disconnect()
          return count
        })
        assert.equal(rebuilds, 0, 'Partial speech must not rebuild a hidden conversation')
        await click('.mini-end')
        await page.waitForFunction(() => lab.released)
        assert(await page.isHidden('.mini-end'))
        assert(await page.isVisible('.new-request'))
        assert.equal((await calls('voice_close')).length, 1)
        await speech({ type: 'text', role: 'agent', text: 'Late' })
        assert.deepEqual(await messages('assistant'), [
          'Looking now.',
          'Stopped looking.',
          'Image ready in Studio.',
        ])
        assert(await page.isHidden('[data-action=stop]'))
        checks.push(name + ' voice streaming, interruption, stale sessions, receipts and capture release')

        const runsBeforeAccess = (await calls('run')).length
        await emit('voice_toggle', {})
        await page.waitForFunction(() => lab.calls.filter(c => c.op === 'voice_open').length === 2)
        const inspectId = (await calls('voice_open')).at(-1).data.id
        await pill()
        // A repeated start from the console must not hang up the call it opened.
        await emit('voice_toggle', { want: 'start', reqId: 'again' })
        await page.waitForFunction(() => lab.calls.some((c) => c.op === 'ack' && c.data.reqId === 'again'))
        assert.equal((await calls('voice_close')).length, 1)
        assert.equal((await calls('voice_open')).length, 2)
        await emit('voice', { id: inspectId, type: 'tool', name: 'inspect_screen', ok: false, receipt: 'screen_context' })
        await size(472, 368)
        await page.waitForSelector('[data-action=end-for-setup]')
        assert.equal(await page.locator('[data-action=enable-screen]').count(), 0)
        assert.equal((await calls('voice_close')).length, 1)
        await snap('widget-screen-off-call')
        await action('end-for-setup')
        await size(472, 204)
        await page.waitForSelector('#widget-banner [data-action=enable-screen]')
        assert.equal((await calls('enable_screen')).length, 0)
        assert.equal((await calls('run')).length, runsBeforeAccess)
        await action('compose')
        await bar()
        assert.equal((await calls('voice_close')).length, 2)
        checks.push(name + ' screen setup ends the call without granting access or replaying the task')
        await page.evaluate(() => {
          lab.state.prefs.voice = 'fish_realtime'
          lab.state.prefs.start_muted = true
          lab.fire('settings', lab.state)
          lab.pauseSwitch = true
        })
        await emit('voice_toggle', {})
        await page.waitForFunction(() => lab.calls.filter((c) => c.op === 'voice_open').length === 3)
        const id = (await calls('voice_open')).at(-1).data.id
        await emit('fish_voice_restart', { id, voice: 'b'.repeat(32), reqId: 'switch' })
        await page.waitForFunction(() => !!lab.finishSwitch)
        await emit('halt', {})
        await page.evaluate(() => lab.finishSwitch())
        await page.waitForFunction(() => lab.calls.some((c) => c.op === 'ack' && c.data.reqId === 'switch'))
        assert.equal((await calls('ack')).at(-1).data.acked, false)
        assert.equal((await calls('voice_open')).length, 3)
        checks.push(name + ' stop during a Fish voice change prevents reopening the mic')
        await page.evaluate(() => {
          lab.state.prefs.voice = 'gemini'
          lab.fire('settings', lab.state)
          navigator.mediaDevices.getUserMedia = async () => { throw new DOMException('Requested device not found', 'NotFoundError') }
        })
        await emit('voice_toggle', { want: 'start', reqId: 'no-mic' })
        await page.waitForFunction(() => lab.calls.some((c) => c.op === 'ack' && c.data.reqId === 'no-mic'))
        const refusal = (await calls('ack')).at(-1).data
        assert.equal(refusal.acked, false)
        assert.match(refusal.error, /No microphone was found/)
        checks.push(name + ' failed console call returns its reason')
      } else if (surface === 'confirm') {
        assert(await page.locator('[data-action=cancel]').evaluate((el) => el === document.activeElement))
        assert.equal(
          await page.locator('[role=alertdialog]').getAttribute('aria-describedby'),
          'review-context reason risk-score',
        )
        assert.match(await page.locator('[role=alertdialog]').ariaSnapshot(), /5,000 deposit/)
        await page.evaluate(() => document.querySelector('[data-action=approve]').click())
        assert.equal((await calls('review')).length, 0)
        await action('details')
        await snap('confirm-details')
        assert(await page.getByRole('heading', { name: 'Approve transfer', level: 1 }).isVisible())
        await page.keyboard.press('Tab')
        assert.equal(await page.evaluate(() => document.activeElement?.id), 'review-context')
        assert.equal((await calls('review')).length, 0)
        await action('details')
        await action('approve')
        assert.deepEqual(
          (await calls('review')).map((e) => e.data),
          [{ nonce: 'one-shot', allow: true }],
        )
        await page.evaluate(() =>
          lab.fire('review', {
            ...lab.card,
            nonce: 'two',
            label: 'A very long label '.repeat(9),
            context: 'Extra context '.repeat(25),
            reason: 'Requires a separate safety review '.repeat(4),
          }),
        )
        await snap('confirm-long')
        await page.keyboard.press('Escape')
        assert.equal((await calls('review')).at(-1).data.allow, false)
        await page.evaluate(() => lab.fire('review', { ...lab.card, nonce: 'keyboard' }))
        assert(await page.locator('[data-action=cancel]').evaluate((el) => el === document.activeElement))
        await page.keyboard.press(name === 'webkit' && process.platform === 'darwin' ? 'Alt+Tab' : 'Tab')
        const approve = page.locator('[data-action=approve]')
        assert(await approve.evaluate((el) => el === document.activeElement))
        assert.match(await approve.getAttribute('title'), /choose Resume/)
        assert.equal(await approve.getAttribute('aria-description'), await approve.getAttribute('title'))
        assert.equal((await calls('review')).length, 2)
        await page.keyboard.press('Space')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'keyboard', allow: true })
        await page.evaluate(() => lab.fire('review', {
          ...lab.card, nonce: 'scroll', label: 'Scroll 6 lines down', context: 'Google Chrome',
          details: 'Scroll 6 lines down\nGoogle Chrome',
          reason: 'Hover read only part of this window. Check the action.', probability: 0,
        }))
        assert.match(await page.innerText('#reason'), /only part of this window/)
        assert(await page.locator('#reason').evaluate(el => el.scrollHeight <= el.clientHeight + 1))
        await snap('scroll-review')
        await page.keyboard.press('Escape')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'scroll', allow: false })
        await page.evaluate(() => lab.fire('review', {
          ...lab.card, nonce: 'read-scroll', label: 'Scroll down and read both views', context: 'Google Chrome',
          details: 'Scroll 525 px down and read both views\nGoogle Chrome',
          reason: 'Hover read only part of this window. Check the action.', probability: 0,
        }))
        assert.match(await page.innerText('#action-title'), /read both views/)
        assert(await page.locator('#action-title').evaluate(el => el.scrollWidth <= el.clientWidth + 1))
        await snap('scroll-read')
        await page.keyboard.press('Escape')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'read-scroll', allow: false })
        await emit('review', {
          ...(await page.evaluate(() => lab.card)),
          nonce: 'compare',
          rect: { x: 0, y: 0, w: 0, h: 0 },
          label: 'Ask Claude and Codex',
          details: 'When would you choose SQLite over a JSON file?',
          context: 'Text only · One question',
          reason: 'Only this question will be sent. No screen, files or tools.',
          probability: 1,
          expires: Date.now() + 45000,
        })
        assert.equal(await page.innerText('#review-context'), 'When would you choose SQLite over a JSON file?')
        assert.equal(await page.innerText('#risk-score'), 'External request')
        assert(await page.locator('[data-action=cancel]').evaluate((el) => el === document.activeElement))
        await snap('confirm-models')
        await page.keyboard.press('Escape')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'compare', allow: false })
        await emit('review', {
          ...(await page.evaluate(() => lab.card)),
          nonce: 'lookalike',
          rect: { x: 25, y: 30, w: 90, h: 28 },
          label: 'Ask Claude',
          context: 'Text only · One question',
          expires: Date.now() + 45000,
        })
        assert.equal(await page.innerText('#risk-score'), '91% risk')
        await emit('review', {
          ...(await page.evaluate(() => lab.card)), nonce: 'window',
          rect: { x: 0, y: 0, w: 0, h: 0 },
          label: 'Share this window?', context: 'Window snapshot',
          details: 'Preview · sample.png',
          reason: 'Text and image to Gemini. Cancel if this is the wrong window.',
          probability: 1, expires: Date.now() + 45000,
        })
        assert.equal(await page.innerText('#review-context'), 'Preview · sample.png')
        assert.equal(await page.innerText('#risk-score'), 'Screen read')
        assert(await page.locator('[data-action=cancel]').evaluate((el) => el === document.activeElement))
        await snap('confirm-window')
        await page.keyboard.press('Escape')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'window', allow: false })
        const pick = {
          ...(await page.evaluate(() => lab.card)), nonce: 'choose-window',
          rect: { x: 0, y: 0, w: 0, h: 0 },
          label: 'Choose a window', context: 'Local window selection', details: '',
          reason: 'Scan text locally. Hover will ask again before sharing.',
          windows: ['Mail · Display 1 · 800×620 at 0, 0', 'Notes · Display 2 · 720×540 at 32, 60'],
          probability: 1, expires: Date.now() + 45000,
        }
        await emit('review', pick)
        const select = page.getByRole('combobox', { name: 'Window to scan locally' })
        assert.equal(await select.inputValue(), '')
        assert(await page.locator('[data-action=approve]').isDisabled())
        await page.keyboard.press('Escape')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'choose-window', allow: false })
        await emit('review', { ...pick, nonce: 'second-choice' })
        await select.selectOption('1')
        assert.equal(await page.innerText('#risk-score'), 'Local only')
        assert.equal(await page.innerText('#review-verb'), 'Scan locally')
        await page.waitForFunction(() => !document.querySelector('[data-action=approve]').disabled)
        await snap('confirm-pick-window')
        await action('approve')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'second-choice', allow: true, windowIndex: 1 })
        const accessibility = {
          ...(await page.evaluate(() => lab.card)), nonce: 'accessibility-window',
          rect: { x: 0, y: 0, w: 0, h: 0 },
          label: 'Share this window?', context: 'Window snapshot',
          details: 'Text found · 8 controls · 1 field\nNotes · Project checklist',
          reason: 'Accessibility text only to Codex CLI. Cancel if content is missing.',
          probability: 1, expires: Date.now() + 45000,
        }
        await emit('review', accessibility)
        assert(await page.locator('[data-action=approve]').isDisabled())
        await page.waitForFunction(() => !document.querySelector('[data-action=approve]').disabled)
        assert(await page.locator('#window-picker').isHidden())
        assert.equal(await page.locator('#window-picker option').count(), 0)
        assert.equal(await page.innerText('#review-verb'), 'Approve once')
        assert.equal(await page.innerText('#review-context'), accessibility.details)
        assert.equal(await page.innerText('#risk-score'), 'Screen read')
        assert.match(await page.innerText('#reason'), /Accessibility text only to Codex CLI/)
        await snap('confirm-accessibility')
        await page.keyboard.press('Escape')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'accessibility-window', allow: false })
        const limited = { ...accessibility, nonce: 'limited', details: 'No extra text · 1 control · 0 fields\nNotes · Project checklist' }
        await emit('review', limited)
        assert.equal(await page.innerText('#review-context'), limited.details)
        assert(await page.locator('#review-context').evaluate(el => el.scrollHeight <= el.clientHeight + 1))
        assert(await page.locator('[data-action=cancel]').evaluate(el => el === document.activeElement))
        await snap('confirm-limited')
        await page.keyboard.press('Escape')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'limited', allow: false })
        const draftAgain = {
          ...(await page.evaluate(() => lab.card)), nonce: 'fresh-draft',
          label: 'Review draft again', context: 'Notes · Draft',
          details: 'Type in Draft · Notes\nSample text\nDraft',
          reason: 'Button layout changed. Recheck the recipient and field.',
          probability: 0.1, expires: Date.now() + 45000,
        }
        await emit('review', draftAgain)
        assert(await approve.isDisabled())
        assert(await page.locator('[data-action=cancel]').evaluate(el => el === document.activeElement))
        assert.equal(await page.innerText('#review-context'), draftAgain.details)
        assert(await page.locator('#reason').evaluate(el => el.scrollHeight <= el.clientHeight + 1))
        await page.waitForFunction(() => !document.querySelector('[data-action=approve]').disabled)
        await snap('confirm-draft-again')
        await action('approve')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'fresh-draft', allow: true })
        await emit('review', { ...draftAgain, nonce: 'cancel-draft' })
        await page.keyboard.press('Escape')
        assert.deepEqual((await calls('review')).at(-1).data, { nonce: 'cancel-draft', allow: false })
        checks.push(name + ' confirm trusted pointer and keyboard input, cancel and nonce')
      } else {
        await page.evaluate(() => lab.fire('focus_target', lab.step))
        await snap('reticle')
        assert.equal(await page.innerText('.reticle span'), '01')
        await emit('focus_target', { ...(await page.evaluate(() => lab.step)), step: 1, phase: 'point' })
        assert.equal(await page.locator('.reticle').getAttribute('data-phase'), 'point')
        assert(await page.locator('.reticle').isVisible())
        await emit('focus_target', { ...(await page.evaluate(() => lab.step)), step: 2, phase: 'blocked' })
        assert.equal(await page.innerText('.reticle span'), '02')
        await snap('blocked-reticle')
        await emit('label', { message: 'Hello' })
        await snap('label')
        assert.equal(await page.evaluate(() => getComputedStyle(document.body).pointerEvents), 'none')
      }
      await page.close()
    }
    const auditWaylandSelects = async (theme) => {
      const tabKey = name === 'webkit' && process.platform === 'darwin' ? 'Alt+Tab' : 'Tab'
      const mount = async (surface, width, height) => {
        const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 1 })
        page.setDefaultTimeout(6500)
        page.on('pageerror', (e) => faults.push([name, 'wayland-' + surface, 'script', e.message, e.stack]))
        page.on('console', (m) => {
          if (m.type() === 'error') faults.push([name, 'wayland-' + surface, 'console', m.text().slice(0, 260)])
        })
        await page.route('**/*', (route) => {
          const u = route.request().url()
          if (!u.startsWith(local)) return route.abort()
          const file = new URL(u).pathname.slice(1)
          if (!/^[a-zA-Z0-9.-]+$/.test(file)) return route.abort()
          return route.fulfill({
            path: resolve('dist', file),
            contentType: {
              '.js': 'text/javascript',
              '.html': 'text/html',
              '.css': 'text/css',
              '.woff2': 'font/woff2',
              '.svg': 'image/svg+xml',
            }[extname(file)],
          })
        })
        await page.addInitScript(() => {
          const counts = { document: 0, window: 0 }
          const origAdd = EventTarget.prototype.addEventListener
          const origRemove = EventTarget.prototype.removeEventListener
          const track = (target, delta) => {
            if (target === document) counts.document += delta
            else if (target === window) counts.window += delta
          }
          EventTarget.prototype.addEventListener = function (type, listener, options) {
            track(this, 1)
            return origAdd.call(this, type, listener, options)
          }
          EventTarget.prototype.removeEventListener = function (type, listener, options) {
            track(this, -1)
            return origRemove.call(this, type, listener, options)
          }
          window.__listenerCounts = () => ({ ...counts })
        })
        await page.addInitScript({ path: axeSource })
        await page.addInitScript(fixtures, { theme, wayland: true })
        await page.goto(local + 'index.html?surface=' + surface)
        await page.waitForSelector('body[data-ready]', { state: 'attached' })
        const snapWayland = async (label) => {
          await page.evaluate(async () => {
            await document.fonts.ready
            await new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)))
          })
          const accessibility = await page.evaluate(async () => {
            const tags = ['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa', 'wcag22aa', 'best-practice']
            const { violations, incomplete } = await window.axe.run(document, {
              runOnly: { type: 'tag', values: tags },
              resultTypes: ['violations', 'incomplete'],
            })
            return {
              version: window.axe.version,
              issues: violations.map((r) => ({ rule: r.id, selectors: r.nodes.map((n) => n.target[0]) })),
              manual: incomplete.map((r) => r.id).sort(),
            }
          })
          if (measureContrast) {
            const sample = await sampleContrast(page)
            contrastRows.push({ name, surface: 'wayland-' + surface, label, ...sample })
            if (sample.issues.length) faults.push([name, label, 'contrast', sample.issues.slice(0, 5)])
          }
          results.push({ name, surface: 'wayland-' + surface, label, controls: 0, accessibility })
          if (accessibility.issues.length) faults.push(results.at(-1))
          await page.screenshot({
            path: join(out, name + '-' + label + '.png'),
            omitBackground: true,
            animations: 'disabled',
          })
        }
        return { page, snapWayland }
      }

      if (!process.env.AUDIT_SURFACE || process.env.AUDIT_SURFACE === 'widget') {
        const { page, snapWayland } = await mount('widget', 472, 130)
        try {
          await page.locator('[data-action="keep-drive"]').click()
          await page.setViewportSize({ width: 472, height: 204 })
          await page.locator('#widget-banner [data-action=compose]').click()
          await page.setViewportSize({ width: 424, height: 52 })
          await page.waitForSelector('.instrument.bar:not(.first-use)')
          await page.locator('[data-action="controls"]').click()
          await page.setViewportSize({ width: 472, height: 232 })
          await page.waitForSelector('.instrument.options')

          // Strictly scoped: only #widget-planner and #widget-voice are enhanced.
          assert.equal(await page.locator('[role="combobox"]').count(), 2)
          assert.equal(await page.locator('#chat-picker').evaluate((el) => el.hidden), false)
          const plannerCombo = page.locator('#widget-planner-combobox')
          const voiceCombo = page.locator('#widget-voice-combobox')
          const plannerList = page.locator('#widget-planner-listbox')
          assert.equal(await plannerCombo.getAttribute('aria-haspopup'), 'listbox')
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'false')
          assert.equal(await plannerCombo.getAttribute('aria-controls'), 'widget-planner-listbox')
          assert.equal(await plannerCombo.getAttribute('aria-activedescendant'), null)
          assert.match(await plannerCombo.ariaSnapshot(), /combobox "Execution model": Codex/)

          const baseline = await page.evaluate(() => window.__listenerCounts())
          await plannerCombo.click()
          await page.waitForFunction(() =>
            lab.calls.some((c) => c.op === 'resize_widget' && c.data.view === 'controls' && c.data.height > 232),
          )
          const grownHeight = await page.evaluate(
            () => lab.calls.filter((c) => c.op === 'resize_widget').at(-1).data.height,
          )
          assert(grownHeight > 232 && grownHeight <= 520)
          await page.setViewportSize({ width: 472, height: grownHeight })
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'true')
          assert.equal(await plannerList.isVisible(), true)
          assert.match(await plannerCombo.ariaSnapshot(), /combobox "Execution model" \[expanded\]/)
          assert.match(await plannerList.ariaSnapshot(), /listbox "Execution model"/)
          assert.match(await plannerList.ariaSnapshot(), /option "Codex · ChatGPT" \[selected\]/)

          // Verify strictly downward placement inside viewport.
          const geom = await page.evaluate(() => {
            const t = document.querySelector('#widget-planner-combobox').getBoundingClientRect()
            const m = document.querySelector('#widget-planner-listbox').getBoundingClientRect()
            return {
              triggerBottom: t.bottom,
              menuTop: m.top,
              menuBottom: m.bottom,
              menuLeft: m.left,
              menuRight: m.right,
              direction: document.querySelector('#widget-planner-listbox').dataset.direction,
              vw: window.innerWidth,
              vh: window.innerHeight,
            }
          })
          assert.equal(geom.direction, 'down')
          assert(geom.menuTop >= geom.triggerBottom)
          assert(geom.menuBottom <= geom.vh + 1)
          assert(geom.menuLeft >= 0 && geom.menuRight <= geom.vw + 1)

          await snapWayland('wayland-widget-' + theme)

          // Keyboard nav: ArrowDown, End, Home, typeahead 'c', Escape keeps controls open & focus on trigger.
          const initialDesc = await plannerCombo.getAttribute('aria-activedescendant')
          assert(initialDesc && initialDesc.startsWith('widget-planner-listbox-opt-'))
          await page.keyboard.press('ArrowDown')
          const nextDesc = await plannerCombo.getAttribute('aria-activedescendant')
          assert.notEqual(nextDesc, initialDesc)
          await page.keyboard.press('End')
          const endDesc = await plannerCombo.getAttribute('aria-activedescendant')
          await page.keyboard.press('Home')
          const homeDesc = await plannerCombo.getAttribute('aria-activedescendant')
          assert.notEqual(endDesc, homeDesc)
          await page.keyboard.press('Escape')
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'false')
          assert.equal(await plannerCombo.getAttribute('aria-activedescendant'), null)
          assert.equal(await page.evaluate(() => document.activeElement?.id), 'widget-planner-combobox')
          assert.equal(await page.locator('.instrument.options').isVisible(), true)
          assert.equal(await page.inputValue('#widget-planner'), 'codex')
          // All transient document/window listeners detached on close.
          assert.deepEqual(await page.evaluate(() => window.__listenerCounts()), baseline)

          // Second Escape while closed bubbles to app.js and closes controls view back to bar.
          await page.keyboard.press('Escape')
          await page.waitForSelector('.instrument.bar:not(.options)')

          // Reopen controls, commit via Enter on planner and Space on voice, and verify Tab moves focus cleanly.
          await page.locator('[data-action="controls"]').click()
          await page.setViewportSize({ width: 472, height: 232 })
          await plannerCombo.focus()
          await page.keyboard.press('Enter')
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'true')
          await page.keyboard.press('ArrowDown')
          await page.keyboard.press('Enter')
          await page.waitForFunction(() => lab.state.prefs.vessel === 'claude')
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'false')
          assert.equal(await page.evaluate(() => document.activeElement?.id), 'widget-planner-combobox')
          assert.match(await plannerCombo.innerText(), /Claude/)

          await voiceCombo.focus()
          await page.keyboard.press('Space')
          assert.equal(await voiceCombo.getAttribute('aria-expanded'), 'true')
          await page.keyboard.press('End')
          await page.keyboard.press('Space')
          await page.waitForFunction(() => lab.state.prefs.voice === 'text')
          assert.equal(await voiceCombo.getAttribute('aria-expanded'), 'false')
          assert.match(await voiceCombo.innerText(), /Text only/)

          // Tab from an open combobox closes it without trapping focus or changing value.
          await plannerCombo.focus()
          await page.keyboard.press('ArrowDown')
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'true')
          await page.keyboard.press(tabKey)
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'false')
          assert.equal(await page.evaluate(() => document.activeElement?.id), 'widget-voice-combobox')
          assert.equal(await page.inputValue('#widget-planner'), 'claude')

          // Clicking outside an open menu closes it without blocking the target button.
          await plannerCombo.click()
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'true')
          await page.locator('[data-mode="yolo"]').click()
          await page.waitForFunction(() => lab.state.mode === 'yolo')
          assert.equal(await plannerCombo.getAttribute('aria-expanded'), 'false')
          assert.deepEqual(await page.evaluate(() => window.__listenerCounts()), baseline)
        } finally {
          await page.close()
        }
      }

      if (!process.env.AUDIT_SURFACE || process.env.AUDIT_SURFACE === 'console') {
        const { page, snapWayland } = await mount('console', 1220, 806)
        try {
          // Strictly scoped: only #vessel is enhanced on console.
          assert.equal(await page.locator('[role="combobox"]').count(), 1)
          assert.equal(await page.locator('#chat-picker').evaluate((el) => el.hidden), false)
          const vesselCombo = page.locator('#vessel-combobox')
          const vesselList = page.locator('#vessel-listbox')
          assert.equal(await vesselCombo.getAttribute('aria-haspopup'), 'listbox')
          assert.equal(await vesselCombo.getAttribute('aria-expanded'), 'false')
          assert.equal(await vesselCombo.getAttribute('aria-controls'), 'vessel-listbox')
          assert.match(await vesselCombo.ariaSnapshot(), /combobox "Active execution model": Codex/)

          const baseline = await page.evaluate(() => window.__listenerCounts())
          await vesselCombo.click()
          assert.equal(await vesselCombo.getAttribute('aria-expanded'), 'true')
          assert.equal(await vesselList.isVisible(), true)
          assert.match(await vesselCombo.ariaSnapshot(), /combobox "Active execution model" \[expanded\]/)
          assert.match(await vesselList.ariaSnapshot(), /listbox "Active execution model"/)

          const geom = await page.evaluate(() => {
            const t = document.querySelector('#vessel-combobox').getBoundingClientRect()
            const m = document.querySelector('#vessel-listbox').getBoundingClientRect()
            return {
              triggerBottom: t.bottom,
              menuTop: m.top,
              menuBottom: m.bottom,
              direction: document.querySelector('#vessel-listbox').dataset.direction,
              vh: window.innerHeight,
            }
          })
          assert.equal(geom.direction, 'down')
          assert(geom.menuTop >= geom.triggerBottom)
          assert(geom.menuBottom <= geom.vh + 1)

          await snapWayland('wayland-console-' + theme)

          // Keyboard commit + Escape + Tab + outside click non-interference.
          await page.keyboard.press('ArrowDown')
          await page.keyboard.press('Enter')
          await page.waitForFunction(() => lab.state.prefs.vessel === 'claude')
          assert.equal(await vesselCombo.getAttribute('aria-expanded'), 'false')
          assert.equal(await page.evaluate(() => document.activeElement?.id), 'vessel-combobox')
          assert.match(await vesselCombo.innerText(), /Claude/)
          assert.deepEqual(await page.evaluate(() => window.__listenerCounts()), baseline)

          await page.keyboard.press('ArrowDown')
          assert.equal(await vesselCombo.getAttribute('aria-expanded'), 'true')
          await page.keyboard.press(tabKey)
          assert.equal(await vesselCombo.getAttribute('aria-expanded'), 'false')
          assert.equal(await page.evaluate(() => document.activeElement?.className.includes('reflex-link')), true)

          // Outside click onto Research tab closes listbox and navigates in one click; #research-mode stays native.
          await vesselCombo.click()
          assert.equal(await vesselCombo.getAttribute('aria-expanded'), 'true')
          await page.locator('nav [data-tab="research"]').click()
          assert.equal(await vesselCombo.getAttribute('aria-expanded'), 'false')
          assert.equal(await page.locator('#research-mode').isVisible(), true)
          assert.equal(await page.locator('#research-mode').evaluate((el) => el.hidden), false)
          await page.selectOption('#research-mode', 'scrape')
          assert.equal(await page.inputValue('#research-mode'), 'scrape')
          assert.deepEqual(await page.evaluate(() => window.__listenerCounts()), baseline)
        } finally {
          await page.close()
        }
      }
      checks.push(name + ' wayland scoped comboboxes (' + theme + ')')
    }
    const waylandThemes = process.env.AUDIT_THEME ? [process.env.AUDIT_THEME] : ['light', 'dark']
    for (const theme of waylandThemes) await auditWaylandSelects(theme)
  } finally {
    await browser.close()
  }
}
for (const engine of [chromium, webkit])
  if (!only || engine.name() === only) {
    try {
      await run(engine)
    } catch (e) {
      faults.push([engine.name(), e.message.slice(0, 460)])
      console.error(e.stack?.slice(0, 680))
    }
  }
const report = {
  views: results.length,
  controls: results.reduce((a, x) => a + x.controls, 0),
  checks,
  faults,
  results,
}
if (measureContrast) {
  const sampleCount = contrastRows.reduce((n, x) => n + x.sampled, 0)
  const low = contrastRows.reduce((n, x) => n + x.issues.length, 0)
  await writeFile(
    join(out, 'contrast.json'),
    JSON.stringify({ sampleCount, low, results: contrastRows }, null, 2),
  )
  console.log('Development / sampled contrast', sampleCount, 'regions and', low, 'flags')
}
await writeFile(join(out, 'audit.json'), JSON.stringify(report, null, 2))
console.log(JSON.stringify({ ...report, results: undefined }).slice(0, 3200))
if (faults.length) process.exitCode = 1
