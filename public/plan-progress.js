import { safe } from './layout.js'

const labels = {
  running: 'Running',
  watching: 'Watching',
  recovering: 'Recovering',
  paused: 'Paused',
  complete: 'Complete',
  stopped: 'Stopped',
}

export function planProgress(box, onExpiry) {
  const finished = new Set()
  let id, steps, progress, monitorId, heartbeat

  let watchDeadline, pendingRegion, initialWatch

  const skipped = new Set()

  function verifiedCount() {
    let count = progress.completed
    for (const index of skipped) if (index < progress.completed) count--
    return count
  }

  function render() {
    if (!box) return
    const rows = steps.map((step, i) => {
      const verified = steps.length === progress?.total && i < progress.completed && !skipped.has(i)
      const number = verified ? '✓' : String(i + 1).padStart(2, '0')
      return `<div><b>${number}</b>${safe(step)}</div>`
    })
    if (progress && !timedMonitor()) {
      const { total, detail } = progress
      rows.unshift(
        `<section role="status">${safe(summary())} verified${detail ? ' · ' + safe(detail) : ''}<progress aria-label="Verified steps" value="${verifiedCount()}" max="${total}"></progress></section>`,
      )
    }
    box.innerHTML = rows.join('')
    box.hidden = !rows.length
  }

  function timedMonitor() {
    const current = monitor()
    return current?.following === true || current?.visual === true || current?.layout === true
  }

  function layoutTitle() {
    return progress.watchState ? `Watching · ${progress.watchState}` : 'Local layout watch'
  }

  function summary() {
    if (monitor()?.layout === true) {
      const title = layoutTitle()
      return progress.layoutRegion ? `${title} · ${progress.layoutRegion}` : title
    }
    if (monitor()?.visual === true) {
      if (progress.restorePending === true) return 'Updating watch area'
      return progress.visualRegion ? `Local visual watch · ${progress.visualRegion}` : 'Local visual watch'
    }
    if (monitor()?.following === true) return `Following · Window ${progress.windowNumber}`
    return progress && `${guidePaused() ? 'Guide paused' : labels[progress.status]} · ${verifiedCount()}/${progress.total}`
  }

  function watchingId() {
    if (progress?.status !== 'watching') return null
    return typeof id === 'string' && id.length <= 100 && id.trim() === id ? id : null
  }

  function watchId() {
    return progress?.steerable === true && progress.monitor !== true ? watchingId() : null
  }

  function watchSeconds() {
    if ((!watchId() && !timedMonitor()) || !validSeconds()) return null
    return Math.max(0, Math.ceil((watchDeadline - performance.now()) / 1000))
  }

  function validSeconds() {
    const seconds = progress.remainingSeconds
    return Number.isInteger(seconds) && seconds >= 1 && seconds <= 300
  }

  function pairWatch() {
    return !!watchId() && progress.pairWatch === true
  }
  function textWatch() {
    return !!watchId() && progress.textWatch === true
  }

  function monitor() {
    if (!watchingId() || progress.monitor !== true || progress.steerable === true) return null
    if (progress.layout === true && progress.visual === true) return null
    if ((progress.visual === true || progress.layout === true) && (progress.following === true ||
        !Number.isSafeInteger(progress.remainingSeconds) || progress.remainingSeconds < 1)) return null
    if (progress.following === true) {
      const { windowNumber, remainingSeconds } = progress
      if (!Number.isSafeInteger(windowNumber) || windowNumber < 1 ||
          !Number.isSafeInteger(remainingSeconds) || remainingSeconds < 0) return null
    }
    return progress
  }

  function expectRegion(region) {
    const prior = pendingRegion
    const change = { region: region === 'whole window' ? '' : region, step: guideStep()?.step }
    pendingRegion = change
    return () => {
      if (pendingRegion === change) pendingRegion = prior
    }
  }

  function guideStep() {
    if (!watchId() || progress.guided !== true) return null
    const { completed: step, total } = progress
    if (pairWatch() && !(textWatch() && step === 1 && total === 3)) return null
    return Number.isInteger(step) && Number.isInteger(total) && total >= 3 && total <= 6 && step >= 1 && step < total
      ? { step, count: total - 1 } : null
  }

  function guidePaused() {
    return !!guideStep() && progress.guidePaused === true
  }

  function watchScope() {
    if (guidePaused()) return 'Guide paused · timer still running'
    if (pendingRegion) return null
    const current = monitor()
    if (current?.restorePending === true) return null
    if (current?.following === true) return `Following window ${current.windowNumber}`
    let kind, area
    if (current?.visual || current?.layout) {
      kind = current.visual ? 'Local visual watch' : layoutTitle()
      area = (current.visual ? current.visualRegion : current.layoutRegion) ?? ''
    } else if (watchId()) {
      kind = textWatch()
        ? pairWatch() ? 'Watching for either of two phrases' : 'Watching for text'
        : pairWatch() ? 'Watching for either of two controls' : 'Watching for a control'
      const guide = guideStep()
      if (guide) kind = `Step ${guide.step} of ${guide.count} · ${kind}`
      area = progress.watchRegion
    }
    if (area === '') return `${kind} · whole window`
    if (typeof area !== 'string' || !/^(?:center|(?:top|bottom) (?:left|center|right)|middle (?:left|right))$/.test(area)) return null
    return `${kind} · ${area}`
  }

  function watchDetail() {
    if (monitor()?.visual === true || monitor()?.layout === true) {
      const { remainingSeconds, lastChange, detail } = progress
      return `${summary()} · ${remainingSeconds}s · ${lastChange || detail}`
    }
    if (monitor()?.following === true) {
      const { windowNumber, remainingSeconds, overview } = progress
      const label = `Following #${windowNumber} · ${remainingSeconds}s`
      return typeof overview === 'string' && overview.trim() ? `${label} · ${overview}` : label
    }
    return progress?.status === 'watching' && typeof progress.detail === 'string' ? progress.detail : ''
  }

  function start(requestId) {
    if (requestId && (id === requestId || finished.has(requestId))) return
    if (id) {
      finished.add(id)
      if (finished.size > 300) finished.delete(finished.values().next().value)
    }
    clearTimeout(heartbeat)
    id = requestId
    skipped.clear()
    initialWatch = null
    steps = []
    progress = null
    pendingRegion = null
    watchDeadline = Infinity
    monitorId = null
    render()
  }

  function update(kind, event) {
    // Only local jobs emit a request before the plan.
    if (!id && kind === 'plan' && event.req_id && Array.isArray(event.steps)) start(event.req_id)
    if (!id || event.req_id !== id || ['complete', 'stopped'].includes(progress?.status)) return false
    if (kind === 'plan') {
      if (!Array.isArray(event.steps)) return false
      steps = [...event.steps]
      skipped.clear()
      if (Array.isArray(event.skippedSteps)) {
        for (const i of event.skippedSteps) if (Number.isInteger(i) && i >= 0 && i < steps.length) skipped.add(i)
      }
    } else {
      const { status, completed, total } = event
      if (
        typeof status !== 'string' ||
        !Object.hasOwn(labels, status) ||
        !Number.isSafeInteger(total) ||
        total < 1 ||
        !Number.isSafeInteger(completed) ||
        completed < (progress?.completed ?? 0) ||
        completed > total
      )
        return false
      clearTimeout(heartbeat)
      progress = event
      if (pendingRegion && watchId() && (pendingRegion.region === null
        ? event.guided !== true : event.watchRegion === pendingRegion.region || (pendingRegion.step && pendingRegion.step !== event.completed))) pendingRegion = null
      if ((watchId() || timedMonitor()) && validSeconds()) {
        watchDeadline = Math.min(watchDeadline, performance.now() + progress.remainingSeconds * 1000)
      }
      if (monitor()) monitorId = id
      if (monitor()?.layout && progress.watchState && steps.length === 2) {
        const scope = summary()
        initialWatch ??= { scope, text: steps[1] }
        steps[1] = scope === initialWatch.scope ? initialWatch.text : `${scope}. Check twice. No images or input.`
      }
      if (timedMonitor()) {
        heartbeat = setTimeout(() => {
          if (progress !== event) return
          progress = { status: 'recovering', completed, total, detail: 'Waiting for a window update.' }
          render()
          onExpiry?.()
        }, 3000)
      }
    }
    render()
    return true
  }

  function finish(requestId) {
    if (!id || requestId !== id) return false
    start(null)
    return true
  }

  return { start, update, finish, summary, watchId, watchSeconds, watchScope, guideStep, guidePaused, expectRegion, pairWatch, textWatch, watchDetail, monitor, monitorId: () => monitorId }
}
