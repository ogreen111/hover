(async (step) => {
  const $ = (selector) => document.querySelector(selector)
  const data = { ok: false, step, message: '', x: 0, y: 0, w: 0, h: 0 }
  const expected = String(step).padStart(2, '0')
  const sides = [['Top', 'Left'], ['Top', 'Right'], ['Bottom', 'Right'], ['Bottom', 'Left']]
  function visible(element) {
    const r = element.getBoundingClientRect()
    const style = getComputedStyle(element)
    return r.width > 0 && r.height > 0 && r.left >= 0 && r.top >= 0 &&
      r.right <= innerWidth && r.bottom <= innerHeight &&
      style.visibility === 'visible' && style.opacity !== '0'
  }
  function corner(element, index) {
    const style = getComputedStyle(element)
    return visible(element) && sides[index].every((side) => {
      const color = style[`border${side}Color`]
      return parseFloat(style[`border${side}Width`]) > 0 &&
        color !== 'transparent' && !/^(?:rgba\(.*?,\s*0\)|.*\/\s*0%?\))$/.test(color)
    })
  }
  function failure() {
    const reticle = $('.reticle')
    if (!reticle) return 'Missing reticle'
    const fields = [...document.querySelectorAll('.field-markers > div')]
    if (step === 3 || step === 4) {
      if (!reticle.hidden || !$('.label').hidden || fields.length !== 2) return 'Missing field markers'
      data.fields = []
      for (const [i, field] of fields.entries()) {
        if ((field.getAttribute('aria-current') === 'true') !== (step === 4 && i === 1))
          return 'Wrong marker emphasized'
        const badge = field.querySelector('span')
        if (!visible(field) || !visible(badge) || badge.textContent !== String(i + 1) ||
            getComputedStyle(field).pointerEvents !== 'none') return 'Invalid field badge'
        const { x, y, width: w, height: h } = field.getBoundingClientRect()
        data.fields.push({ x, y, w, h })
      }
      return ''
    }
    if (fields.length) return 'Stale field markers'
    const r = reticle.getBoundingClientRect()
    Object.assign(data, { x: r.left, y: r.top, w: r.width, h: r.height })
    if (document.body.dataset.surface !== 'overlay' || reticle.dataset.phase !== 'point' ||
        reticle.hidden || !visible(reticle)) return 'Point overlay is not visible'
    const badge = $('.reticle span')
    if (badge?.textContent !== expected || !visible(badge)) return 'Expected visible step ' + expected
    const corners = [...document.querySelectorAll('.reticle i')]
    if (corners.length !== 4 || !corners.every(corner)) return 'Expected four visible reticle corners'
    if ([document.body, reticle, badge, ...corners].some((el) => getComputedStyle(el).pointerEvents !== 'none'))
      return 'Overlay accepts pointer events'
    if (!$('.label')?.hidden) return 'Expected hidden label'
    return ''
  }
  try {
    const deadline = performance.now() + 2000
    do {
      data.message = failure()
      data.ok = !data.message
      const remaining = deadline - performance.now()
      if (data.ok || remaining <= 0) break
      await new Promise((resolve) => setTimeout(resolve, Math.min(30, remaining)))
    } while (performance.now() < deadline)
  } catch (error) {
    data.message = error.message
  }
  await window.__TAURI_INTERNALS__.invoke('control', { op: 'overlay_probe', data })
})
