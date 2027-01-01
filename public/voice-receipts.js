// Model text cannot supply a receipt, an icon or a displayed action name.
const outcomes = {
  saved: 'Saved to Memory',
  searched: 'Searched Memory',
  opened: 'Panel opened',
  studio: 'Studio updated',
  generated: 'Image ready. Studio import unconfirmed.',
  unconfirmed: 'Action sent. Result unconfirmed.',
  preview: 'Preview only. No input sent.',
  checked: 'Desktop steps checked',
  inspected: 'Screen inspected',
  located: 'Control located. No input sent.',
  find_incomplete: 'Find incomplete. Two controls matched. No input sent.',
  research: 'Firecrawl sources ready',
  indexed: 'Firecrawl search only · Reviews unconfirmed',
  blocked: 'Store unavailable',
}
const findNotes = {
  find_first_ambiguous: 'Two controls matched. No input sent. The second app was not checked. Show one match, then name both targets and apps in a new Find request.',
  find_second_ambiguous: 'Two controls matched. No input sent. The first location was not rechecked. Show one match and repeat Find for the second app only. For both locations, name both targets and apps again.',
}
const names = {
  save_memory: 'Save to Memory',
  recall_memory: 'Search Memory',
  inspect_screen: 'Read screen',
  run_desktop_task: 'Desktop task',
  research_with_firecrawl: 'Research',
  control_app_ui: 'Open panel',
  control_studio: 'Studio change',
  generate_image: 'Generate image',
}

const accessMessages = {
  accessibility: 'Check Accessibility in Desktop setup.',
  monitor_offline: 'Input monitor offline. Check Desktop setup and restart Hover if it stays offline.',
  input_monitoring: 'Check Input Monitoring in Desktop setup.',
  screen_context: 'Screen access is off. End the call, enable Read the active window in Connections > Desktop access, save and call again.',
  screen_recording: 'Check Screen Recording in Desktop setup.',
  browser_source: 'Bring the original browser window to the front and try again.',
  desktop_busy: 'The previous task is still closing.',
  desktop_target: 'Specify the tabs or windows you mean.',
  tool_input: 'The tool needs corrected arguments.',
}

// Every other stop code that voice.rs can send for a tool.
const stopMessages = {
  task_timeout: 'The task ran out of time. Check the screen before trying again.',
  task_stopped: 'Task stopped.',
  desktop_paused: 'Paused by mouse or keyboard input, or stopped.',
  pause_timeout: 'The task was paused and timed out.',
  navigation_manual: 'Finish or cancel the manual step on the Mac first.',
  navigation_focus: 'Navigation stopped. Return to the original window before trying again.',
  desktop_running: 'Another desktop task is still running.',
  approval_expired: 'The approval expired. Ask again to get a new card.',
  approval_declined: 'Action declined.',
  desktop_ambiguous: 'No single control matched. Name the button and its row or section.',
  point_missing: 'Name one visible button or link by its exact label. No input sent.',
  ask_unavailable: 'No usable reply. Check the requested CLI accounts in Connections.',
  desktop_unclear: 'Say what to click, type or open.',
  model_timeout: 'The execution model took too long.',
  step_limit: 'Step limit reached. Check the screen for what was completed.',
  window_changed: 'The window in front changed. Bring the target window to the front and try again.',
  window_loading: 'The window is still loading. Try again in a moment.',
  screen_capture_failed: 'Could not capture the window. Bring it forward and check Screen Recording.',
  screen_read_blocked: 'Local safety check flagged possible instructions. The model was not asked.',
  screen_read_control: 'A control label or its context suggested skipping a safety check. The model was not asked. Check visible permission controls.',
  screen_read_browser: 'A recent Browser Guard alert stopped the screen read before model access.',
  screen_model_image: 'Window image obtained. No usable answer from the execution model.',
  screen_model_no_image: 'Window read without a usable image. No usable answer from the execution model.',
  screen_model_text: 'Window text read. No usable answer from the execution model.',
  desktop_window: 'Open or select an app window first.',
  desktop_unverified: 'Input sent once. Check the screen before repeating it.',
  desktop_private: 'Private and protected windows are off limits.',
  desktop_untrusted: 'Check the blocked step in Activity for the instruction source and type.',
  desktop_model_untrusted: 'The model flagged possible instructions. Hover blocked this step.',
  desktop_untrusted_after: 'Input sent. Untrusted instructions stopped verification. Check the result before retrying.',
  desktop_mode: 'Choose a desktop mode first.',
  research_titles: 'Say “Use the reading list” to review unranked titles and domains. Nothing was saved.',
  research_smaller: 'Say “Use the smaller list” to review fewer results. Nothing was saved.',
  research_sources: 'Too few verified ratings. Say “Use sources instead” to review unranked excerpts.',
  research_area: 'No search started. Repeat the request with a US city and state.',
  research_changed: 'The sources changed. Review the brief again.',
  item_unverified: 'Check the destination app before trying again. The item may already exist.',
  desktop_covered: 'Something may cover that control. Move floating windows away and try again.',
  desktop_changed: 'The target changed. Wait for the window to settle and try again.',
  tab_focus: 'No input sent. Bring the intended browser window to the front, then ask again.',
  tab_no_input: 'Hover sent no input and did not close a tab. Check the active window.',
  tab_unconfirmed: 'Input sent once. Hover could not confirm a tab closed. Check the tab strip before trying again.',
  chrome_tab: 'Bring Chrome to the front and name one tab with a visible Close button.',
  watch_conflict: 'Both controls appeared. Watch stopped.',
  final_unverified: 'Could not verify the final control. Nothing clicked.',
  click_unverified: 'Clicked once. Check the window. Do not repeat the click.',
  chrome_unverified: 'The tab closure was not confirmed. Check Chrome before trying again.',
}

export const voiceToolName = (name) => Object.hasOwn(names, name) ? names[name] : 'Tool'

const toolSummary = (value) =>
  typeof value === 'string' && value.trim() && value.length <= 120 ? value.trim() : ''

export function voiceLine(event) {
  if (event.type === 'text' && typeof event.text === 'string' && event.text) {
    const segment =
      typeof event.segmentId === 'string' && event.segmentId.length <= 180 ? event.segmentId : ''
    return {
      role: event.role === 'user' ? 'user' : 'agent',
      text: event.text,
      final: event.final === true,
      ...(segment ? { segment } : {}),
    }
  }
  if (!['tool', 'tool_cancelled'].includes(event.type)) return null
  const item = { role: 'tool', final: true }
  const label = voiceToolName(event.name)
  const heard = Object.hasOwn(names, event.name) ? toolSummary(event.summary) : ''
  if (event.type === 'tool_cancelled' || event.ok !== true) {
    const cancelled = event.type === 'tool_cancelled'
    const access =
      !cancelled &&
      ['inspect_screen', 'run_desktop_task'].includes(event.name) &&
      Object.hasOwn(accessMessages, event.receipt) &&
      accessMessages[event.receipt]
    const reason =
      !cancelled &&
      Object.hasOwn(names, event.name) &&
      Object.hasOwn(stopMessages, event.receipt) &&
      stopMessages[event.receipt]
    return {
      ...item,
      tone: cancelled ? 'note' : 'stopped',
      glyph: cancelled ? 'stop-circle' : 'warning-circle',
      text: access || reason || label + (cancelled ? ' cancelled' : ' stopped'),
      ...(heard ? { heard } : {}),
      ...(access ? { access: true } : {}),
    }
  }
  const code = event.receipt
  if (event.name === 'run_desktop_task' && typeof code === 'string' && Object.hasOwn(findNotes, code)) {
    return { ...item, tone: 'note', glyph: 'eye', text: findNotes[code] }
  }
  const known = typeof code === 'string' && Object.hasOwn(outcomes, code) && Object.hasOwn(names, event.name)
  const note = !known || ['preview', 'generated', 'unconfirmed', 'indexed', 'blocked', 'find_incomplete'].includes(code)
  return {
    ...item,
    tone: note ? 'note' : 'success',
    glyph: note ? 'eye' : 'check-circle',
    firecrawl:
      known &&
      ((code === 'research' && event.name === 'research_with_firecrawl') ||
        (code === 'indexed' && event.name === 'run_desktop_task')),
    text: known ? outcomes[code] : 'Tool returned a result',
    ...(heard ? { heard } : {}),
  }
}

// Realtime transcripts can run a whole sentence ahead of playback.
// If a caller takes the floor, mark that unfinished segment. Its late
// final transcript must not look like another answer that played in full.
export function finishSpeech(line, event) {
  if (!line) return false
  const interrupted = event === 'interrupt' && line.role === 'agent' && line.segment && !line.final
  line.final = true
  if (!interrupted) return false
  line.interrupted = true
  return true
}

// Fish sends the whole phrase as it is refined. A receipt or the start of
// a new sentence can arrive before the tail of the previous one. Gemini
// Live sends deltas instead and may have no segment identifier.
export function reviseSpeech(items, line, session) {
  if (!line.segment || line.role === 'tool') return false
  const prior = items.findLast(
    (item) => item.segment === line.segment && item.session === session && item.role === line.role,
  )
  if (!prior) return false
  // A tool or end-of-turn event may arrive before the caller's ASR.
  if (!prior.final || (prior.role === 'user' && prior.text === '…' && line.final)) {
    prior.text = line.text
    prior.final = line.final
  }
  return true
}
