import { bytes64 } from './playout.js'

export function localSpeaker(synth, text, Utterance = globalThis.SpeechSynthesisUtterance) {
  const voice = synth?.getVoices().find(v => v.localService && /^en(-|$)/i.test(v.lang))
  if (!voice || !Utterance) return null
  const line = new Utterance(text.slice(0, 1200))
  line.voice = voice
  line.lang = voice.lang
  return line
}

// The input worklet sends 20 ms frames. Require sustained signal before
// counting a trailing pause, so initial silence never submits a request.
export function paused(turn, frame) {
  let power = 0
  for (const sample of frame) power += sample * sample
  if (power > 350 ** 2 * frame.length) {
    turn.voiced = (turn.voiced || 0) + 1
    turn.quiet = 0
  } else if (turn.voiced >= 12) return ++turn.quiet >= 65
  else turn.voiced = 0
  return false
}

export function simpleQuestion(text) {
  const command = text.replace(/\bfor\s+(?:the\s+)?visually\s+impaired\b/gi, 'for users')
  if (/(?:^|[^\w\s]\s*|[\r\n]\s*|\b(?:and|then|also|plus)\s+)point\s+(?:to|at)\b.*?\bvisually\b/is.test(command)) return false
  return /^(why|what|when|where|who|how) (is|are|was|were|do|does|did|can|many|much|long|far|old|often) [a-z][a-z ,'’-]{1,180}[?.]?$/i.test(text)
    && !/\b(i|you|me|my|we|our|us|your|password|code|secret|account|key|address|phone|email|pin|token|click|open|search|save|send|post|delete|run|write|copy|paste|close|install|buy|pay|call|screen|notes|files?|calendar|weather|news|and then)\b/i.test(text)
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
    else if (paused(turn, data)) finish(true)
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

export function finishDestination(state) {
  const token = state.finish
  if (!token || !(Date.now() < token.expires)) return
  if (state.mode !== 'drive' || !state.prefs.local_only || !state.prefs.screen || state.prefs.vessel !== 'local')
    return
  return { finish: token.id, label: 'This window only · last: ' + token.label }
}

export function localVoice({ send, ready, run, notify, queued }) {
  const get = id => document.getElementById('local-' + id)
  const dialog = get('voice'), record = get('record'), text = get('transcript')
  const status = get('status'), submit = get('submit'), stop = get('silence')
  const synth = window.speechSynthesis
  const auto = get('auto'), follow = get('follow'), hold = get('hold')
  let active, speaking, pending, previous, destination, watch, stopOnly, finish
  function usesReceipt() {
    const goal = text.value.trim()
    return finish && (!goal || /^(did that work|what changed)[?.!]*$/i.test(goal) ||
      (/^now,?\s+click\b/i.test(goal) && /\bdone\s+when\b/i.test(goal)))
  }
  function destinationLabel(check) {
    return finish && !usesReceipt() ? check.ordinary : check.label
  }
  function review() {
    clearTimeout(pending)
    pending = null
    hold.hidden = true
    submit.textContent = follow.checked ? 'Ask follow-up' : 'Run reviewed command'
    status.textContent = 'Review and edit the transcript before sending.'
  }
  function forget() {
    previous = null
    follow.checked = false
    get('topic').textContent = ''
    auto.checked = false
    cancel()
  }
  function remember(question, answer, settings) {
    previous = { question, answer: answer.slice(0, 1200), settings, until: Date.now() + 300000 }
  }
  function valid(check) {
    return previous && previous.settings === check.settings && Date.now() < previous.until
  }
  function silence() {
    const current = speaking
    speaking = null
    if (current) synth.cancel()
    stop.hidden = true
  }
  function cancel() {
    review()
    if (active?.id) send('local_transcribe_cancel', { id: active.id }).catch(() => {})
    if (active) release(active)
    active = null
    watch = finish = undefined
    if (dialog.open) dialog.close()
    text.value = ''
    auto.checked = false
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
    destination = check.settings
    watch = check.watch
    stopOnly = !!watch?.pending
    get('route-stop').hidden = !watch?.route
    finish = check.finish
    auto.disabled = !!watch || !!finish
    if (watch || finish) auto.checked = false
    if (finish) previous = null
    if (!valid(check)) previous = null
    get('context').hidden = !!watch || !previous
    get('topic').textContent = previous ? 'Include the previous exchange for an answer only: ' + previous.question.slice(0, 100) : ''
    follow.checked = false
    review()
    reset('Choose Record to begin, or type a command below.')
    get('destination').textContent = check.label
    synth?.getVoices()
    dialog.showModal()
  }
  dialog.oncancel = cancel
  dialog.onclose = () => { if (active && !dialog.open) cancel() }
  get('cancel').onclick = cancel
  get('route-stop').onclick = () => {
    if (!watch?.route) return
    const { id, revision, settings } = watch
    cancel()
    return send('local_voice_route', { id, revision, settings, goal: 'Stop' })
      .catch(error => notify(String(error), true))
  }
  stop.onclick = silence
  window.addEventListener('pagehide', cancel)
  document.addEventListener('visibilitychange', () => { if (document.hidden && (active || pending)) cancel() })
  window.addEventListener('blur', () => { if (pending) review() })
  hold.onclick = review
  auto.onchange = follow.onchange = review
  text.oninput = () => {
    review()
    if (finish) get('destination').textContent = destinationLabel(ready())
    submit.disabled = !text.value.trim()
  }
  record.onclick = async () => {
    if (active) return active.finish()
    review()
    const automatic = !watch && !finish && auto.checked, include = !watch && !finish && follow.checked
    const check = ready()
    if (check.error) return reset(check.error)
    if (check.finish !== finish) return reset('Window receipt changed. Close and reopen Local Voice.')
    if (check.watch !== watch) return reset('Watch changed. Close and reopen Local Voice.')
    if (check.settings !== destination) return reset('Settings changed. Close and reopen Local Voice.')
    const turn = active = { samples: new Int16Array(16000 * 30), length: 0 }
    const fail = (message = 'Microphone disconnected.') => {
      release(turn)
      if (active === turn) reset(message)
    }
    turn.finish = async (afterPause = false) => {
      if (turn.cancelled || active !== turn) return
      release(turn)
      if (turn.length < 3200) return reset('Record a longer phrase.')
      record.disabled = true
      status.textContent = 'Transcribing on this Mac…'
      try {
        turn.id = crypto.randomUUID()
        const transcript = await send('local_transcribe', {
          id: turn.id, pcm: bytes64(turn.samples.subarray(0, turn.length)),
          follow_up: include && follow.checked && valid(check),
        })
        if (active !== turn) return
        if (!transcript.trim() || transcript.length > 4000) return reset('Try a shorter, clearer recording.')
        text.value = transcript.trim()
        if (finish) get('destination').textContent = destinationLabel(check)
        reset('Review and edit the transcript before sending.')
        text.focus()
        if (afterPause && automatic && auto.checked && include === follow.checked &&
            simpleQuestion(text.value) && !document.hidden && document.hasFocus()) {
          const question = text.value
          status.textContent = 'Sending as a question in 3 seconds. Edit or keep for review to stop.'
          hold.hidden = false
          submit.textContent = 'Send question now'
          pending = setTimeout(() => {
            if (!document.hidden && document.hasFocus() && dialog.open && question === text.value && auto.checked) submitTurn(true)
            else review()
          }, 3000)
        }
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
  submit.onclick = () => submitTurn(!!pending)
  function submitTurn(automatic) {
    review()
    if (active || !text.value.trim()) return
    const check = ready()
    if (check.error) return reset(check.error)
    if (check.finish !== finish) return reset('Window receipt changed. Close and reopen Local Voice.')
    const goal = text.value.trim()
    // Never rebind a reviewed transcript. Send the captured revision for Rust to verify.
    const stop = watch && /^(?:stop|stop watching|stop the watch)[.!?]*$/i.test(goal)
    const sameTicket = stop && check.watch?.id === watch.id && watch.retired?.has(watch.revision) &&
      check.watch.retired === watch.retired && /^[0-9]+-[0-9]+$/.test(watch.revision) &&
      watch.revision.split('-')[0] === check.watch.revision.split('-')[0]
    if ((check.watch !== watch && !sameTicket) || ((stopOnly || watch?.pending) && !stop))
      return reset('Watch changed. Close and reopen Local Voice.')
    if (check.settings !== destination) return reset('Settings changed. Close and reopen Local Voice.')
    if (follow.checked && !valid(check)) return reset('Follow-up expired. Close and reopen Local Voice.')
    if (!stop && destinationLabel(check) !== get('destination').textContent) {
      get('destination').textContent = destinationLabel(check)
      return reset('Settings changed. Check where your request will go.')
    }
    const aloud = get('aloud').checked
    if (watch) {
      const original = watch
      const { id, revision } = original
      const settings = destination
      const current = () => {
        const check = ready()
        return check.watch === original && original.id === id && original.revision === revision && check.settings === settings
      }
      cancel()
      return send(original.route ? 'local_voice_route' : 'local_voice_watch', { id, revision, settings, goal }).then(result => {
        if (!current()) return
        if (result.queued) queued(original, result.areaChanged ? 'area' : 'state')
        notify(result.answer)
        if (aloud) speak(result.answer)
      }, error => { if (current()) notify(String(error), true) })
    }
    if (finish && (automatic || follow.checked || auto.checked)) return reset('Review this window command manually.')
    const options = {
      ...(usesReceipt() ? { finish } : {}),
      automatic, settings: destination, question: automatic || follow.checked,
      previous: follow.checked ? JSON.stringify([previous.question, previous.answer]) : '',
    }
    previous = null
    cancel()
    run(goal, aloud, options)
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
  return { cancel, speak, silence, remember, forget, endWatch(id) { if (watch && watch.id === id) cancel() } }
}
