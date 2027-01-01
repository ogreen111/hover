import test from 'node:test'
import { Player } from '../public/playout.js'
import { voiceLine, reviseSpeech, finishSpeech } from '../public/voice-receipts.js'
import { widget } from '../public/layout.js'
import { configuredVoice, stopSpeakingControl } from '../public/voice-controls.js'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { Conversation, LiveInput, pcm, echoSafe, TRANSIENT_MS, WARM_MS, LEAD, FADE } from '../public/audio.js'

test('A spoken workflow receipt keeps the playback handoff until the last sample', () => {
  const modes = []
  const audio = []
  let finish
  const call = new Conversation(() => {}, (mode) => modes.push(mode))
  call.open = true
  call.id = 'active'
  call.player = {
    push: (data) => audio.push(data),
    afterPlayback: (callback) => { finish = callback },
  }
  const receipt = { type: 'workflow_receipt', id: 'active', data: 'AAABAA==', text: 'Workflow saved.' }
  call.receive({ ...receipt, id: 'ended' })
  call.receive(receipt)
  const originalFinish = finish
  call.receive({ type: 'turn', id: 'active' })
  call.receive({ type: 'audio', data: 'late provider audio', id: 'active' })
  call.receive(receipt)
  assert.equal(finish, originalFinish)
  assert.deepEqual(audio, [receipt.data])
  assert.deepEqual(modes, ['Speaking'])
  finish()
  assert.equal(call.workflowReceipt, null)
  assert.deepEqual(modes, ['Speaking', 'Listening'])
})

test('A missing Fish audio clip does not change to the system voice', (t) => {
  const synthesis = Object.getOwnPropertyDescriptor(globalThis, 'speechSynthesis')
  const utterance = Object.getOwnPropertyDescriptor(globalThis, 'SpeechSynthesisUtterance')
  t.after(() => {
    if (synthesis) Object.defineProperty(globalThis, 'speechSynthesis', synthesis)
    else delete globalThis.speechSynthesis
    if (utterance) Object.defineProperty(globalThis, 'SpeechSynthesisUtterance', utterance)
    else delete globalThis.SpeechSynthesisUtterance
  })
  Object.defineProperty(globalThis, 'speechSynthesis', {
    configurable: true, value: { speak: () => assert.fail('The system voice must stay silent') },
  })
  Object.defineProperty(globalThis, 'SpeechSynthesisUtterance', { configurable: true, value: class {} })
  const modes = []
  const call = new Conversation(() => {}, (mode) => modes.push(mode))
  call.open = true
  call.id = 'active'
  call.player = { push: () => assert.fail('No Fish audio was returned') }
  call.receive({ id: 'active', type: 'task_receipt', text: 'Your image is ready in Studio.' })
  assert(!call.workflowReceipt)
  assert.deepEqual(modes, ['Listening'])
})

test('A complete Firecrawl summary can play beyond the live stream buffer limit', () => {
  const call = new Conversation(() => {}, () => {})
  call.open = true
  call.id = 'active'
  const samples = 24000 * 7
  const nodes = []
  const ctx = {
    currentTime: 0,
    createBuffer(_channels, length, rate) {
      return { copyToChannel() {}, duration: length / rate }
    },
    createBufferSource() {
      const node = { connect() {}, disconnect() {}, start() {}, stop() {} }
      nodes.push(node)
      return node
    },
  }
  call.player = new Player(ctx, true)
  const data = Buffer.from(new Int16Array(samples).fill(4000).buffer).toString('base64')
  call.receive({ type: 'task_receipt', id: 'active', data, text: 'Firecrawl found two projects.' })
  assert.equal(nodes.length, 1)
  assert.equal(nodes[0].buffer.duration, 7)
  assert(call.workflowReceipt)
  nodes[0].onended()
  assert.equal(call.workflowReceipt, null)

  ctx.currentTime = 8
  const speech = Buffer.from(new Int16Array(960 * 20).fill(1000).buffer).toString('base64')
  call.receive({ type: 'audio', data: speech })
  assert(call.player.buffered.length > 0)
  call.receive({ type: 'task_receipt', id: 'active', data })
  for (let i = 1; i <= 20; i++) {
    assert.equal(nodes[i].buffer.duration, 0.04)
    ctx.currentTime += 0.04
    nodes[i].onended()
  }
  assert(call.workflowReceipt)
  assert.equal(nodes[21].buffer.duration, 7)
  assert.equal(call.player.samples, 0)
  nodes[21].onended()
  assert.equal(call.workflowReceipt, null)
})

test('Screen read receipts distinguish capture, policy and execution failures', () => {
  const why = (receipt) => voiceLine({ type: 'tool', name: 'inspect_screen', ok: false, receipt }).text
  assert.match(why('screen_capture_failed'), /Could not capture/)
  assert.match(why('screen_read_blocked'), /model was not asked/)
  assert.match(why('screen_read_control'), /control label.*model was not asked/)
  assert.match(why('screen_read_browser'), /Browser Guard/)
  assert.match(why('screen_model_image'), /image obtained.*execution model/)
  assert.match(why('screen_model_no_image'), /without a usable image/)
  assert.match(why('screen_model_text'), /Window text read/)
})

test('Voice distinguishes an offline listener from a missing grant or a blocked result', () => {
  const event = { type: 'tool', name: 'run_desktop_task', ok: false, error: 'private detail' }
  assert.match(voiceLine({ ...event, receipt: 'tab_focus' }).text, /bring the intended browser window/i)
  assert.match(voiceLine({ ...event, receipt: 'tab_no_input' }).text, /did not close a tab/)
  assert.match(voiceLine({ ...event, receipt: 'tab_unconfirmed' }).text, /could not confirm a tab closed/)
  const offline = voiceLine({ ...event, receipt: 'monitor_offline' })
  assert(offline.access && /input monitor/i.test(offline.text))
  assert(!offline.text.includes(event.error))
  assert.match(voiceLine({ ...event, receipt: 'input_monitoring' }).text, /Input Monitoring in Desktop setup/)
  const blocked = voiceLine({ ...event, receipt: 'desktop_untrusted_after' })
  assert.match(blocked.text, /Input sent/)
  assert(!blocked.access)
  assert.match(voiceLine({ ...event, receipt: 'desktop_model_untrusted' }).text, /model/i)
})

test('Incomplete Find notes give fixed recovery guidance without audio or tool prose', () => {
  for (const [receipt, guidance] of [
    ['find_first_ambiguous', /second app was not checked.*name both targets and apps/i],
    ['find_second_ambiguous', /first location was not rechecked.*second app only.*name both targets and apps/i],
  ]) {
    const event = { type: 'tool', ok: true, name: 'run_desktop_task', receipt,
      answer: 'Notes Preview top left', text: 'private', summary: 'Reminders General', area: 'bottom right' }
    const line = voiceLine(event)
    assert.equal(line.tone, 'note')
    assert.equal(line.glyph, 'eye')
    assert.match(line.text, /Two controls matched.*No input sent.*one match/i)
    assert.match(line.text, guidance)
    assert.doesNotMatch(JSON.stringify(line), /Notes|Preview|private|General|Reminders|top left|bottom right/)
    assert.equal(voiceLine({ ...event, name: 'save_memory' }).text, 'Tool returned a result')
    assert.equal(voiceLine({ ...event, ok: false }).tone, 'stopped')
  }
})

test('Transcript text, failed calls and previews cannot impersonate a confirmed write', () => {
  const stored = { type: 'tool', name: 'save_memory', ok: true, receipt: 'saved' }
  const text = voiceLine({ ...stored, type: 'text', text: 'Saved to Memory', role: 'tool', tone: 'success' })
  assert.equal(text.role, 'agent')
  assert(!text.tone && !text.glyph)
  assert.equal(voiceLine({ ...stored, ok: 'false' }).tone, 'stopped')
  assert.equal(voiceLine({ ...stored, ok: false }).text, 'Save to Memory stopped')
  assert.equal(voiceLine({ ...stored, type: 'tool_cancelled' }).text, 'Save to Memory cancelled')
  assert.equal(voiceLine({ ...stored, name: 'run_desktop_task', receipt: 'preview' }).tone, 'note')
  assert.equal(voiceLine({ ...stored, name: '__proto__' }).tone, 'note')
  assert.equal(voiceLine({ ...stored, receipt: 'constructor' }).tone, 'note')
  const incomplete = voiceLine({ ...stored, name: 'run_desktop_task', receipt: 'find_incomplete' })
  assert.equal(incomplete.tone, 'note')
  assert.match(incomplete.text, /Find incomplete.*No input sent/)
  assert.equal(voiceLine({ ...stored, receipt: 'returned' }).tone, 'note')
  assert.equal(voiceLine(stored).text, 'Saved to Memory')
  assert.equal(voiceLine(stored).tone, 'success')
  const heard = voiceLine({
    type: 'tool',
    name: 'run_desktop_task',
    ok: false,
    receipt: 'desktop_unclear',
    summary: 'greet screen',
  })
  assert.equal(heard.heard, 'greet screen')
  assert.equal(heard.tone, 'stopped')
  assert.equal(
    voiceLine({ type: 'tool', name: 'unknown_tool', ok: true, receipt: 'returned', summary: 'ignored' }).heard,
    undefined,
  )
  assert.equal(configuredVoice({ voice: 'text', local_only: false }, { google: true }), 'gemini')
  assert.equal(configuredVoice({ voice: 'text', local_only: false }, { fish: true }), 'fish_realtime')
  assert.equal(configuredVoice({ voice: 'text', local_only: false, agent_id: 'a1' }, { fish: true }), 'fish')
  assert.equal(configuredVoice({ voice: 'text', local_only: true }, { google: true, fish: true }), '')
  assert.equal(configuredVoice({ voice: 'gemini', local_only: false }, { google: true }), '')
})

test('A cut-in marks only the pending reply and its scheduled transcript cannot appear as a restart', () => {
  const pending = { role: 'agent', session: 'a', segment: 's', text: 'Step one', final: false }
  assert.equal(finishSpeech(pending, 'interrupt'), true)
  assert.equal(pending.interrupted, true)
  assert.equal(reviseSpeech([pending], { ...pending, text: 'Step one, step two' }, 'a'), true)
  assert.equal(pending.text, 'Step one')
  for (const current of [
    { role: 'user', text: '…', segment: 'speaker' },
    { role: 'agent', segment: 'done', final: true },
    { role: 'tool', final: true },
  ]) {
    assert.equal(finishSpeech(current, 'interrupt'), false)
    assert(!current.interrupted)
  }
})

test('Live keeps a short in-order lead-in during negotiation and discards it on cancel', () => {
  const sent = []
  const stream = new LiveInput((packet) => sent.push(packet))
  for (let i = 0; i < 70; i++) stream.frame(i)
  assert.equal(sent.length, 0)
  stream.connect()
  stream.frame(70)
  assert.deepEqual(
    sent,
    Array.from({ length: 65 }, (_, i) => i + 6),
  )
  stream.clear()
  stream.frame(71)
  stream.clear()
  stream.connect()
  assert.equal(sent.at(-1), 70)
})

function capture(rate) {
  const packets = []
  let Processor
  class Worklet {
    constructor() {
      this.port = {
        postMessage(data) {
          packets.push(structuredClone(data, { transfer: [data.buffer] }))
        },
      }
    }
  }
  runInNewContext(readFileSync(new URL('../public/input-worklet.js', import.meta.url), 'utf8'), {
    sampleRate: rate,
    AudioWorkletProcessor: Worklet,
    registerProcessor: (name, impl) => {
      assert.equal(name, 'desktop-input')
      Processor = impl
    },
  })
  const processor = new Processor()
  const feed = (value) => {
    const input = new Float32Array(rate).fill(value)
    for (let at = 0; at < input.length; at += 128) assert(processor.process([[input.subarray(at, at + 128)]]))
  }
  return { processor, packets, feed }
}

for (const rate of [16000, 44100, 48000, 96000]) {
  test('One second of ' + rate + ' Hz input yields 50 whole 20 ms packets', () => {
    const { processor, packets, feed } = capture(rate)
    assert(processor.process([]))
    feed(1.3)
    assert.equal(packets.length, 50)
    assert(packets.every((v) => v.length === 320 && v.every((n) => n === 32767)))
    feed(-1.4)
    assert.equal(packets.length, 100)
    assert(packets.slice(50).every((v) => v.every((n) => n === -32768)))
  })
}
test('Speaker guard, microphone transient and warm-up windows', () => {
  assert.equal(echoSafe(TRANSIENT_MS - 1, false), false)
  assert.equal(echoSafe(TRANSIENT_MS, false), true)
  assert.equal(echoSafe(2000, true), false)
  assert.equal(WARM_MS, TRANSIENT_MS + 45 * 20)
  assert.equal(LEAD, 0.055)
  assert.equal(FADE, 0.006)
})
test('Only the first 144 output samples fade in', () => {
  const raw = new Int16Array(320).fill(16384)
  const front = pcm(raw)
  assert.equal(front[0], 0)
  assert.equal(front[72], 0.25)
  assert.equal(front[144], 0.5)
  assert.equal(pcm(raw, false)[0], 0.5)
})
test('Closing a live call releases tracks once and discards events for a stale session', async () => {
  const events = [],
    ops = []
  const voice = new Conversation(
    async (op) => ops.push(op),
    (message) => events.push(message),
  )
  voice.open = true
  voice.id = 'here'
  voice.ready = true
  voice.receive({ id: 'old', type: 'ended' })
  assert(voice.open)
  let closed = 0,
    stopped = 0
  voice.media = {
    getTracks: () => [
      {
        stop() {
          stopped++
        },
      },
    ],
  }
  voice.fish = {
    async end() {
      closed++
    },
  }
  await Promise.all([voice.end(), voice.end()])
  assert.deepEqual(ops, ['voice_close'])
  assert.equal(stopped, 1)
  assert.equal(closed, 1)
  assert(!voice.open && !voice.ready)
  voice.receive({ type: 'text', role: 'user', final: true, text: 'ignored' })
  assert.equal(events.length, 1)
})
test('Microphone echo protection defaults on and only an explicit direct feed disables it', async () => {
  for (const option of [undefined, false, 'true', true]) {
    let requested
    const voice = new Conversation(
      async () => assert.fail(),
      () => {},
      async (constraints) => {
        requested = constraints.audio
        throw Error('Intentional capture failure')
      },
    )
    await assert.rejects(
      voice.start({ voice: 'fish', direct_mic: option, mic: 'scarlett' }),
      /Intentional capture failure/,
    )
    assert.deepEqual(requested.echoCancellation, option === true ? { exact: false } : true)
    assert.deepEqual(requested.deviceId, { exact: 'scarlett' })
  }
})
test('Mute during calibration cancels setup before a pending microphone can publish', async () => {
  const media = trackFixture()
  const voice = new Conversation(async () => {}, () => {})
  voice.media = media
  voice.open = true
  await voice.toggleMute()
  assert.equal(media.track.stops, 1)
  assert(!voice.open && !voice.ready)
})

test('Mute controls Fish publication once connected', async () => {
  const voice = new Conversation(
    () => {},
    () => {},
  )
  voice.open = true
  let requests = 0
  voice.fish = {
    async setMicMuted() {
      requests++
    },
  }
  voice.ready = true
  await voice.toggleMute()
  assert.equal(voice.muted, true)
  await voice.toggleMute()
  assert.equal(voice.muted, false)
  assert.equal(requests, 2)
})
function deferred() {
  let resolve, reject
  const promise = new Promise((yes, no) => {
    resolve = yes
    reject = no
  })
  return { promise, resolve, reject }
}
function fakeMicrophone(t, get) {
  const old = Object.getOwnPropertyDescriptor(globalThis, 'navigator')
  Object.defineProperty(globalThis, 'navigator', {
    configurable: true,
    value: { mediaDevices: { getUserMedia: get } },
  })
  t.after(() => {
    if (old) Object.defineProperty(globalThis, 'navigator', old)
    else delete globalThis.navigator
  })
}
function trackFixture() {
  const track = {
    stops: 0,
    stop() {
      this.stops++
    },
  }
  return { track, getTracks: () => [track] }
}
test('End while waiting for microphone permission never starts a provider', async (t) => {
  const mic = deferred(),
    media = trackFixture(),
    messages = []
  fakeMicrophone(t, () => mic.promise)
  const voice = new Conversation(
    async (op) => messages.push(op),
    () => {},
  )
  const opening = voice.start({ voice: 'fish' })
  await voice.end()
  mic.resolve(media)
  await opening
  assert.equal(media.track.stops, 1)
  assert.deepEqual(messages, [])
  assert(!voice.open)
})
test('Late voice handshakes and late close calls cannot close a fresh provider', async (t) => {
  const old = deferred(),
    now = deferred(),
    ready = deferred(),
    fresh = deferred()
  const media = [trackFixture(), trackFixture()]
  let count = 0
  fakeMicrophone(t, async () => media[count++])
  const closed = []
  let first, second
  const voice = new Conversation(
    async (op, payload) => {
      if (op === 'voice_close') {
        closed.push(payload.id)
        return
      }
      assert.equal(op, 'voice_open')
      if (!first) {
        first = payload.id
        ready.resolve()
        return old.promise
      }
      second = payload.id
      fresh.resolve()
      return now.promise
    },
    () => {},
  )
  const previous = voice.start({ voice: 'fish' })
  await ready.promise
  await voice.end()
  const current = voice.start({ voice: 'fish' })
  await fresh.promise
  old.resolve({ id: first })
  await previous
  assert.notEqual(first, second)
  assert.equal(voice.id, second)
  assert(voice.open)
  assert.deepEqual(closed, [first, first])
  voice.receive({ type: 'ended', id: first })
  assert(voice.open)
  await voice.end()
  now.resolve({ id: second })
  await current
  assert.deepEqual(closed, [first, first, second, second])
  assert.equal(media[0].track.stops, 1)
  assert.equal(media[1].track.stops, 1)
})
test('A failed mute shuts down input and a delayed mute cannot change a new call', async () => {
  const calls = [],
    events = []
  const voice = new Conversation(
    async (op, data) => calls.push([op, data]),
    (v) => events.push(v),
  )
  const fail = deferred()
  voice.fish = { setMicMuted: () => fail.promise, async end() {} }
  voice.id = 'one'
  voice.open = voice.ready = true
  const media = (voice.media = trackFixture())
  const muted = voice.toggleMute()
  fail.reject(Error('microphone unavailable'))
  await assert.rejects(muted)
  assert(!voice.open && !voice.muted && !voice.changingMute)
  assert.equal(media.track.stops, 1)
  assert.deepEqual(calls, [['voice_close', { id: 'one' }]])
  const late = deferred()
  let toggles = 0
  voice.fish = {
    setMicMuted: () => {
      toggles++
      return late.promise
    },
    async end() {},
  }
  voice.id = 'two'
  voice.open = voice.ready = true
  const request = voice.toggleMute()
  await voice.toggleMute()
  assert.equal(toggles, 1)
  await voice.end()
  voice.id = 'three'
  voice.open = voice.ready = true
  late.resolve()
  await request
  assert(!voice.muted && voice.ready)
  assert(!events.includes('Muted'))
  await voice.end()
})
test('A stalled join releases the device, warns the caller and closes a late session', async (t) => {
  const joined = deferred(),
    opening = deferred(),
    events = [],
    closed = []
  const media = trackFixture()
  const voice = new Conversation(
    async (op, data) => {
      if (op === 'voice_close') return closed.push(data.id)
      assert.equal(op, 'voice_open')
      opening.resolve(data.id)
      return joined.promise
    },
    (status) => events.push(status),
    async () => media,
  )
  const timers = []
  const clock = t.mock.method(globalThis, 'setTimeout', (callback, delay) => {
    timers.push({ callback, delay })
    return 0
  })
  const task = voice.start({ voice: 'fish' })
  const id = await opening.promise
  clock.mock.restore()
  const watchdog = timers.find((x) => x.delay === 32000)
  assert(watchdog)
  watchdog.callback()
  assert.equal(media.track.stops, 1)
  assert(!voice.open && events.includes('Voice setup timed out'))
  joined.resolve({ id })
  await task
  assert.deepEqual(closed, [id, id])
})
test('Fish cuts the selected microphone before waiting for remote mute or hangup', async () => {
  const muted = deferred(),
    ended = deferred(),
    track = {
      enabled: true,
      stop() {
        this.stopped = true
      },
    }
  const voice = new Conversation(
    async () => {},
    () => {},
  )
  voice.open = voice.ready = true
  voice.media = { getAudioTracks: () => [track], getTracks: () => [track] }
  voice.fish = { setMicMuted: () => muted.promise, end: () => ended.promise }
  const change = voice.toggleMute()
  assert.equal(track.enabled, false)
  const hanging = voice.end()
  assert(track.stopped)
  muted.resolve()
  ended.resolve()
  await Promise.all([change, hanging])
  assert.equal(track.enabled, false)
  assert(!voice.open)
})

test('Fish live captions replace a segment, preserve receipts, and never revise a previous call', () => {
  const msg = (text, final = false) => voiceLine({ type: 'text', segmentId: 'u1', role: 'user', text, final })
  const lines = [
    { ...msg('Get me a'), session: 'a' },
    { role: 'tool', text: 'Checked' },
  ]
  assert.equal(reviseSpeech(lines, msg('Get me a travel router', true), 'a'), true)
  assert.equal(reviseSpeech(lines, msg('Get me', false), 'a'), true)
  assert.equal(reviseSpeech(lines, msg('Never overwrite', true), 'b'), false)
  assert.equal(reviseSpeech(lines, voiceLine({ type: 'text', role: 'user', text: 'next' }), 'a'), false)
  assert.deepEqual(
    lines.map((x) => x.text),
    ['Get me a travel router', 'Checked'],
  )
  const late = [
    { ...msg('…', true), session: 'a' },
    { role: 'agent', text: 'I would take the ferry.' },
  ]
  assert(reviseSpeech(late, msg('Train or ferry?', true), 'a'))
  assert(reviseSpeech(late, msg('Duplicate', true), 'a'))
  assert.deepEqual(
    late.map((v) => v.text),
    ['Train or ferry?', 'I would take the ferry.'],
  )
  const receipt = { type: 'tool', name: 'research_with_firecrawl', ok: true, receipt: 'research' }
  assert.equal(voiceLine(receipt).firecrawl, true)
  assert.equal(voiceLine({ ...receipt, name: 'save_memory' }).firecrawl, false)
  const search = voiceLine({ ...receipt, name: 'run_desktop_task', receipt: 'indexed' })
  assert.equal(search.firecrawl, true)
  assert.equal(search.tone, 'note')
  assert.match(search.text, /Reviews unconfirmed/)
  assert.equal(voiceLine({ ...receipt, name: 'run_desktop_task', receipt: 'blocked' }).firecrawl, false)
})

function studioSource(native = true, guard = false) {
  let Processor
  runInNewContext(readFileSync(new URL('../public/studio-input.js', import.meta.url), 'utf8'), {
    sampleRate: 48000,
    AudioWorkletProcessor: class {
      port = {}
    },
    registerProcessor(name, cls) {
      assert.equal(name, 'studio-input')
      Processor = cls
    },
  })
  return new Processor({ processorOptions: { native, guard } })
}
test('Direct audio bounds latency, discards muted input and handles a disconnected device', () => {
  const proc = studioSource(),
    out = new Float32Array(128)
  proc.port.onmessage({ data: new Int16Array(64000).fill(30000) })
  assert.equal(proc.end - proc.begin, proc.buffer.length)
  assert(proc.buffer.length <= 48000 / 2)
  proc.process([], [[out]])
  assert(out.every((x) => x > 0.9 && x <= 1))
  proc.port.onmessage({ data: null })
  proc.process([], [[out]])
  assert(out.every((x) => x === 0))
  assert(proc.buffer.every((x) => x === 0))
})
test('Studio input raises quiet speech, preserves transients and leaves room tone alone', () => {
  const proc = studioSource(false),
    input = new Float32Array(128),
    out = new Float32Array(128)
  const pass = (amp) => proc.process([[input.fill(amp)]], [[out]])
  for (let i = 0; i < 40; i++) pass(0.001)
  assert(out.every((x) => x < 0.0011))
  for (let i = 0; i < 40; i++) pass(0.03)
  assert(out.every((x) => x > 0.49 && x < 0.55))
  pass(-0.9)
  assert(out.every((x) => x > -0.91 && x < -0.89))
})
test('A cancelled studio call releases both the input device and outgoing track', async () => {
  const closed = []
  const voice = new Conversation(
    async () => {},
    () => {},
  )
  voice.open = true
  const media = (name) => ({ getTracks: () => [{ stop: () => closed.push(name) }] })
  voice.media = media('out')
  voice.direct = { raw: media('in'), context: { close: async () => closed.push('context') } }
  await Promise.all([voice.end(), voice.end()])
  assert.deepEqual(closed, ['in', 'context', 'out'])
})

test('Only this call’s reply is an echo reference and a near-end speaker can still interrupt', () => {
  const proc = studioSource(false, true)
  let seed = 76
  const noise = () => (seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32 - 0.5
  const speech = Float32Array.from({ length: 48000 }, noise)
  // A delayed, attenuated and noisy copy of the same speech comes back
  // through the speakers. An independent voice enters mid-answer.
  const out = new Float32Array(128),
    window = new Float32Array(128)
  let bleed = 0,
    human = 0
  for (let j = 0; j < 370; j++) {
    const i = j * 128
    for (let k = 0; k < 128; k++)
      window[k] = (speech[i + k - 4800] || 0) * 0.24 + (j > 200 ? 0.45 : 0.012) * noise()
    proc.process([[window], [speech.subarray(i, i + 128)]], [[out]])
    if (j > 80 && j <= 200) bleed += out.reduce((sum, x) => sum + x * x, 0)
    if (j > 230) human += out.reduce((sum, x) => sum + x * x, 0)
  }
  assert(bleed < 0.02)
  assert(human > 100)
  proc.port.onmessage({ data: null })
  assert(proc.guard.input.every((v) => v === 0))
  assert(proc.guard.reply.every((v) => v === 0))
})

test('Direct input asks macOS before opening a billable call and respects Stop while pending', async () => {
  for (const stop of [true, false]) {
    const requests = []
    let reply
    const voice = new Conversation(
      (type) => {
        requests.push(type)
        return new Promise((resolve) => {
          reply = resolve
        })
      },
      () => {},
      () => assert.fail('Direct input should not ask the browser for a second microphone'),
    )
    const opening = voice.start({ voice: 'fish_realtime', direct_mic: true, mic: '' }, true)
    assert.deepEqual(requests, ['direct_permission'])
    if (stop) await voice.end()
    reply(stop)
    if (stop) await opening
    else await assert.rejects(opening, /Allow Microphone/)
    assert.equal(voice.open, false)
    assert.deepEqual(requests, ['direct_permission'])
  }
})

test('Direct microphone reads are explicitly unmuted even on the first call and stop at hangup', async (t) => {
  const restore = [globalThis.AudioContext, globalThis.AudioWorkletNode]
  t.after(() => {
    ;[globalThis.AudioContext, globalThis.AudioWorkletNode] = restore
  })
  globalThis.AudioContext = class {
    sampleRate = 44100
    audioWorklet = { addModule: async () => {} }
    async resume() {}
    async close() {}
    createMediaStreamDestination() {
      return { stream: { getTracks: () => [] } }
    }
  }
  globalThis.AudioWorkletNode = class {
    port = { postMessage() {} }
    connect() {}
  }
  const requests = []
  const voice = new Conversation(
    async (action, data) => {
      if (action === 'direct_start') return { rate: 44100 }
      if (action === 'direct_pull') requests.push(data)
      return null
    },
    () => {},
  )
  voice.open = true
  voice.id = 'mic'
  await voice.studioSource(null, voice.epoch)
  await voice.end()
  await new Promise((resolve) => setTimeout(resolve, 35))
  assert.deepEqual(requests, [{ id: 'mic', muted: false }])
})

test('Listening waits for the last audible packet and a cancelled reply cannot re-arm it', () => {
  const nodes = [],
    statuses = []
  const ctx = {
    currentTime: 0,
    createBuffer(channels, n, rate) {
      return { duration: n / rate, copyToChannel() {} }
    },
    createBufferSource() {
      const node = { connect() {}, disconnect() {}, start() {}, stop() {} }
      nodes.push(node)
      return node
    },
  }
  const voice = new Conversation(
    async () => {},
    (value) => statuses.push(value),
  )
  voice.open = voice.ready = true
  voice.player = new Player(ctx, false)
  const packet = { type: 'audio', data: btoa('abcd') }
  voice.receive(packet)
  voice.receive(packet)
  voice.receive({ type: 'turn' })
  nodes[0].onended()
  assert.deepEqual(statuses, ['Speaking', 'Speaking'])
  nodes[1].onended()
  assert.equal(statuses.at(-1), 'Listening')
  voice.receive(packet)
  voice.receive({ type: 'turn' })
  voice.receive({ type: 'interrupt' })
  assert.equal(nodes[2].onended, null)
  assert.equal(statuses.at(-1), 'Listening')
  voice.receive(packet)
  voice.receive({ type: 'turn' })
  voice.muted = true
  nodes[3].onended()
  assert.equal(statuses.at(-1), 'Speaking')
})

test('Fish speaker references follow subscriptions, including a second audio track and reconnects', async (t) => {
  const old = globalThis.MediaStream
  t.after(() => {
    globalThis.MediaStream = old
  })
  globalThis.MediaStream = class {
    constructor([track]) {
      this.track = track
    }
  }
  const handlers = new Map(),
    attached = new Set()
  const track = (id) => ({ kind: 'audio', mediaStreamTrack: id })
  const speech = track('words'),
    other = track('other')
  const room = {
    on: (name, fn) => handlers.set(name, fn),
    off: (name, fn) => {
      assert.equal(handlers.get(name), fn)
      handlers.delete(name)
    },
    remoteParticipants: new Map([['agent', { audioTrackPublications: new Map([['a', { track: speech }]]) }]]),
  }
  const call = new Conversation(
    async () => {},
    () => {},
  )
  call.open = true
  const leveler = {}
  call.direct = {
    leveler,
    context: {
      createMediaStreamSource: (stream) => ({
        connect(to, out, input) {
          assert.equal(to, leveler)
          assert.deepEqual([out, input], [0, 1])
          assert(!attached.has(stream.track))
          attached.add(stream.track)
        },
        disconnect() {
          assert(attached.delete(stream.track))
        },
      }),
      async close() {},
    },
  }
  call.monitorReply(room, call.epoch)
  const subscribe = handlers.get('trackSubscribed')
  subscribe(speech)
  subscribe(other)
  subscribe({ ...track('screen'), source: 'screen_share_audio' })
  assert.deepEqual([...attached], ['words', 'other'])
  handlers.get('trackUnsubscribed')(other)
  assert.deepEqual([...attached], ['words'])
  subscribe(track('again'))
  await call.end()
  subscribe(other)
  assert(!attached.size && !handlers.size)
})

test('Store refusals end the live lookup before any challenge, polling or page interaction', () => {
  const script = readFileSync(new URL('../src-rust/src/engine/retail/catalog.js', import.meta.url), 'utf8')
  const inspect = (title, heading, body = '') => {
    const document = {
      title,
      body: { innerText: body },
      querySelector: (s) => (s === 'h1' ? { innerText: heading } : null),
    }
    const read = runInNewContext('(' + script + ')', {
      location: { origin: 'https://www.bestbuy.ca', pathname: '/en-ca/search' },
      document,
    })
    return read({ step: 'list', expected: '/en-ca/search' })
  }
  assert.equal(inspect('Access Denied', 'Access Denied').storeDenied, true)
  assert.equal(inspect('', 'Verify you are human').storeDenied, true)
  assert.equal(inspect('', '', 'You do not have permission to access this page.').storeDenied, true)
  assert.equal(inspect('Best Buy', 'Loading products'), null)
})

function mutedSession() {
  const requests = []
  const voice = new Conversation(async (op, data) => requests.push({ op, data }), () => {})
  voice.id = 'call'
  voice.open = voice.ready = voice.muted = true
  const media = trackFixture()
  voice.media = { ...media, getAudioTracks: media.getTracks }
  media.track.enabled = false
  return { voice, track: media.track, requests }
}

test('Start muted silences the device before the provider opens', async () => {
  const media = trackFixture()
  media.track.enabled = true
  media.track.addEventListener = () => {}
  let began = false
  const voice = new Conversation(async (op) => {
    if (op === 'voice_open') {
      began = media.track.enabled === false
    }
    throw Error('Fixture stopped')
  }, () => {}, async () => ({ ...media, getAudioTracks: media.getTracks }))
  await assert.rejects(voice.start({ voice: 'gemini', start_muted: true }))
  assert(began)
  assert.equal(media.track.stops, 1)
})

test('Hold is bounded to one muted call and the track is silenced before release returns', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const { voice, track } = mutedSession()
  assert(voice.beginTalk())
  assert(!voice.beginTalk())
  assert(track.enabled && !voice.muted)
  voice.releaseTalk()
  assert(!track.enabled && voice.muted)
  voice.releaseTalk()
  assert(voice.beginTalk())
  t.mock.timers.tick(30000)
  assert(!track.enabled && voice.muted)
  assert(voice.beginTalk())
  voice.receive({ type: 'mode', mode: 'reconnecting' })
  assert(!track.enabled && voice.muted)
  await voice.toggleMute()
  assert(!voice.beginTalk())
  assert(track.enabled)
  await voice.end()
  assert(!voice.beginTalk())
})

test('Releasing during a delayed Fish unmute cannot reopen audio', async () => {
  const { voice, track } = mutedSession()
  const pending = deferred()
  voice.fish = { setMicMuted: () => pending.promise, end: async () => {} }
  assert(voice.beginTalk())
  voice.releaseTalk()
  assert.equal(track.stops, 1)
  pending.resolve()
  await Promise.resolve()
  assert(!track.enabled && !voice.open)
})

test('Hold ends a Gemini turn, but leaves Realtime replies intact and only sends silence', async (t) => {
  t.mock.timers.enable({ apis: ['setInterval'] })
  for (const service of ['gemini', 'fish_realtime']) {
    const { voice, requests } = mutedSession()
    voice.service = service
    voice.stream = new LiveInput(() => {})
    assert(voice.beginTalk())
    voice.unfinished = true
    voice.releaseTalk()
    t.mock.timers.tick(1100)
    if (service === 'gemini') {
      assert.deepEqual(requests, [{ op: 'voice_input', data: { id: 'call', kind: 'end', value: '' } }])
    } else {
      assert.equal(requests.length, 50)
      for (const { data } of requests) {
        assert.equal(data.kind, 'audio')
        assert.deepEqual(Buffer.from(data.value, 'base64'), Buffer.alloc(640))
      }
    }
    await voice.end()
  }
})

test('A delayed or repeated stop never opens a muted input', async () => {
  for (const service of ['gemini', 'gemini4', 'duplex', 'fish', 'fish_realtime']) {
    const { voice, track } = mutedSession()
    voice.service = service
    const stop = () => voice.receive({ type: 'requested_stop' })
    stop()
    assert(voice.muted && !track.enabled)
    assert(voice.beginTalk())
    voice.releaseTalk()
    stop()
    assert(voice.muted && !track.enabled)
    await voice.toggleMute()
    stop()
    stop()
    assert(voice.muted && !track.enabled)
    await voice.end()
  }
})

test('A missing microphone starts muted on the default and a hold interrupts half-duplex playback', async (t) => {
  const restore = [globalThis.AudioContext, globalThis.AudioWorkletNode]
  t.after(() => {
    ;[globalThis.AudioContext, globalThis.AudioWorkletNode] = restore
  })
  let now = 0
  t.mock.method(performance, 'now', () => now)
  globalThis.AudioContext = class {
    audioWorklet = { addModule: async () => {} }
    async resume() {}
    async close() {}
    createAnalyser() { return { disconnect() {} } }
    createMediaStreamSource() { return { connect() {}, disconnect() {} } }
  }
  globalThis.AudioWorkletNode = class {
    port = {}
    disconnect() {}
  }
  for (const service of ['gemini', 'gemini4']) {
    const media = trackFixture()
    media.track.addEventListener = () => {}
    media.track.enabled = true
    const inputs = [], states = []
    const voice = new Conversation(async (op, data) => {
      if (op === 'voice_open') {
        assert(!media.track.enabled)
        return { id: data.id }
      }
      if (op === 'voice_input') inputs.push(data.kind)
    }, (status) => states.push(status), async ({ audio }) => {
      if (audio.deviceId) throw Object.assign(Error(), { name: 'NotFoundError' })
      return { ...media, getAudioTracks: media.getTracks }
    })
    await voice.start({ voice: service, mic: 'unplugged' })
    assert(voice.ready && voice.muted && !media.track.enabled)
    assert.match(states.at(-1), /Muted.*default mic/)
    let playing = true
    voice.player = {
      active: () => playing,
      stop: () => { playing = false },
      push: () => { playing = true },
    }
    now += WARM_MS
    const frame = () => voice.node.port.onmessage({ data: new Int16Array([10]) })
    frame()
    assert.deepEqual(inputs, [])
    assert(voice.beginTalk())
    assert(!playing)
    voice.receive({ type: 'audio', data: 'late' })
    voice.receive({ type: 'workflow_receipt', data: 'late' })
    frame()
    voice.releaseTalk()
    frame()
    assert.deepEqual(inputs, ['interrupt', 'audio', 'end'])
    assert(voice.muted && !media.track.enabled)
    await voice.end()
  }
})

test('A processing constraint failure never switches to another mic', async () => {
  let attempts = 0
  const voice = new Conversation(async () => {}, () => {}, async () => {
    attempts++
    throw Object.assign(Error(), { name: 'OverconstrainedError', constraint: 'echoCancellation' })
  })
  await assert.rejects(voice.start({ voice: 'gemini', mic: 'studio', direct_mic: true }))
  assert.equal(attempts, 1)
})

test('Muting after speech closes the turn without a hold', async (t) => {
  t.mock.timers.enable({ apis: ['setInterval'] })
  for (const service of ['gemini', 'fish_realtime']) {
    const { voice, requests } = mutedSession()
    voice.service = service
    voice.stream = new LiveInput(() => {})
    await voice.toggleMute()
    await voice.toggleMute()
    t.mock.timers.tick(1100)
    assert.deepEqual(requests, [], 'Nothing was said')
    await voice.toggleMute()
    voice.unfinished = true
    await voice.toggleMute()
    t.mock.timers.tick(1100)
    const kinds = requests.map(({ data }) => data.kind)
    assert.deepEqual(kinds, service === 'gemini' ? ['end'] : Array(50).fill('audio'))
    await voice.end()
  }
})

test('Stop speaking only interrupts playback, including on mute and during a steerable watch', () => {
  assert.match(widget(), /<button type="button" class="stop-speaking" hidden>Stop speaking<\/button>/)
  for (const service of ['gemini', 'gemini4', 'fish_realtime']) {
    for (const muted of [true, false]) {
      const { voice, track, requests } = mutedSession()
      voice.service = service
      voice.muted = muted
      track.enabled = !muted
      const played = []
      let playing = false
      voice.player = {
        active: () => playing,
        push(data) { playing = true; played.push(data) },
        stop() { playing = false },
      }
      const button = { hidden: true }
      let fits = 0
      const sync = stopSpeakingControl(button, voice, () => 'watch', () => fits++)
      sync()
      assert(button.hidden)
      voice.receive({ type: 'audio', data: 'reply' })
      sync()
      assert(!button.hidden)
      assert.match(button.title, /Watch for the Preview button instead/)
      button.onclick({ isTrusted: false })
      assert(playing)
      button.onclick({ isTrusted: true })
      assert(button.hidden)
      assert.equal(fits, 2)
      voice.receive({ type: 'audio', data: 'late' })
      sync()
      assert(button.hidden)
      voice.receive({ type: 'interrupt' })
      voice.receive({ type: 'audio', data: 'correction' })
      sync()
      assert(!button.hidden)
      assert.deepEqual(played, ['reply', 'correction'])
      playing = false // Playback finishes between render and click.
      button.onclick({ isTrusted: true })
      assert(button.hidden)
      assert(voice.open && voice.ready)
      assert.equal(voice.muted, muted)
      assert.equal(track.enabled, !muted)
      assert.deepEqual(requests, [{ op: 'voice_input', data: { id: 'call', kind: 'interrupt', value: '' } }])
    }
  }
})

test('Stop speaking clears queued receipts and leaves a held mic and provider calls alone', () => {
  const { voice, requests } = mutedSession()
  const button = { hidden: true }
  const sync = stopSpeakingControl(button, voice, () => null, () => {})
  const hold = voice.hold = {}
  voice.muted = false
  voice.service = 'fish_realtime'
  let finish
  const played = []
  voice.player = {
    active: () => false,
    push: data => played.push(data),
    afterPlayback: done => { finish = done },
    stop() {},
  }
  voice.receive({ type: 'workflow_receipt', data: 'first' })
  voice.receive({ type: 'task_receipt', data: 'queued', follow: true })
  voice.receive({ type: 'audio', data: 'overlapping' })
  sync()
  assert(!button.hidden)
  button.onclick({ isTrusted: true })
  finish()
  voice.receive({ type: 'audio', data: 'late' })
  assert.deepEqual(played, ['first'])
  assert(button.hidden)
  voice.fish = { isSpeaking: true, interrupt() { this.isSpeaking = false } }
  sync()
  assert(!button.hidden)
  button.onclick({ isTrusted: true })
  assert(button.hidden)
  voice.duplex = { speaking: true, stopSpeaking() { this.speaking = false; return true } }
  sync()
  assert(!button.hidden)
  button.onclick({ isTrusted: true })
  assert(button.hidden)
  assert.equal(voice.hold, hold)
  assert(!voice.muted && voice.open)
  assert.deepEqual(requests, [])
  voice.open = false
  voice.duplex.speaking = true
  sync()
  assert(button.hidden)
})

test('Space drops the rest of a Gemini reply and never the next one', () => {
  for (const next of [{ type: 'turn' }, { type: 'interrupt' }, { type: 'tool', name: 'save_memory' }]) {
    const { voice } = mutedSession()
    voice.service = 'gemini'
    voice.muted = false
    const played = []
    let playing = false
    voice.player = {
      active: () => playing,
      stop: () => { playing = false },
      push: (data) => { playing = true; played.push(data) },
      afterPlayback() {},
    }
    voice.receive({ type: 'audio', data: 'one' })
    voice.stopSpeaking()
    voice.receive({ type: 'audio', data: 'late' })
    assert.deepEqual(played, ['one'])
    assert(!voice.muted)
    voice.receive(next)
    voice.receive({ type: 'audio', data: 'two' })
    assert.deepEqual(played, ['one', 'two'])
    // This reply had already arrived in full. Nothing is left to drop.
    voice.receive({ type: 'turn' })
    voice.stopSpeaking()
    voice.receive({ type: 'audio', data: 'three' })
    assert.deepEqual(played, ['one', 'two', 'three'])
  }
})

test('A later step waits for the spoken result before it and is then heard', () => {
  const { voice } = mutedSession()
  voice.service = 'fish_realtime'
  voice.muted = false
  const played = []
  const ends = []
  voice.player = { push: (data) => played.push(data), afterPlayback: (done) => ends.push(done), stop() {} }
  voice.receive({ type: 'task_receipt', data: 'summary' })
  voice.receive({ type: 'audio', data: 'suppressed reply' })
  voice.receive({ type: 'audio', data: 'opened', follow: true })
  voice.receive({ type: 'task_receipt', data: 'image ready', follow: true })
  assert.deepEqual(played, ['summary'])
  ends.shift()()
  assert.deepEqual(played, ['summary', 'opened', 'image ready'])
  voice.receive({ type: 'task_receipt', data: 'again' })
  voice.receive({ type: 'audio', data: 'cut', follow: true })
  voice.receive({ type: 'interrupt' })
  for (const done of ends) done()
  assert(!played.includes('cut'))
})

test('Every stop code from voice.rs has a visible message', () => {
  const source = readFileSync(new URL('../src-rust/src/voice.rs', import.meta.url), 'utf8')
  const rules = source.slice(source.indexOf('const STOP_REASONS'), source.indexOf('fn tool_error'))
  const codes = [...rules.matchAll(/(?:\n {4}\(|Some\(\()\s*"([a-z_]+)",/g)].map((found) => found[1])
  for (const code of ['task_timeout', 'desktop_covered', 'chrome_unverified', 'pause_timeout', 'step_limit'])
    assert(codes.includes(code), code)
  for (const receipt of codes) {
    const line = voiceLine({ type: 'tool', name: 'run_desktop_task', ok: false, receipt })
    assert.notEqual(line.text, 'Desktop task stopped', receipt)
    assert.equal(line.tone, 'stopped')
  }
  const clicked = voiceLine({ type: 'tool', name: 'run_desktop_task', ok: false, receipt: 'click_unverified' })
  assert.match(clicked.text, /Clicked once.*Do not repeat the click/)
  const other = voiceLine({ type: 'tool', name: 'generate_image', ok: false, receipt: 'task_timeout' })
  assert.match(other.text, /ran out of time/)
  assert.equal(voiceLine({ type: 'tool', name: 'x', ok: false, receipt: 'constructor' }).text, 'Tool stopped')
})

test('Missing desktop replies give safe next steps without forwarding a transport error', async (t) => {
  const { AgentSession } = await import('@fishaudio/agent-client')
  const { startFish } = await import('../public/fish-client.js')
  t.mock.method(AgentSession, 'start', async ({ clientTools }) => clientTools)
  let calls = 0
  const tools = await startFish({
    invoke: async () => {
      calls++
      throw Error('private fixture')
    },
  })
  const reply = await tools.run_desktop_task({ goal: 'Scroll down' }, { callId: 'fixture' })
  assert.match(reply.error, /Activity and Desktop setup/)
  assert(!reply.error.includes('private fixture'))
  assert.equal(calls, 1)
  assert.equal((await tools.save_memory({}, { callId: 'fixture2' })).error, 'Tool stopped or unavailable')
})

test('A Fish call explains why it ended and shows a dropped connection', async () => {
  const { endMessage, connectionMode } = await import('../public/fish-client.js')
  assert.equal(endMessage('user_hangup'), 'Call ended')
  for (const reason of ['agent_hangup', 'llm_endpoint_failure', 'internal_error', 'connection_lost', 'toString'])
    assert.match(endMessage(reason), /Start voice again|start voice again/)
  const states = []
  const voice = new Conversation(async () => {}, (status) => states.push(status))
  voice.open = voice.ready = true
  const status = connectionMode((event) => voice.receive(event))
  for (const next of ['connected', 'reconnecting', 'connected', 'ended']) status(next)
  assert.deepEqual(states, ['Reconnecting', 'Listening'])
  voice.receive({ type: 'ended', message: endMessage('connection_lost') })
  assert.match(states.at(-1), /^Fish Audio disconnected/)
})

function audioDevices(t, clock) {
  const saved = ['AudioContext', 'AudioWorkletNode', 'MediaStream', 'RTCPeerConnection'].map((name) => [
    name, globalThis[name],
  ])
  t.after(() => { for (const [name, value] of saved) globalThis[name] = value })
  let now = 0
  t.mock.method(performance, 'now', clock ?? (() => (now += WARM_MS)))
  globalThis.AudioContext = class {
    audioWorklet = { addModule: async () => {} }
    async resume() {}
    async close() {}
    createAnalyser() { return { disconnect() {} } }
    createMediaStreamSource() { return { connect() {}, disconnect() {} } }
  }
  globalThis.AudioWorkletNode = class {
    port = {}
    disconnect() {}
  }
  const media = trackFixture()
  media.track.addEventListener = () => {}
  return async () => ({ ...media, getAudioTracks: media.getTracks })
}

test('Live PCM becomes ready on the first successful eligible send', async (t) => {
  let now = 0
  const capture = audioDevices(t, () => now)
  for (const service of ['gemini', 'gemini4', 'fish_realtime']) {
    now = 0
    const events = []
    const voice = new Conversation(async (op, data) => {
      if (op === 'voice_open') return { id: data.id }
      if (op === 'voice_input') events.push([data.kind, now])
      return true
    }, (status) => events.push([status, now]), capture)
    t.after(() => voice.end())
    await voice.start({ voice: service })
    const frame = () => voice.node.port.onmessage({ data: new Int16Array([10]) })
    now = TRANSIENT_MS - 1
    frame()
    now = TRANSIENT_MS
    voice.player.active = () => service === 'gemini4'
    frame()
    await Promise.resolve()
    if (service === 'gemini4') {
      assert(!voice.ready)
      now += 20
      voice.player.active = () => false
      frame()
      await Promise.resolve()
    }
    assert(voice.ready)
    const first = now
    now += 20
    frame()
    await Promise.resolve()
    assert.deepEqual(events, [
      ['Calibrating microphone', 0], ['audio', first], ['Ready · speak now', first], ['audio', now],
    ])
    await voice.end()
  }
})

test('Buffered PCM waits for connection and a successful send from the current call', async (t) => {
  let now = 0
  const capture = audioDevices(t, () => now)
  for (const outcome of ['sent', 'failed', 'cancelled']) {
    now = 0
    const joining = deferred(), sending = deferred(), events = []
    const voice = new Conversation((op) => {
      if (op === 'voice_open') return joining.promise
      if (op === 'voice_input') return sending.promise
      return Promise.resolve()
    }, (status) => events.push(status), capture)
    t.after(() => voice.end())
    const opening = voice.start({ voice: 'gemini' })
    await new Promise(setImmediate)
    now = TRANSIENT_MS
    voice.node.port.onmessage({ data: new Int16Array([10]) })
    assert.equal(voice.stream.pending.length, 1)
    assert(!voice.ready)
    now = 700
    joining.resolve({ id: 'call' })
    await opening
    assert(!voice.ready)
    if (outcome === 'cancelled') await voice.end()
    if (outcome === 'failed') sending.reject(Error('closed'))
    else sending.resolve(true)
    await new Promise(setImmediate)
    assert.equal(voice.ready, outcome === 'sent')
    assert.equal(events.includes('Ready · speak now'), outcome === 'sent')
    if (outcome === 'failed') assert.equal(events.at(-1), 'Audio channel closed')
    await voice.end()
  }
})

test('A caller can interrupt a spoken Realtime result, and mute then ends that turn', async (t) => {
  const capture = audioDevices(t)
  t.mock.timers.enable({ apis: ['setInterval'] })
  for (const service of ['fish_realtime', 'gemini']) {
    const kinds = []
    const voice = new Conversation(async (op, data) => {
      if (op === 'voice_open') return { id: data.id }
      if (op === 'voice_input') kinds.push(data.kind)
      return true
    }, () => {}, capture)
    await voice.start({ voice: service })
    const speak = () => voice.node.port.onmessage({ data: new Int16Array([10]) })
    voice.workflowReceipt = { next: [] }
    speak()
    assert.deepEqual(kinds, service === 'gemini' ? [] : ['audio'])
    voice.workflowReceipt = null
    speak()
    await Promise.resolve()
    kinds.length = 0
    await voice.toggleMute()
    t.mock.timers.tick(20)
    assert.deepEqual(kinds, [service === 'gemini' ? 'end' : 'audio'])
    await voice.end()
  }
})

test('Gemini waits if playback starts while the first packet is in flight', async (t) => {
  const capture = audioDevices(t)
  const sending = deferred()
  const voice = new Conversation(async (op, data) => {
    if (op === 'voice_open') return { id: data.id }
    return sending.promise
  }, () => {}, capture)
  t.after(() => voice.end())
  await voice.start({ voice: 'gemini' })
  const frame = () => voice.node.port.onmessage({ data: new Int16Array([10]) })
  frame()
  voice.player.active = () => true
  sending.resolve(true)
  await new Promise(setImmediate)
  assert(!voice.ready)
  voice.player.active = () => false
  frame()
  await new Promise(setImmediate)
  assert(voice.ready)
})

test('Discarded microphone packets do not signal readiness', async (t) => {
  const capture = audioDevices(t)
  let queued = false
  const voice = new Conversation(async (op, data) => {
    if (op === 'voice_open') return { id: data.id }
    return queued
  }, () => {}, capture)
  t.after(() => voice.end())
  await voice.start({ voice: 'gemini' })
  for (queued of [false, true]) {
    voice.node.port.onmessage({ data: new Int16Array([10]) })
    await Promise.resolve()
    assert.equal(!!voice.ready, queued)
  }
})

test('A network that blocks WebRTC gets one new Duplex call over the socket', async (t) => {
  const capture = audioDevices(t)
  let peers = 0
  globalThis.RTCPeerConnection = class {
    constructor() { peers++ }
    addTrack() {}
    close() {}
    createDataChannel() { return { label: 'events', readyState: 'connecting', close() {} } }
    async createOffer() { return { sdp: 'offer' } }
    async setLocalDescription(v) {
      this.localDescription = { sdp: v.sdp + '\r\na=candidate:1' }
    }
    async setRemoteDescription() {
      this.connectionState = 'failed'
      this.onconnectionstatechange()
    }
  }
  const ops = []
  const states = []
  const voice = new Conversation(async (op, data) => {
    ops.push(op)
    if (op === 'voice_open') return { id: data.id }
    if (op === 'voice_offer') return { sdp: 'answer' }
    if (op === 'voice_stream') return { transport: 'socket' }
  }, (status) => states.push(status), capture)
  await voice.start({ voice: 'duplex', start_muted: true })
  assert(voice.ready && voice.open)
  assert.deepEqual(ops.slice(0, 5), ['voice_open', 'voice_offer', 'voice_close', 'voice_open', 'voice_stream'])
  assert(!states.some((status) => /disconnected/.test(status)))
  await voice.end()
  ops.length = 0
  await voice.start({ voice: 'duplex', start_muted: true })
  assert.deepEqual(ops.slice(0, 2), ['voice_open', 'voice_stream'])
  assert.equal(peers, 1)
  await voice.end()
})

test('pointer and named question receipts use fixed outcomes without repeating tool output', () => {
  const event = { type: 'tool', name: 'run_desktop_task', text: 'private fixture', ok: false }
  assert.match(voiceLine({ ...event, receipt: 'point_missing' }).text, /exact label/)
  assert.match(voiceLine({ ...event, receipt: 'ask_unavailable' }).text, /Connections/)
  const found = voiceLine({ ...event, receipt: 'located', ok: true })
  assert.equal(found.text, 'Control located. No input sent.')
})

test('a spoken playback-only interruption respects call identity and never toggles the microphone', () => {
  for (const provider of ['fish', 'duplex']) {
    const { voice, requests } = mutedSession()
    let stopped = 0
    if (provider === 'fish') voice.fish = { isSpeaking: true, interrupt() { stopped++ } }
    else voice.duplex = { stopSpeaking() { stopped++; return true } }
    voice.receive({ type: 'interrupt', playbackOnly: true, id: 'old' })
    assert.equal(stopped, 0)
    voice.receive({ type: 'interrupt', playbackOnly: true, id: 'call' })
    assert.equal(stopped, 1)
    assert(voice.open && voice.muted)
    assert.deepEqual(requests, [])
  }
})
