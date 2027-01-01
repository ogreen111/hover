// Installed before the document loads. Leave hit testing and enabled states intact.
(() => {
  const block = event => {
    event.preventDefault()
    event.stopImmediatePropagation()
  }
  for (const type of [
    'beforeinput', 'input', 'change', 'submit', 'reset', 'keydown', 'keypress', 'keyup',
    'compositionstart', 'compositionupdate', 'compositionend', 'copy', 'cut', 'paste',
    'pointerdown', 'pointerup', 'mousedown', 'mouseup', 'click', 'dblclick', 'auxclick',
    'touchstart', 'touchend', 'contextmenu', 'dragstart', 'dragover', 'drop', 'wheel',
  ]) window.addEventListener(type, block, { capture: true, passive: false })
  window.__HOVER_PROBE_BLOCKED__ = true
})()
