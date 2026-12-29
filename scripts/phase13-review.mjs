import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtemp, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'

function bridge() {
  const callbacks = []
  window.decisions = []
  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'confirm' } },
    transformCallback: (cb) => callbacks.push(cb) - 1,
    async invoke(cmd, args) {
      if (cmd === 'plugin:event|listen' && args.event === 'desk' && args.target?.label === 'confirm') {
        window.emitReview = (card) => callbacks[args.handler]({ payload: { kind: 'review', payload: card } })
        return 1
      }
      if (args.op === 'appearance') return { theme: 'light' }
      if (args.op === 'card') return null
      if (args.op === 'review') window.decisions.push(args.data)
    },
  }
}

export async function reviewFixture() {
  const stage = await mkdtemp(join(tmpdir(), 'hover-review-'))
  let browser
  async function close() {
    try {
      await browser?.close()
    } finally {
      await rm(stage, { recursive: true, force: true })
    }
  }

  try {
    const build = fileURLToPath(new URL('./build.mjs', import.meta.url))
    execFileSync(process.execPath, [build, '--stage', stage], { cwd: new URL('../', import.meta.url) })
    browser = await chromium.launch({ channel: 'chrome', headless: true, args: ['--use-mock-keychain', '--disable-background-networking'] })
    const page = await browser.newPage({
      viewport: { width: 424, height: 226 },
      offline: true,
      serviceWorkers: 'block',
    })
    page.setDefaultTimeout(5000)
    const origin = 'https://review.invalid'
    await page.route('**/*', (route) => {
      const url = new URL(route.request().url())
      if (url.origin !== origin || !/^\/[\w.-]+$/.test(url.pathname)) return route.abort()
      return route.fulfill({ path: join(stage, 'dist', url.pathname.slice(1)) })
    })
    await page.addInitScript(bridge)
    await page.goto(origin + '/index.html?surface=confirm')
    await page.waitForFunction(() => !!window.emitReview && !!document.onclick)

    async function decide(card, allow) {
      await page.evaluate((card) => window.emitReview(card), card)
      const details = page.locator('#review-context.expanded')
      assert(await details.isVisible())
      assert.equal(await details.textContent(), card.details)
      const cancel = page.getByRole('button', { name: 'Cancel', exact: true })
      assert(await cancel.evaluate((button) => button === document.activeElement))
      const link = card.req_id === 'link' || card.req_id === 'late'
      assert.equal(await page.locator('#risk-score').innerText(), link ? 'New tab' : 'Form entry')
      assert.equal(await details.evaluate((el) => el.scrollTop), 0)
      assert(await details.evaluate((el) => el.scrollWidth <= el.clientWidth + 1))
      if (card.req_id === 'link') {
        assert(await details.evaluate((el) => el.scrollHeight > el.clientHeight))
        await details.focus()
        await page.keyboard.press('PageDown')
        await page.waitForFunction(() => document.querySelector('#review-context').scrollTop > 0)
      }
      assert.deepEqual(await page.evaluate(() => window.decisions), [])
      const button = allow ? page.getByRole('button', { name: 'Approve once', exact: true }) : cancel
      await button.click()
      const decisions = await page.evaluate(() => window.decisions.splice(0))
      assert.deepEqual(decisions, [{ nonce: card.nonce, allow }])
      return decisions[0]
    }
    return { decide, close }
  } catch (error) {
    await close()
    throw error
  }
}
