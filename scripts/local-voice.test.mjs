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
  globalThis.document = { getElementById: id => field(id.slice(6)), addEventListener() {} }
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
