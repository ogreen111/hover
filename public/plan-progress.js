import { safe } from './layout.js'

const labels = {
  running: 'Running',
  watching: 'Watching',
  recovering: 'Recovering',
  paused: 'Paused',
  complete: 'Complete',
  stopped: 'Stopped',
}

export function planProgress(box) {
  const finished = new Set()
  let id, steps, progress, monitorId

  function render() {
    if (!box) return
    const rows = steps.map((step, i) => {
      const verified = steps.length === progress?.total && i < progress.completed
      const number = verified ? '✓' : String(i + 1).padStart(2, '0')
      return `<div><b>${number}</b>${safe(step)}</div>`
    })
    if (progress) {
      const { completed, total, detail } = progress
      rows.unshift(
        `<section role="status">${summary()} verified${detail ? ' · ' + safe(detail) : ''}<progress aria-label="Verified steps" value="${completed}" max="${total}"></progress></section>`,
      )
    }
    box.innerHTML = rows.join('')
    box.hidden = !rows.length
  }

  function summary() {
    return progress && `${labels[progress.status]} · ${progress.completed}/${progress.total}`
  }

  function watchingId() {
    if (progress?.status !== 'watching') return null
    return typeof id === 'string' && id.length <= 100 && id.trim() === id ? id : null
  }

  function watchId() {
    return progress?.steerable === true && progress.monitor !== true ? watchingId() : null
  }

  function monitor() {
    return watchingId() && progress.monitor === true && progress.steerable !== true ? progress : null
  }

  function watchDetail() {
    return progress?.status === 'watching' && typeof progress.detail === 'string' ? progress.detail : ''
  }

  function start(requestId) {
    if (requestId && (id === requestId || finished.has(requestId))) return
    if (id) {
      finished.add(id)
      if (finished.size > 300) finished.delete(finished.values().next().value)
    }
    id = requestId
    steps = []
    progress = null
    monitorId = null
    render()
  }

  function update(kind, event) {
    // Only local jobs emit a request before the plan.
    if (!id && kind === 'plan' && event.req_id && Array.isArray(event.steps)) start(event.req_id)
    if (!id || event.req_id !== id || ['complete', 'stopped'].includes(progress?.status)) return false
    if (kind === 'plan') {
      if (!Array.isArray(event.steps)) return false
      steps = event.steps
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
      progress = event
      if (monitor()) monitorId = id
    }
    render()
    return true
  }

  function finish(requestId) {
    if (!id || requestId !== id) return false
    start(null)
    return true
  }

  return { start, update, finish, summary, watchId, watchDetail, monitor, monitorId: () => monitorId }
}
