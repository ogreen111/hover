import test from 'node:test'
import assert from 'node:assert/strict'
import { readFile } from 'node:fs/promises'
import { markers, resolveTheme } from '../public/theme.js'

const tokyo = {
  name: 'Tokyo Night',
  dark: true,
  low_contrast: null,
  colors: {
    background: '#1a1b26',
    foreground: '#c0caf5',
    accent: '#7aa2f7',
    red: '#f7768e',
    green: '#9ece6a',
    yellow: '#e9c47e',
    orange: '#ff8b4d',
    magenta: '#b7a1ff',
    cyan: '#5ccff8',
  },
}

test('Fixed choices override the OS and system appearance tracks it', () => {
  assert.deepEqual(resolveTheme({ theme: 'dark' }, false), { mode: 'dark', colors: {} })
  assert.deepEqual(resolveTheme({ theme: 'light' }, true), { mode: 'light', colors: {} })
  assert.equal(resolveTheme({ theme: 'system' }, true).mode, 'dark')
  assert.equal(resolveTheme({ theme: 'system' }, false).mode, 'light')
  assert.equal(resolveTheme(undefined, true).mode, 'dark')
})

test('Only a chosen Omarchy theme applies its palette', () => {
  assert.deepEqual(resolveTheme({ theme: 'omarchy', omarchy: tokyo }, false), { mode: 'dark', colors: tokyo.colors })
  assert.deepEqual(resolveTheme({ theme: 'light', omarchy: tokyo }, false), { mode: 'light', colors: {} })
  const light = { ...tokyo, dark: false }
  assert.equal(resolveTheme({ theme: 'omarchy', omarchy: light }, true).mode, 'light')
})

test('A low contrast Omarchy palette uses the matching built-in palette', () => {
  const dim = { ...tokyo, colors: null, low_contrast: 'approval text' }
  assert.deepEqual(resolveTheme({ theme: 'omarchy', omarchy: dim }, false), { mode: 'dark', colors: {} })
  const pale = { ...dim, dark: false }
  assert.deepEqual(resolveTheme({ theme: 'omarchy', omarchy: pale }, true), { mode: 'light', colors: {} })
})

test('A missing or malformed Omarchy palette changes no colours', () => {
  assert.deepEqual(resolveTheme({ theme: 'omarchy', omarchy: null }, true), { mode: 'dark', colors: {} })
  for (const bad of ['red;}', 'url(x)', '#fff', undefined]) {
    const broken = { ...tokyo, colors: { ...tokyo.colors, cyan: bad } }
    assert.deepEqual(resolveTheme({ theme: 'omarchy', omarchy: broken }), { mode: 'dark', colors: {} })
  }
})

const violet = { pick: '#8e4ec6', light: '#8e4ec6', dark: '#b681e8' }

test('A chosen accent paints the shade checked for that mode', () => {
  const light = { mode: 'light', colors: { accent: violet.light } }
  const dark = { mode: 'dark', colors: { accent: violet.dark } }
  assert.deepEqual(resolveTheme({ theme: 'light', accent: violet }, true), light)
  assert.deepEqual(resolveTheme({ theme: 'system', accent: violet }, true), dark)
  assert.deepEqual(resolveTheme({ theme: 'dark', accent: violet }), dark)
})

test('An Omarchy palette keeps its own accent', () => {
  assert.deepEqual(resolveTheme({ theme: 'omarchy', omarchy: tokyo, accent: violet }).colors, tokyo.colors)
  const dim = { ...tokyo, colors: null, low_contrast: 'approval text' }
  assert.deepEqual(resolveTheme({ theme: 'omarchy', omarchy: dim, accent: violet }).colors, { accent: violet.dark })
})

test('A missing or malformed accent changes no colours', () => {
  for (const accent of [null, {}, { light: 'red', dark: 'url(x)' }])
    assert.deepEqual(resolveTheme({ theme: 'light', accent }), { mode: 'light', colors: {} })
})

test('Highlight and cursor choices fall back to the defaults', () => {
  const plain = { highlight: 'corners', highlightSize: 'standard', cursorSize: 'standard' }
  assert.deepEqual(markers(), plain)
  assert.deepEqual(markers({ highlight: 'x', highlight_size: 9, cursor_size: null }), plain)
  assert.deepEqual(markers({ highlight: 'tinted', highlight_size: 'large', cursor_size: 'small' }), {
    highlight: 'tinted',
    highlightSize: 'large',
    cursorSize: 'small',
  })
})

test('Interface colours are drawn from the theme roles', async () => {
  const css = (await Promise.all(['theme.css', 'app.css', 'phone/style.css'].map(
    (name) => readFile(new URL('../public/' + name, import.meta.url), 'utf8'),
  ))).join('\n')
  const themed = css.replace(/:root(\[data-theme='dark'\])? \{[^}]*--theme-scheme[^}]*\}/g, '')
  const fixed = /\.iris|voice-channel|voice-output|\.resting|\.rest-fold/
  const literals = []
  for (const [, selector, body] of themed.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    if (fixed.test(selector)) continue
    for (const [decl] of body.matchAll(/[-\w]+\s*:[^;]*/g))
      if (!/^\s*(-webkit-)?mask/.test(decl) && /#[0-9a-f]{3,8}\b|\brgba?\(|(?<![-\w])(white|black)(?![-\w])/i.test(decl))
        literals.push(selector.trim() + ' ' + decl.trim())
  }
  assert.deepEqual(literals, [])
})
