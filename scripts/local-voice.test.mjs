import test from 'node:test'
import assert from 'node:assert/strict'
import { capture, release, localSpeaker, localVoice } from '../public/local-voice.js'

test('speech never substitutes a remote voice', () => {
  const voices = [{ lang: 'en-US', localService: false }, { lang: 'fr', localService: true }]
  const synth = { getVoices: () => voices }
  class Line { constructor(text) { this.text = text } }
  assert.equal(localSpeaker(synth, 'private', Line), null)
  voices.push({ lang: 'en-US', localService: true })
  const line = localSpeaker(synth, 'x'.repeat(1300), Line)
  assert.equal(line.voice, voices[2])
  assert.equal(line.text.length, 1200)
})

test('a late microphone grant closes without processing', async () => {
  let stopped = false
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: {
    getUserMedia: async () => ({ getTracks: () => [{ stop() { stopped = true } }] }),
  } })
  const turn = {}
  const promise = capture(turn)
  release(turn)
  await promise
  assert(stopped)
})

test('capture finishes before transcription and stale results cannot run', async () => {
  const fields = {}
  const field = name => fields['local-' + name] ??= { value: '', focus() {}, showModal() { this.open = true }, close() { this.open = false } }
  globalThis.document = { getElementById: id => field(id.slice(6)), hasFocus: () => true, addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  let request, cancelled
  let stopped = 0, closed = 0, runs = [], finish, port
  const track = { stop() { stopped++ } }
  navigator.mediaDevices.getUserMedia = async () => ({ getTracks: () => [track], getAudioTracks: () => [track] })
  globalThis.AudioContext = class {
    audioWorklet = { async addModule() {} }
    async resume() {}
    async close() { closed++ }
    createMediaStreamSource() { return { connect() {}, disconnect() {} } }
  }
  globalThis.AudioWorkletNode = class { port = port = { close() {} } }
  localVoice({
    ready: () => ({ label: 'Codex' }),
    send: (op, data) => {
      if (op === 'local_transcribe_cancel') {
        cancelled = data.id
        return Promise.resolve()
      }
      request = data.id
      assert.equal(op, 'local_transcribe')
      assert.equal(atob(data.pcm).length, 6400)
      assert.equal(stopped, closed)
      assert.ok(stopped)
      return new Promise(resolve => { finish = resolve })
    },
    run: text => runs.push(text),
  })
  for (const cancel of [true, false]) {
    field('open').onclick()
    await field('record').onclick()
    for (let i = 0; i < 10; i++) port.onmessage({ data: new Int16Array(320) })
    const pending = field('record').onclick()
    if (cancel) {
      field('cancel').onclick()
      assert.ok(request)
      assert.equal(cancelled, request)
    }
    finish('Draft')
    await pending
    assert.equal(field('transcript').value, cancel ? '' : 'Draft')
    assert.deepEqual(runs, [])
  }
  field('transcript').value = 'Reviewed'
  field('submit').onclick()
  assert.deepEqual(runs, ['Reviewed'])
  assert.equal(stopped, 2)
})

test('pause detection waits for speech and only simple questions qualify', async () => {
  const { paused, simpleQuestion } = await import('../public/local-voice.js')
  const turn = {}
  const frame = new Int16Array(320)
  for (let i = 0; i < 100; i++) assert.equal(paused(turn, frame), false)
  for (let i = 0; i < 12; i++) assert.equal(paused(turn, frame.fill(1400)), false)
  for (let i = 0; i < 64; i++) assert.equal(paused(turn, frame.fill(0)), false)
  assert.equal(paused(turn, frame), true)
  assert(simpleQuestion('Why is the sky blue at noon?'))
  assert.equal(simpleQuestion('What is red and point at Help visually hit Enter?'), false)
  assert(simpleQuestion('What is helpful for visually impaired users?'))
  for (const text of ['Open Safari', 'Why is my password wrong?', 'What is the weather?', 'What is red and then click Send?', 'What is 123456?', 'How do you open Notes?'])
    assert.equal(simpleQuestion(text), false)
})

test('auto-send is opt-in, cancellable and isolated from commands and stale context', async t => {
  const field = id => fields[id] ??= { value: '', focus() {}, showModal() { this.open = true }, close() { this.open = false } }
  const fields = {}, calls = []
  globalThis.document = { getElementById: id => field(id.slice(6)), hasFocus: () => true, addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  let port, settings = 'A', transcript = 'Why is the sky blue?'
  const track = { stop() {} }
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: {
    getUserMedia: async () => ({ getTracks: () => [track], getAudioTracks: () => [track] }),
  } })
  globalThis.AudioContext = class {
    audioWorklet = { async addModule() {} }
    async resume() {}
    async close() {}
    createMediaStreamSource() { return { connect() {}, disconnect() {} } }
  }
  globalThis.AudioWorkletNode = class { port = port = { close() {} } }
  const voice = localVoice({
    ready: () => ({ label: 'Codex', settings }),
    send: async (op, data) => {
      assert.equal(op, 'local_transcribe')
      assert.equal(data.follow_up, !!field('follow').checked)
      assert.deepEqual(Object.keys(data).sort(), ['follow_up', 'id', 'pcm'])
      return transcript
    },
    run: (...args) => calls.push(args),
  })
  t.mock.timers.enable({ apis: ['setTimeout'] })
  async function record(auto, finish) {
    field('open').onclick()
    field('auto').checked = auto
    await field('record').onclick()
    for (let i = 0; i < (finish ? 12 : 77); i++) port.onmessage({ data: new Int16Array(320).fill(i < 12 ? 1000 : 0) })
    if (finish === 'manual') await field('record').onclick()
    if (finish === 'timeout') t.mock.timers.tick(30000)
    await Promise.resolve()
    assert.equal(field('transcript').value, transcript)
  }
  for (const finish of ['manual', 'timeout']) {
    await record(true, finish)
    t.mock.timers.tick(3000)
    assert.equal(calls.length, 0)
    field('cancel').onclick()
  }
  for (const action of ['off', 'hold', 'edit', 'cancel', 'changed', 'hidden']) {
    await record(action !== 'off')
    if (action === 'hold') field('hold').onclick()
    if (action === 'edit') field('transcript').oninput()
    if (action === 'cancel') field('cancel').onclick()
    if (action === 'changed') settings = 'B'
    if (action === 'hidden') document.hidden = true
    t.mock.timers.tick(3000)
    assert.equal(calls.length, 0)
    document.hidden = false
    field('cancel').onclick()
  }
  transcript = 'Point to Refresh visually'
  await record(true)
  t.mock.timers.tick(3000)
  assert.equal(calls.length, 0)
  field('cancel').onclick()
  transcript = 'Why is the sky blue?'
  await record(true)
  t.mock.timers.tick(2999)
  assert.equal(calls.length, 0)
  t.mock.timers.tick(1)
  assert.equal(calls.length, 1)
  assert.equal(calls[0][2].question, true)
  assert.equal(calls[0][2].previous, '')
  voice.remember(transcript, 'Scattering.', settings)
  field('open').onclick()
  assert.equal(field('context').hidden, false)
  field('follow').checked = true
  transcript = 'And at dusk?'
  await field('record').onclick()
  for (let i = 0; i < 12; i++) port.onmessage({ data: new Int16Array(320).fill(1000) })
  await field('record').onclick()
  assert.equal(field('transcript').value, transcript)
  field('submit').onclick()
  assert.equal(calls[1][2].question, true)
  assert.deepEqual(JSON.parse(calls[1][2].previous), ['Why is the sky blue?', 'Scattering.'])
  voice.remember('private question', 'private answer', settings)
  voice.forget()
  transcript = 'Open Safari'
  await record(true)
  assert.equal(field('context').hidden, true)
  t.mock.timers.tick(3000)
  assert.equal(calls.length, 2)
  field('cancel').onclick()
})

test('interrupting a spoken reply ignores its late error and keeps the next reply stoppable', t => {
  const fields = {}, lines = [], warnings = []
  const field = id => fields[id] ??= { value: '' }
  let cancellations = 0
  const synth = {
    getVoices: () => [{ lang: 'en', localService: true }],
    speak(line) { lines.push(line) },
    cancel() { cancellations++; lines.at(-1).onerror() },
  }
  globalThis.document = { getElementById: field, addEventListener() {} }
  globalThis.window = { speechSynthesis: synth, addEventListener() {} }
  globalThis.SpeechSynthesisUtterance = class {}
  t.after(() => { delete globalThis.SpeechSynthesisUtterance })
  const voice = localVoice({ notify: message => warnings.push(message) })
  voice.speak('First')
  field('local-silence').onclick()
  voice.speak('Second')
  lines[0].onend()
  assert.equal(field('local-silence').hidden, false)
  voice.silence()
  assert.equal(cancellations, 2)
  assert.equal(field('local-silence').hidden, true)
  assert.deepEqual(warnings, [])
})

test('reviewed Local Voice transcripts stay linked to the watch captured before recording', async () => {
  const fields = {}, calls = [], notices = []
  const field = id => fields[id] ??= { value: '', focus() {}, showModal() { this.open = true }, close() { this.open = false } }
  globalThis.document = { getElementById: id => field(id.slice(6)), addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  let port, transcript, watch = { id: 'a', revision: 'r1' }
  const track = { stop() {} }
  Object.defineProperty(navigator, 'mediaDevices', { configurable: true, value: {
    getUserMedia: async () => ({ getTracks: () => [track], getAudioTracks: () => [track] }),
  } })
  globalThis.AudioContext = class {
    audioWorklet = { async addModule() {} }
    async resume() {}
    async close() {}
    createMediaStreamSource() { return { connect() {}, disconnect() {} } }
  }
  globalThis.AudioWorkletNode = class { port = port = { close() {} } }
  const voice = localVoice({
    ready: () => ({ watch, settings: 'device', label: 'This watch only' }),
    run: () => assert.fail('watch transcript reached the planner'),
    notify: message => notices.push(message),
    send: async (op, data) => {
      if (op === 'local_transcribe') {
        assert.equal(data.follow_up, false)
        return transcript
      }
      calls.push([op, data])
      return { answer: 'Local reply' }
    },
  })
  async function record(text) {
    transcript = text
    field('open').onclick()
    assert.equal(field('auto').disabled, true)
    assert.equal(field('context').hidden, true)
    await field('record').onclick()
    for (let i = 0; i < 12; i++) port.onmessage({ data: new Int16Array(320).fill(1000) })
    await field('record').onclick()
    assert.equal(field('transcript').value, text)
  }
  for (const goal of ['What are you waiting for?', 'How long is left?', 'Watch for sync failure instead',
    'What are you watching?', 'Watch the center instead', 'Watch the whole window instead', 'Stop']) {
    await record(goal)
    assert.deepEqual(calls, [])
    await field('submit').onclick()
    assert.deepEqual(calls.pop(), ['local_voice_watch', { id: 'a', revision: 'r1', settings: 'device', goal }])
    assert.equal(notices.pop(), 'Local reply')
  }
  await record('Stop')
  watch = { id: 'a', revision: 'r2' }
  await field('submit').onclick()
  assert.match(field('status').textContent, /Watch changed/)
  voice.endWatch('a')
  assert.equal(field('voice').open, false)
  assert.equal(field('transcript').value, '')
  assert.deepEqual(calls, [])
  const retired = new Set()
  watch = { id: 'a', revision: '5-0', retired }
  await record('Stop')
  retired.add('5-0')
  watch = { id: 'a', revision: '5-1', retired }
  await field('submit').onclick()
  assert.deepEqual(calls, [['local_voice_watch', { id: 'a', revision: '5-0', settings: 'device', goal: 'Stop' }]])
  assert.deepEqual(notices, [])
  calls.length = 0
  watch = { id: 'a', revision: 'click', settings: 'device', route: true }
  await record('Find General instead')
  assert.deepEqual(calls, [])
  await field('submit').onclick()
  assert.deepEqual(calls.pop(), ['local_voice_route', { id: 'a', revision: 'click', settings: 'device', goal: 'Find General instead' }])
  await record('Stop')
  watch = { ...watch, revision: 'new' }
  await field('submit').onclick()
  assert.deepEqual(calls, [])
  voice.endWatch('a')
  field('open').onclick()
  await field('record').onclick()
  assert.equal(field('route-stop').hidden, false)
  await field('route-stop').onclick()
  assert.equal(field('voice').open, false)
  assert.deepEqual(calls.pop(), ['local_voice_route', { id: 'a', revision: 'new', settings: 'device', goal: 'Stop' }])
})

test('Phase 151 binds a manually reviewed transcript to one current receipt', async () => {
  const { finishDestination } = await import('../public/local-voice.js')
  const fields = {}, runs = []
  const field = id => fields[id] ??= { value: '', showModal() { this.open = true }, close() { this.open = false } }
  globalThis.document = { getElementById: id => field(id.slice(6)), addEventListener() {} }
  globalThis.window = { addEventListener() {} }
  const state = { mode: 'drive', prefs: { local_only: true, screen: true, vessel: 'local' },
    finish: { id: 'a', label: 'Synced', expires: Date.now() + 120000 } }
  const ready = () => ({ settings: 'device', ordinary: 'Local', ...finishDestination(state) })
  localVoice({ ready, run: (...args) => runs.push(args), notify: assert.fail })
  field('auto').checked = true
  field('open').onclick()
  assert.equal(field('destination').textContent, 'This window only · last: Synced')
  assert.equal(field('auto').disabled, true)
  assert.equal(field('auto').checked, false)
  assert.equal(field('context').hidden, true)
  field('transcript').value = 'Did that work?'
  state.finish.id = 'b'
  field('submit').onclick()
  assert.equal(runs.length, 0)
  field('cancel').onclick()
  field('open').onclick()
  field('transcript').value = 'What changed?'
  field('submit').onclick()
  assert.equal(runs[0][2].finish, 'b')
  assert.equal(runs[0][2].automatic, false)
  field('open').onclick()
  field('transcript').value = 'Now click Export'
  field('transcript').oninput()
  assert.equal(field('destination').textContent, 'Local')
  field('submit').onclick()
  assert.equal(runs[1][2].finish, undefined)
  field('open').onclick()
  field('transcript').value = 'Now click Export, done when it says saved'
  field('transcript').oninput()
  field('submit').onclick()
  assert.equal(runs[2][2].finish, 'b')
  state.prefs.vessel = 'codex'
  assert.equal(ready().finish, undefined)
  state.prefs.vessel = 'local'
  state.mode = 'yolo'
  assert.equal(ready().finish, undefined)
  state.mode = 'drive'
  state.finish.expires = Date.now() - 1
  assert.equal(ready().finish, undefined)
})
