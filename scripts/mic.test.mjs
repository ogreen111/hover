import test from 'node:test'
import assert from 'node:assert/strict'
import { micError, savedMicMissing } from '../public/audio.js'
import { accessPrompt } from '../public/access.js'

const failure = (name, message) => Object.assign(Error(message), { name })
// What each engine actually says. None of these mention a microphone.
const webkitDenied = failure('NotAllowedError', 'The request is not allowed by the user agent or the platform in the current context, possibly because the user denied permission.')
const chromiumDenied = failure('NotAllowedError', 'Permission denied')

test('A denied microphone is explained in words that lead to the settings button', () => {
  const state = {
    prefs: { screen: true },
    mode: 'drive',
    permissions: { accessibility: true, monitor: true, monitor_allowed: true, capture: true, microphone: false },
  }
  for (const raw of [webkitDenied, chromiumDenied]) {
    const shown = micError(raw)
    assert.match(shown.message, /Allow Microphone in system settings/)
    assert.equal(shown.cause, raw)
    assert.equal(accessPrompt(state, shown.message).label, 'Check Microphone')
  }
})

test('A missing or busy microphone gets its own plain message and other errors pass through', () => {
  assert.match(micError(failure('NotFoundError', 'Requested device not found')).message, /No microphone was found/)
  assert.match(micError(failure('NotReadableError', 'Could not start audio source')).message, /in use by another app/)
  const other = Error('The call ended')
  assert.equal(micError(other), other)
})

test('Only a missing device triggers the fall back to the default microphone', () => {
  const constraint = failure('OverconstrainedError', '')
  assert.ok(!savedMicMissing(constraint))
  constraint.constraint = 'echoCancellation'
  assert.ok(!savedMicMissing(constraint))
  constraint.constraint = 'deviceId'
  assert.ok(savedMicMissing(constraint))
  assert.ok(savedMicMissing(failure('NotFoundError', '')))
  assert.ok(!savedMicMissing(webkitDenied))
  assert.ok(!savedMicMissing(failure('NotReadableError', '')))
})

import { MicCheck } from '../public/mic-check.js'

function localInput(sample = 0) {
  const track = new EventTarget()
  track.stops = 0
  track.stop = () => track.stops++
  const stream = { getAudioTracks: () => [track], getTracks: () => [track] }
  const context = {
    async resume() {},
    async close() { this.closed = true },
    createMediaStreamSource(actual) {
      assert.equal(actual, stream)
      return { connect() {}, disconnect() {} }
    },
    sampleRate: 48000,
    createAnalyser() {
      return { frequencyBinCount: 512, disconnect() {}, getFloatTimeDomainData(buf) { buf.fill(sample) } }
    },
  }
  return { track, stream, context }
}

test('The local mic test meters only the selected device and stops after eight seconds', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'setInterval'] })
  for (const sample of [0, 0.0625]) {
    const { stream, context, track } = localInput(sample)
    const events = []
    const test = new MicCheck((e) => events.push(e), async (request) => {
      assert.deepEqual(request.deviceId, { exact: 'selected' })
      return stream
    }, () => context)
    await test.start('selected')
    assert.equal(events.at(-1).level, sample * 10)
    t.mock.timers.tick(8000)
    assert.equal(track.stops, 1)
    assert(context.closed && !events.at(-1).active)
    assert.match(events.at(-1).message, sample ? /Sound detected/ : /No sound/)
    test.stop()
    assert.equal(track.stops, 1)
  }
})

test('Late permissions, unplugging, and an old track ending cannot affect a new mic check', async () => {
  const a = localInput(), b = localInput()
  const pending = Promise.withResolvers()
  const test = new MicCheck(() => {}, (req) => req.deviceId ? pending.promise : b.stream, () => b.context)
  const first = test.start('selected')
  test.stop()
  await test.start('')
  pending.resolve(a.stream)
  await first
  a.track.dispatchEvent(new Event('ended'))
  assert.equal(a.track.stops, 1)
  assert.equal(b.track.stops, 0)
  b.track.dispatchEvent(new Event('ended'))
  assert.equal(b.track.stops, 1)
  assert(b.context.closed)
})

test('A missing saved mic is never silently replaced in the device test', async () => {
  for (const name of ['NotFoundError', 'NotAllowedError']) {
    let attempt = 0
    let result
    const check = new MicCheck((e) => { result = e }, async () => {
      attempt++
      throw failure(name, 'private device details')
    })
    await check.start('mic')
    assert.equal(attempt, 1)
    assert(!result.active && !result.message.includes('private'))
    assert.equal(result.permission, name === 'NotAllowedError')
  }
})

test('A very quiet microphone signal suggests Direct input instead of claiming total silence', async (t) => {
  t.mock.timers.enable({ apis: ['setTimeout', 'setInterval'] })
  const { stream, context } = localInput(0.002)
  const events = []
  const check = new MicCheck((e) => events.push(e), async () => stream, () => context)
  await check.start('')
  t.mock.timers.tick(8000)
  assert.match(events.at(-1).message, /Very quiet input.*Direct input/)
})
