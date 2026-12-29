const variable = /\{\{([a-zA-Z][\w-]{0,39})\}\}/g
const sensitive =
  /password|passwd|passphrase|passcode|secret|credential|token|api[ _-]?key|private[ _-]?key|authorization|bearer|\b(?:pwd|auth|key)\s*[:=]|\b[a-z0-9_]+\s*=\s*[^\s]{8,}|\b(?:otp|pin|cvv|ssn|cookie|2fa|mfa)\b|verification code|one[ -]time|(?:sk-|gh[pousr]_|github_pat_|xox[baprs]-|AKIA|AIza|eyJ)[\w.-]+|:\/\/[^/\s]+@|[?&][^\s=]+=|[\w+/=-]{32,}|(?:\d[ -]?){13,}/i
const safe = (text) => typeof text === 'string' && text.length <= 2000 && !sensitive.test(text)
const confirmation = /^(?:yes|yes go|go|go ahead|do it|run it|proceed|run|allow|approve|confirm|ok|okay|no|deny|cancel|stop)[.!]?$/i
const validTask = (text) => safe(text) && text.trim() && !confirmation.test(text.trim()) && !/[{}]/.test(text.replace(variable, ''))

function element(tag, text = '', className = '') {
  const node = document.createElement(tag)
  node.className = className
  node.textContent = text
  return node
}

function field(label, value = '') {
  const input = element('textarea')
  input.rows = 2
  input.autocomplete = 'off'
  input.maxLength = 2000
  input.value = value
  input.placeholder = label
  input.setAttribute('aria-label', label)
  return input
}

export function learning({ root, draft, notify }) {
  const picker = element('select')
  picker.setAttribute('aria-label', 'Learning profile')
  for (const name of ['', 'Personal', 'Work']) {
    const option = element('option', name || 'Choose a profile')
    option.value = name
    picker.append(option)
  }
  const panel = element('div')
  const header = element('div', '', 'panel form-panel')
  header.append(
    element('h2', 'Learning on this device'),
    picker,
    element(
      'p',
      'Choose a profile to suggest tasks reviewed successfully twice this session. Only saved preferences and templates stay on this device. Never include secrets.',
      'hint',
    ),
  )
  root.replaceChildren(header, panel)

  const seen = new Map()
  const suggestions = element('div')
  const saved = element('div')
  let data, preference
  const error = (message) => notify(message, true)

  function button(label, action, style = 'soft') {
    const node = element('button', label, style)
    node.type = 'button'
    node.onclick = () => {
      if (root.contains(node)) action()
    }
    return node
  }

  function persist(next) {
    try {
      localStorage.setItem(data.key, JSON.stringify(next))
    } catch {
      error('Could not save changes on this device.')
      return false
    }
    Object.assign(data, next)
    notify('Learning updated on this device.', false)
    return true
  }

  function taskCard(text, index) {
    const suggestion = index === undefined
    const card = element('section', '', 'panel form-panel')
    const template = field('Task template', text)
    card.append(
      element('h3', suggestion ? 'Repeated task · Save for later?' : 'Saved task'),
      template,
      element('p', 'Use {{place}} for a value to fill in each time.', 'hint'),
    )
    const actions = element('div', '', 'button-row')
    actions.append(
      button(suggestion ? 'Save task' : 'Save changes', () => {
        const task = template.value.trim()
        if (!validTask(task)) return error('Enter a task without secrets. Use {{name}} for inputs.')
        const tasks = [...data.tasks]
        if (tasks.some((item, i) => item === task && i !== index)) return error('Task already saved.')
        tasks[index ?? tasks.length] = task
        if (!persist({ tasks, preference: data.preference })) return
        const next = taskCard(task, index ?? tasks.length - 1)
        if (suggestion) {
          card.remove()
          saved.append(next)
        } else card.replaceWith(next)
      }),
    )
    if (suggestion) {
      actions.append(button('Dismiss', () => card.remove(), 'quiet'))
    } else {
      const inputs = new Map()
      for (const [, name] of text.matchAll(variable)) {
        if (inputs.has(name)) continue
        const input = field(name)
        inputs.set(name, input)
        card.append(input)
      }
      actions.append(
        button(
          'Use draft',
          () => {
            if (template.value !== text) return error('Save template changes before reuse.')
            for (const input of inputs.values()) {
              if (!input.value.trim() || !safe(input.value) || /[{}]/.test(input.value))
                return error('Fill in each input without secrets or braces.')
            }
            const goal = text.replace(variable, (_, name) => inputs.get(name).value.trim())
            if (confirmation.test(goal.trim())) return error('Enter a task instead of a confirmation.')
            const command = data.preference ? goal + '\nPreference: ' + data.preference : goal
            if (!safe(command)) return error('Shorten the draft and remove sensitive information.')
            if (!draft(command)) return error('Clear the command before loading a draft.')
            for (const input of inputs.values()) input.value = ''
            notify('Draft ready for review.', false)
          },
          'primary',
        ),
      )
      actions.append(
        button(
          'Delete',
          () => {
            const tasks = data.tasks.filter((_, i) => i !== index)
            if (persist({ tasks, preference: data.preference })) renderTasks()
          },
          'quiet',
        ),
      )
    }
    card.append(actions)
    return card
  }

  function renderTasks() {
    saved.replaceChildren(...data.tasks.map(taskCard))
  }

  function clearSession() {
    seen.clear()
    suggestions.replaceChildren()
    if (data) {
      preference.value = data.preference
      renderTasks()
    }
  }

  picker.onchange = () => {
    data = preference = null
    panel.replaceChildren()
    saved.replaceChildren()
    clearSession()
    root.dispatchEvent(new Event('learning-profile-change', { bubbles: true }))
    if (!['Personal', 'Work'].includes(picker.value)) return
    const key = 'hover.learning.v1.' + picker.value
    try {
      const raw = localStorage.getItem(key)
      const { preference, tasks } = raw === null ? { preference: '', tasks: [] } : JSON.parse(raw)
      if (!safe(preference) || !Array.isArray(tasks) || !tasks.every(validTask)) throw new Error()
      data = { key, preference, tasks }
    } catch {
      return error('Cannot safely load this profile. Its stored data is unchanged.')
    }
    const settings = element('section', '', 'panel form-panel')
    preference = field('Preference for future drafts', data.preference)
    settings.append(
      element('h3', 'Preference for future drafts'),
      preference,
      element('p', 'Added to drafts from saved tasks. Save an empty field to remove it.', 'hint'),
      button('Save preference', () => {
        const value = preference.value.trim()
        if (!safe(value)) return error('Shorten the preference and remove secrets.')
        persist({ preference: value, tasks: data.tasks })
      }),
    )
    renderTasks()
    panel.append(settings, suggestions, saved)
  }

  // The caller supplies only successful, reviewed goals. Never store observations.
  function observe(goal) {
    if (!data || !validTask(goal)) return
    const text = goal.trim()
    if (data.tasks.includes(text)) return
    const count = (seen.get(text) || 0) + 1
    seen.set(text, count)
    if (count === 2) suggestions.append(taskCard(text))
    if (seen.size > 100) seen.delete(seen.keys().next().value)
  }

  return { observe, clearSession }
}
