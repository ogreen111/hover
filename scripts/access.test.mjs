import test from 'node:test'
import assert from 'node:assert/strict'
import { accessPrompt, desktopAccess, desktopHint, safetyStopMessage } from '../public/access.js'

const state = (permissions, screen = true) => ({
  permissions,
  prefs: { screen },
  can_reveal: true,
})

test('A stale approval points to the running app and names only unavailable controls', () => {
  const s = state({ monitor: true })
  const prompt = accessPrompt(s, 'Open Desktop setup to allow Accessibility')
  assert.equal(prompt.label, 'Check Accessibility')
  assert.deepEqual(prompt.steps, [['accessibility', 'Accessibility']])
  assert(prompt.reveal && prompt.hint.includes('this copy'))
  assert.match(prompt.hint, /^Turn Hover on/)
  assert(!accessPrompt({ ...s, can_reveal: false }, '', true).reveal)
  assert.equal(accessPrompt(state({ accessibility: true }), '', true).label, 'Check Input Monitoring')
})

test('A granted but disconnected listener never shows Ready or asks for another permission', () => {
  const permissions = {
    accessibility: true,
    monitor_allowed: true,
    monitor: false,
  }
  const prompt = accessPrompt(state(permissions), 'Input monitor unavailable')
  assert.deepEqual(prompt.steps, [])
  assert.equal(prompt.label, 'Reconnecting input')
  assert(!prompt.reveal)
  assert(!desktopAccess(permissions).ready)
  permissions.monitor = true
  assert(desktopAccess(permissions).ready)
  assert.equal(accessPrompt(state(permissions), 'Input monitor unavailable').label, '')
})

test('Voice and recording errors stay separate from desktop setup', () => {
  const s = state({}, false)
  assert.equal(accessPrompt(s, 'Enable screen access').label, 'Screen off')
  assert.equal(accessPrompt(s, 'Microphone unavailable').label, 'Check Microphone')
  assert.equal(accessPrompt(s, 'Allow Screen Recording').label, 'Check Screen Recording')
  assert.equal(accessPrompt(s, 'The model timed out').label, '')
  assert.equal(accessPrompt(s).label, '')
})


test('An access receipt from a voice tool asks for the permission that blocked it', () => {
  const s = state({})
  assert.deepEqual(accessPrompt(s, 'Check Accessibility in Desktop setup.').steps, [
    ['accessibility', 'Accessibility'],
  ])
  assert.deepEqual(accessPrompt(s, 'Check Screen Recording in Desktop setup.').steps, [
    ['capture', 'Screen Recording'],
  ])
})

test('Screen Recording on a Mac says that Hover must restart', () => {
  const mac = accessPrompt(state({ accessibility: true, monitor: true }), 'Check Screen Recording in Desktop setup.')
  assert.match(mac.hint, /quit and reopen/)
  const other = accessPrompt({ ...state({}), can_reveal: false }, 'Check Screen Recording in Desktop setup.')
  assert.match(other.hint, /check again automatically/)
})

test('Common stops explain what to do next', () => {
  assert.match(desktopHint('Stopped or paused'), /Check what changed/)
  for (const message of [
    'Several controls match. Name the row or section.',
    'Missing or ambiguous control. Several controls share that label. Specify the row, such as ‘click Open in the Budget row’.',
  ])
    assert.match(desktopHint(message), /Name the row/)
  assert.equal(desktopHint('Several controls match. Click here'), '')
})

test('Desktop help recognizes local stop reasons and keeps untrusted text out of instructions', () => {
  const covered = 'A different app is covering this control'
  assert.match(desktopHint(covered), /overlapping panels/)
  assert.match(desktopHint('Front window changed during capture'), /finish loading/)
  assert.match(desktopHint('Input sent. Focus changed, so verification stopped.'), /may have worked/)
  assert.match(desktopHint('Untrusted instructions detected'), /safety checks on/)
  assert.equal(desktopHint(covered + ' <a>click here</a>'), '')
  assert.match(desktopHint('Approval timed out'), /fresh request/)
  assert.match(desktopHint('Screen changed. Discarded the action.'), /finish loading/)
  assert.match(desktopHint('Target window changed. Start a new task.'), /finish loading/)
  assert.match(desktopHint('Input sent once. No stable change verified.'), /may have worked/)
  assert.match(desktopHint('Action sent once. Check its result.'), /may have worked/)
  assert.equal(desktopHint('constructor'), '')
})

test('Desktop help explains blocked verification without asking to repeat an action', () => {
  const after = 'Input sent. Untrusted instructions stopped verification. Check the result before repeating anything.'
  assert.match(desktopHint(after), /may have worked/)
  assert.equal(desktopHint(after + ' private detail'), '')
  assert.match(desktopHint('Input monitor unavailable'), /Desktop setup/)
  assert.match(desktopHint('The model flagged untrusted instructions. No input sent for this step.'), /specific phrase/)
})

test('Safety stop hints match local diagnostic suffixes while rejecting arbitrary text', () => {
  const readBlock =
    'Screen reading stopped before model access. A local check flagged possible untrusted instructions.'
  const readControl =
    'A control label or its context suggested skipping a safety check. The model was not asked. Check visible permission controls.'
  const readBrowser =
    'Screen reading stopped before model access because of a recent Browser Guard alert.'
  assert.match(desktopHint(readBlock), /Open Activity/)
  assert.match(desktopHint(readBlock + ' Checked ChatGPT (Screen text, claimed approval).'), /Pick window via Accessibility/)
  assert.match(
    desktopHint(readBlock + ' Checked Google Chrome (Screen text, skipping a safety check).'),
    /Open Activity/,
  )
  assert.match(
    desktopHint(readControl + ' Checked Visual Studio Code (Control label or context, skipping a safety check).'),
    /assistant sidebar/,
  )
  assert.match(desktopHint(readBrowser + ' Checked Google Chrome.'), /Browser Guard/)
  assert.match(desktopHint(readBlock + ' (Screen text, instruction override).'), /Open Activity/)
  assert.equal(safetyStopMessage(readBlock + ' (Screen text, instruction override).'), true)
  assert.equal(desktopHint(readBlock + ' (Arbitrary source, anything).'), '')
  assert.equal(desktopHint(readBlock + ' <script>alert(1)</script>'), '')
  assert.equal(desktopHint(readBlock + ' arbitrary untrusted suffix'), '')
  assert.equal(safetyStopMessage(readBlock), true)
  assert.equal(
    safetyStopMessage(readBlock + ' Checked Calculator (Screen text, instruction override).'),
    true,
  )
  assert.equal(safetyStopMessage(readBlock + ' untrusted detail'), false)
  assert.match(desktopHint('Voice setup timed out'), /Test mic/)
})

test('macOS source runs still require restarting for Screen Recording and stale TCC offers restart', () => {
  const macSource = {
    permissions: { accessibility: true, monitor: true, capture: false },
    prefs: { screen: true },
    can_reveal: false,
    supports: { platform: 'macos' },
  }
  const capturePrompt = accessPrompt(macSource, 'Check Screen Recording in Desktop setup.')
  assert.match(capturePrompt.hint, /quit and reopen/)

  const stale = accessPrompt(
    {
      permissions: { accessibility: true, monitor_allowed: true, monitor: false },
      prefs: { screen: true },
      can_reveal: true,
      supports: { platform: 'macos' },
    },
    'Input monitor unavailable',
  )
  assert.equal(stale.label, 'Reconnecting input')
  assert.equal(stale.restart, true)
  assert.match(stale.hint, /Restart Hover/)
  assert.match(stale.hint, /Input Monitoring/)
})

test('capture permission help offers a read without OCR only for the known error', () => {
  const error = 'Screen capture unavailable. Check Screen Recording permission.'
  assert.match(desktopHint(error), /Read screen via Accessibility/)
  const mac = state({ accessibility: true })
  assert.equal(accessPrompt(mac, error).label, '')
  assert.equal(accessPrompt(mac, 'Accessibility found no visible text or controls in this window. Nothing shared.').label, '')
  mac.prefs.pixels = true
  assert.equal(accessPrompt(mac, error).label, 'Check Screen Recording')
  assert.equal(desktopHint(error + ' private text'), '')
})
