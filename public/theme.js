const roles = ['background', 'foreground', 'accent', 'red', 'green', 'yellow', 'orange', 'magenta', 'cyan']
const hex = /^#[0-9a-f]{6}$/
let system
let current = { theme: 'system' }

// Hover checks Omarchy contrast before sending colours. Without a complete set
// the built-in palette for the theme's light or dark mode applies.
export function resolveTheme({ theme, omarchy, accent } = {}, systemDark = false) {
  // Hover sends one checked shade of a chosen accent for each mode.
  const builtin = (mode) => ({ mode, colors: hex.test(accent?.[mode]) ? { accent: accent[mode] } : {} })
  if (theme === 'omarchy' && omarchy) {
    const mode = omarchy.dark ? 'dark' : 'light'
    const colors = omarchy.colors
    if (colors && roles.every((r) => hex.test(colors[r])))
      return { mode, colors: Object.fromEntries(roles.map((r) => [r, colors[r]])) }
    return builtin(mode)
  }
  if (theme === 'light' || theme === 'dark') return builtin(theme)
  return builtin(systemDark ? 'dark' : 'light')
}

const oneOf = (value, choices) => (choices.includes(value) ? value : 'standard')

// The target highlight and the collapsed cursor. The first highlight is the default.
export function markers({ highlight, highlight_size, cursor_size } = {}) {
  return {
    highlight: ['outline', 'tinted'].includes(highlight) ? highlight : 'corners',
    highlightSize: oneOf(highlight_size, ['large']),
    cursorSize: oneOf(cursor_size, ['small', 'large']),
  }
}

// The voice waves are painted on canvas from fixed blues, so turn their hue.
function waveTint(accent) {
  const hue = (color) => {
    const [r, g, b] = [1, 3, 5].map((i) => parseInt(color.slice(i, i + 2), 16) / 255)
    const max = Math.max(r, g, b)
    const span = max - Math.min(r, g, b)
    if (!span) return null
    const sixth = max === r ? (g - b) / span : max === g ? (b - r) / span + 2 : (r - g) / span + 4
    return sixth * 60
  }
  const turned = hue(accent)
  // The waves are drawn around this blue.
  return turned === null ? 'saturate(0)' : `hue-rotate(${Math.round(turned - 214)}deg)`
}

function paint() {
  const root = document.documentElement
  const resolved = resolveTheme(current, system.matches)
  const { mode } = resolved
  // Keep decision controls on the built-in palette.
  const colors = document.body?.dataset.surface === 'confirm' ? {} : resolved.colors
  Object.assign(root.dataset, markers(current))
  // Only a chosen accent recolours the logo, cursor and voice waves.
  const omarchy = current.theme === 'omarchy' && current.omarchy?.colors
  const chosen = colors.accent && !omarchy ? current.accent.pick : ''
  const painted = roles.map((r) => colors[r] || '').join()
  if (hex.test(chosen)) {
    root.dataset.accent = chosen
    root.style.setProperty('--wave-tint', waveTint(chosen))
  } else {
    delete root.dataset.accent
    root.style.removeProperty('--wave-tint')
  }
  if (root.dataset.theme === mode && root.dataset.palette === painted) return
  // Change text and backgrounds together, even on controls with hover transitions.
  root.classList.add('changing-theme')
  root.dataset.theme = mode
  root.dataset.palette = painted
  for (const role of roles) {
    if (colors[role]) root.style.setProperty('--theme-' + role, colors[role])
    else root.style.removeProperty('--theme-' + role)
  }
  void root.offsetWidth
  root.classList.remove('changing-theme')
}

export function applyTheme(appearance) {
  if (!appearance?.theme) return
  current = appearance
  paint()
}

export function startTheme() {
  system = matchMedia('(prefers-color-scheme: dark)')
  paint()
  system.addEventListener('change', paint)
}
