// Read only the fixed command bar's geometry. Never focus, type, click or copy its contents.
const controls = ['textarea#goal', 'button[data-action="history"]', 'button[data-action="model-controls"]',
  'button[data-action="controls"]', 'button[data-action="go"]']

function geometry(doc) {
  if (doc.querySelectorAll('#composer').length !== 1) return null
  const result = []
  for (const selector of controls) {
    const nodes = doc.querySelectorAll(`#composer ${selector}`)
    if (nodes.length !== 1) return null
    const node = nodes[0]
    if (node.readOnly || node.matches(':disabled') || node.closest('[hidden],[inert],[aria-disabled="true"],[aria-hidden="true"]') ||
        !node.checkVisibility({ opacityProperty: true, visibilityProperty: true })) return null
    const { x, y, width, height } = node.getBoundingClientRect()
    if (![x, y, width, height].every(Number.isFinite) || width < 16 || height < 16 ||
        x < 0 || y < 0 || x + width > doc.documentElement.clientWidth || y + height > doc.documentElement.clientHeight ||
        !node.contains(doc.elementFromPoint(x + width / 2, y + height / 2))) return null
    result.push(x, y, width, height)
  }
  return result.join(',')
}

export async function probeWidget(doc, ping) {
  let previous
  for (let pass = 0; pass < 2; pass++) {
    if (pass) await new Promise(resolve => setTimeout(resolve, 250))
    const front = await ping()
    if (front === false || doc.visibilityState !== 'visible') return 'unavailable'
    if (front !== true || doc.body.dataset.ready !== 'true') return 'failed'
    const current = geometry(doc)
    if (!current || (pass && previous !== current)) return 'failed'
    previous = current
  }
  return 'ready'
}
