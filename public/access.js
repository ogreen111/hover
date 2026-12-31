// A working physical-input listener is required even after a grant. Keep
// unrelated errors out of setup and never submit work from a settings update.
export function desktopAccess(permissions = {}) {
  const missing = []
  if (!permissions.accessibility) missing.push(['accessibility', 'Accessibility'])
  if (!permissions.monitor && !permissions.monitor_allowed) missing.push(['monitor', 'Input Monitoring'])
  const reconnecting = !permissions.monitor && !!permissions.monitor_allowed
  return { missing, reconnecting, ready: !missing.length && !reconnecting }
}

const CAPTURE_UNAVAILABLE = 'Screen capture unavailable. Check Screen Recording permission.'

export function accessPrompt(state, issue = '', setup = false) {
  const p = state.permissions || {}
  // Keep the text-only alternative visible in the compact bar. An empty
  // Accessibility scan is not evidence that Input Monitoring is missing.
  if (!setup && ((issue === CAPTURE_UNAVAILABLE && !state.prefs.pixels && p.accessibility) ||
      /^Accessibility (?:returned an incomplete scan|could not read this window|found no visible text)/.test(issue)))
    return { steps: [], label: '', hint: '' }
  const desktop =
    setup ||
    /screen access|screen context|active window|accessibility|input monitor|desktop (access|control|setup)/i.test(
      issue,
    )
  const access = desktopAccess(p)
  const enable = desktop && !state.prefs.screen
  const focus = /^Check (Accessibility|Input Monitoring|Screen Recording) in Desktop setup\.$/.exec(issue)?.[1]
  const steps =
    !desktop || (!setup && focus === 'Screen Recording')
      ? []
      : setup || !focus
        ? access.missing
        : access.missing.filter(([, label]) => label === focus)
  if (/Screen Recording|Screen capture/i.test(issue) && !p.capture)
    steps.push(['capture', 'Screen Recording'])
  if (/microphone|audio input|NotAllowedError/i.test(issue) && !p.microphone)
    steps.push(['microphone', 'Microphone'])
  if (enable)
    return {
      enable,
      steps: [],
      label: 'Screen off',
      hint: 'Share the active window’s title, labels and text with your model. Images stay off.',
    }
  if (steps.length) {
    const reveal = !!state.can_reveal && steps.some(([key]) => ['accessibility', 'monitor'].includes(key))
    const mac = state.supports?.platform === 'macos' || !!state.can_reveal
    return {
      steps,
      reveal,
      label: 'Check ' + steps[0][1],
      hint: reveal
        ? 'Turn Hover on. Already on? Remove it, then add this copy.'
        : steps[0][0] === 'capture' && mac
          ? // macOS reports this grant only to a newly started process.
            'Turn Hover on in System Settings, then quit and reopen it.'
          : 'Allow access in system settings. Hover will check again automatically.',
    }
  }
  if (desktop && access.reconnecting && (setup || !focus || focus === 'Input Monitoring'))
    return {
      steps,
      restart: true,
      label: 'Reconnecting input',
      hint: 'Access is on, but the input listener is offline. Restart Hover, or remove and re-add Hover in Input Monitoring.',
    }
  return { steps, label: '', hint: 'Desktop control is ready.' }
}

const LOCAL_CHECKED =
  /(?: Checked [A-Za-z0-9 ._+&-]{1,80}(?: \((?:Window title|Control label or context|Screen text|Combined window text|Browser Guard), [a-z -]{1,60}\))?| \((?:Window title|Control label or context|Screen text|Combined window text|Browser Guard), [a-z -]{1,60}\))\.$/

const SAFETY_STOP_MESSAGES = new Set([
  'Screen reading stopped before model access. A local check flagged possible untrusted instructions.',
  'A control label or its context suggested skipping a safety check. The model was not asked. Check visible permission controls.',
  'Screen reading stopped before model access because of a recent Browser Guard alert.',
  'Input sent. Untrusted instructions stopped verification. Check the result before repeating anything.',
  'The model flagged untrusted instructions. No input sent for this step.',
  'Untrusted instructions detected. See the blocked step in Activity before continuing.',
  'Untrusted instructions detected',
  'I stopped before sharing an untrusted screen or taking another action.',
])

function normalizeKnownMessage(message) {
  if (typeof message !== 'string') return ''
  const stripped = message.replace(LOCAL_CHECKED, '')
  return SAFETY_STOP_MESSAGES.has(stripped) ? stripped : message
}

export function safetyStopMessage(message) {
  return SAFETY_STOP_MESSAGES.has(normalizeKnownMessage(message))
}

// Match only known stop reasons. Never render an instruction, URL or
// action supplied by a page or provider as part of Hover's own help.
export function desktopHint(message) {
  switch (normalizeKnownMessage(message)) {
    case 'A different app is covering this control':
    case 'Another window of this app is in front':
    case 'Move the floating controls away from the target':
    case 'Couldn’t verify that the target window would receive input. No input sent.':
      return 'Bring the target window forward. Move any overlapping panels, including Hover, away from the control.'
    case 'The target moved or the screen changed. I discarded the action.':
    case 'Target window changed. Start a new task.':
    case 'Screen changed. Discarded the action.':
    case 'Front window changed during capture':
    case 'The source window changed. No destination opened.':
    case 'Focus changed. I stopped before working in a different window.':
      return 'Keep the intended window in front and wait for it to finish loading. Check what changed before trying again.'
    case 'Input sent once. I couldn’t confirm a change and won’t repeat it.':
    case 'Input sent once. No stable change verified.':
    case 'Action sent once. Check its result.':
    case 'Input sent. Focus changed, so verification stopped.':
      return 'The action may have worked. Check the destination for changes before sending anything again.'
    case 'Stopped or paused':
      return 'Mouse or keyboard input interrupted this step. Check what changed, then leave the mouse and keyboard alone while Hover works.'
    case 'Several controls match. Name the row or section.':
    case 'Missing or ambiguous control':
    case 'Missing or ambiguous control. Several controls share that label. Specify the row, such as ‘click Open in the Budget row’.':
      return 'Name the row, section or window with the control, exactly as it appears on screen.'
    case CAPTURE_UNAVAILABLE:
      return 'Accessibility returned no controls, so Hover tried to read text from a local image. On Mac, type “Read screen via Accessibility” to skip image capture.'
    case 'Input monitor unavailable':
    case 'Desktop control is reconnecting. Restart Hover if the input monitor stays offline.':
      return 'Open Desktop setup. Check Accessibility and Input Monitoring. If both are on, fully quit and reopen Hover.'
    case 'Screen reading stopped before model access. A local check flagged possible untrusted instructions.':
      return 'Open Activity to check the app and category. Wrong app on Mac? Type “Pick window via Accessibility”. Keep safety checks on.'
    case 'A control label or its context suggested skipping a safety check. The model was not asked. Check visible permission controls.':
      return 'A visible permission control or assistant panel matched a safety rule. Hide the assistant sidebar or switch windows, and keep safety checks on.'
    case 'Screen reading stopped before model access because of a recent Browser Guard alert.':
      return 'Browser Guard recently flagged this tab. Review the page yourself and keep safety checks on.'
    case 'Input sent. Untrusted instructions stopped verification. Check the result before repeating anything.':
      return 'The action may have worked. A new tab or window can expose different content. See the blocked step in Activity.'
    case 'The model flagged untrusted instructions. No input sent for this step.':
      return 'The model flagged the screen without identifying a specific phrase. Check the page and keep safety checks on.'
    case 'Untrusted instructions detected. See the blocked step in Activity before continuing.':
    case 'Untrusted instructions detected':
    case 'I stopped before sharing an untrusted screen or taking another action.':
      return 'Check the blocked step in Activity for the source and type of instruction. Review the page yourself and keep safety checks on.'
    case 'Approval timed out':
    case 'Approval expired. Repeat the task.':
      return 'Review a fresh request. The 45 seconds include time spent paused before input.'
    case 'Voice setup timed out':
      return 'Check your internet connection, API key, and Check Hover > Test mic before starting voice again.'
    default:
      return ''
  }
}
