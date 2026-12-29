import { bytes64 } from './playout.js'

export function localSpeaker(synth, text, Utterance = globalThis.SpeechSynthesisUtterance) {
  const voice = synth?.getVoices().find(v => v.localService && /^en(-|$)/i.test(v.lang))
  if (!voice || !Utterance) return null
  const line = new Utterance(text.slice(0, 1200))
  line.voice = voice
  line.lang = voice.lang
  return line
}

// Each recording owns its resources, including a late microphone grant.
export async function capture(turn, device, finish, fail) {
  const stream = await navigator.mediaDevices.getUserMedia({
    audio: { channelCount: 1, ...(device ? { deviceId: { exact: device } } : {}) },
  })
  if (turn.cancelled) return stream.getTracks().forEach(track => track.stop())
  turn.stream = stream
  const track = stream.getAudioTracks()[0]
  if (!track || track.readyState === 'ended') throw Error('Microphone unavailable.')
  track.onended = fail
  const context = turn.context = new AudioContext()
  await Promise.all([context.audioWorklet.addModule('./input-worklet.js'), context.resume()])
  if (turn.cancelled) return
  const node = turn.node = new AudioWorkletNode(context, 'desktop-input', { numberOfOutputs: 0 })
  node.onprocessorerror = fail
  node.port.onmessage = ({ data }) => {
    if (turn.cancelled) return
    turn.samples.set(data, turn.length)
    turn.length += data.length
    if (turn.length >= turn.samples.length) finish()
  }
  turn.source = context.createMediaStreamSource(stream)
  turn.source.connect(node)
}

export function release(turn) {
  if (turn.cancelled) return
  turn.cancelled = true
  clearTimeout(turn.timer)
  turn.stream?.getTracks().forEach(track => track.stop())
  turn.source?.disconnect()
  turn.node?.port.close()
  turn.context?.close().catch(() => {})
}

export function localVoice({ send, ready, run, notify }) {
  const get = id => document.getElementById('local-' + id)
  const dialog = get('voice'), record = get('record'), text = get('transcript')
  const status = get('status'), submit = get('submit'), stop = get('silence')
  const synth = window.speechSynthesis
  let active, speaking
  function silence() {
    if (speaking) synth.cancel()
    speaking = null
    stop.hidden = true
  }
  function cancel() {
    if (active?.id) send('local_transcribe_cancel', { id: active.id }).catch(() => {})
    if (active) release(active)
    active = null
    if (dialog.open) dialog.close()
    text.value = ''
    silence()
  }
  function reset(message) {
    active = null
    record.disabled = text.disabled = false
    record.textContent = 'Record'
    status.textContent = message
    submit.disabled = !text.value.trim()
  }
  get('open').onclick = () => {
    const check = ready()
    if (check.error) return notify(check.error, true)
    silence()
    reset('Record up to 30 seconds. Review your words before sending.')
    get('destination').textContent = check.label
    synth?.getVoices()
    dialog.showModal()
  }
  dialog.oncancel = cancel
  dialog.onclose = () => { if (active && !dialog.open) cancel() }
  get('cancel').onclick = cancel
  stop.onclick = silence
  window.addEventListener('pagehide', cancel)
  document.addEventListener('visibilitychange', () => { if (document.hidden && active) cancel() })
  text.oninput = () => { submit.disabled = !text.value.trim() }
  record.onclick = async () => {
    if (active) return active.finish()
    const check = ready()
    if (check.error) return reset(check.error)
    const turn = active = { samples: new Int16Array(16000 * 30), length: 0 }
    const fail = (message = 'Microphone disconnected.') => {
      release(turn)
      if (active === turn) reset(message)
    }
    turn.finish = async () => {
      if (turn.cancelled || active !== turn) return
      release(turn)
      if (turn.length < 3200) return reset('Record a longer phrase.')
      record.disabled = true
      status.textContent = 'Transcribing on this Mac…'
      try {
        turn.id = crypto.randomUUID()
        const transcript = await send('local_transcribe', { id: turn.id, pcm: bytes64(turn.samples.subarray(0, turn.length)) })
        if (active !== turn) return
        if (!transcript.trim() || transcript.length > 4000) return reset('Try a shorter, clearer recording.')
        text.value = transcript.trim()
        reset('Review and edit the transcript before sending.')
        text.focus()
      } catch (error) {
        if (active === turn) reset(String(error))
      }
    }
    text.disabled = submit.disabled = true
    record.textContent = 'Finish recording'
    status.textContent = 'Waiting for microphone…'
    turn.timer = setTimeout(() => fail('Microphone did not start.'), 20000)
    try {
      await capture(turn, check.mic, turn.finish, () => fail())
      if (turn.cancelled) return
      clearTimeout(turn.timer)
      turn.timer = setTimeout(turn.finish, 30000)
      status.textContent = 'Listening on this Mac…'
    } catch { fail('Check microphone access and the selected input.') }
  }
  submit.onclick = () => {
    if (active || !text.value.trim()) return
    const check = ready()
    if (check.error) return reset(check.error)
    if (check.label !== get('destination').textContent) {
      get('destination').textContent = check.label
      return reset('Settings changed. Check where your request will go.')
    }
    const goal = text.value.trim()
    const aloud = get('aloud').checked
    cancel()
    run(goal, aloud)
  }
  function speak(value) {
    if (!value || dialog.open) return
    const line = localSpeaker(synth, value)
    const missing = () => notify('Spoken reply unavailable. Check your installed English voices.', true)
    if (!line) return missing()
    speaking = line
    stop.hidden = false
    line.onend = () => { if (speaking === line) { speaking = null; stop.hidden = true } }
    line.onerror = () => { if (speaking === line) { line.onend(); missing() } }
    synth.speak(line)
  }
  return { cancel, speak, silence }
}
