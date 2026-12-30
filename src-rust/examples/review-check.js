(async (card) => {
  const $ = (selector) => document.querySelector(selector)
  const data = { nonce: card.nonce, expires: card.expires, ok: false }
  let message = 'Approval card did not appear'
  function check(ok, failure) {
    if (!ok) {
      message = failure
      throw new Error(failure)
    }
  }
  function visible(element) {
    const r = element.getBoundingClientRect()
    const style = getComputedStyle(element)
    return r.width > 0 && r.height > 0 && r.left >= 0 && r.top >= 0 &&
      r.right <= innerWidth && r.bottom <= innerHeight &&
      style.visibility === 'visible' && style.opacity !== '0'
  }
  try {
    const navigation = card.req_id === 'navigation'
    const manual = card.manual === true
    const takeover = $('[data-action="take-over"]')
    const resume = $('[data-action="resume-navigation"]')
    const deadline = performance.now() + 3000
    while ((manual && resume?.hidden) || $('#action-title')?.textContent !== card.label || $('#review-context')?.textContent !== (navigation ? card.context : card.details)) {
      check(performance.now() < deadline, 'Timed out waiting for exact title and details')
      await new Promise((resolve) => setTimeout(resolve, 30))
    }
    message = 'Missing approval control'
    const context = $('#review-context')
    const details = $('[data-action="details"]')
    const cancel = $('[data-action="cancel"]')
    const approve = $('[data-action="approve"]')
    const field = card.req_id === 'field'
    check(innerWidth === 424 && innerHeight === 226, 'Unexpected approval window size')
    check(visible($('#action-title')) && visible(context) && context.classList.contains('expanded') === !navigation &&
      details.getAttribute('aria-expanded') === String(!navigation), 'Wrong approval detail state')
    if (!manual) check(visible($('#risk-score')) && $('#risk-score').textContent === (navigation ? '15% risk' : field ? 'Form entry' : 'New tab'),
      'Incorrect approval badge')
    check(document.activeElement === cancel, 'Cancel is not focused')
    const change = $('[data-action="change-target"]')
    check(change.hidden === (!navigation || manual), 'Incorrect change target visibility')
    check(takeover.hidden === !card.takeover && resume.hidden === !manual && approve.hidden === manual,
      'Wrong navigation actions')
    const buttons = [details, cancel, manual ? resume : approve]
    if (manual) {
      check(visible($('.timer')) && visible($('#reason')) && $('#reason').textContent.includes('Resume navigation'),
        'Missing resume guidance')
      resume.click()
    } else if (navigation) {
      buttons.push(takeover)
      takeover.click()
      buttons.push(change)
      check(visible($('.timer')) && change.getBoundingClientRect().right <= $('.timer').getBoundingClientRect().left,
        'Change target obscures countdown')
      change.click()
      check($('#navigation-target').hidden, 'Untrusted click opened destination editor')
    }
    for (const button of buttons) {
      check(!button.disabled && visible(button) && button.scrollWidth <= button.clientWidth &&
        button.scrollHeight <= button.clientHeight, 'Approval button disabled, hidden or clipped')
    }
    if (!field && !navigation) {
      check(context.scrollHeight > context.clientHeight && ['auto', 'scroll'].includes(getComputedStyle(context).overflowY),
        'Long link is not scrollable')
    }
    approve.click()
    check(approve.disabled === manual && !cancel.disabled && document.activeElement === cancel,
      'Untrusted approval click changed the controls')
    if (field) {
      while ($('.timer').textContent !== 'Expired') {
        check(performance.now() < deadline, 'Countdown did not expire')
        await new Promise((resolve) => setTimeout(resolve, 30))
      }
      check(approve.disabled && cancel.disabled, 'Expired decision is still enabled')
    }
    data.ok = true
  } catch {
    data.message = message
  }
  await window.__TAURI_INTERNALS__.invoke('control', { op: 'probe', data })
})
