import { readFile } from "node:fs/promises";
import { createInterface } from "node:readline";
import { chromium } from "playwright";
import { reviewFixture } from "./phase13-review.mjs";

const url = "https://forms.example/hover";
const practice = process.argv.includes("--practice");
const html = practice ? await readFile(new URL("./phase13-window.html", import.meta.url), "utf8") : `<!doctype html>
<title>Hover approval fixture</title>
<div role="group" aria-label="Trip">
  <input aria-label="City" autofocus autocomplete="off">
  <label for="dest">Destination</label>
  <input id="dest" autocomplete="off">
  <input aria-label="Topic" autocomplete="off">
</div>
<a href="/support/${"policy/".repeat(26)}">Support</a>
${"<br>".repeat(250)}`;

const context = await chromium.launchPersistentContext("", {
  channel: "chrome",
  headless: false,
  timeout: 15000,
  offline: true,
  serviceWorkers: "block",
  acceptDownloads: false,
  args: [
    "--use-mock-keychain",
    "--force-renderer-accessibility",
    "--host-resolver-rules=MAP * ~NOTFOUND",
    "--disable-extensions",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-sync",
    "--no-first-run",
  ],
});

let lines, review;
const timer = setTimeout(() => {
  process.exitCode = 1;
  lines?.close();
  void context.close();
}, 40000 - process.uptime() * 1000);

try {
  if (!practice && !process.argv.includes("--focus-only")) review = await reviewFixture();
  context.setDefaultTimeout(5000);
  await context.route("**/*", (route) => {
    const request = route.request();
    if (request.url() !== url || request.method() !== "GET" || !request.isNavigationRequest())
      return route.abort();
    return route.fulfill({
      contentType: "text/html",
      headers: practice ? {} : { "Content-Security-Policy": "default-src 'none'; form-action 'none'" },
      body: html,
    });
  });

  // Chrome can retain native address-bar focus in the startup tab.
  const page = await context.newPage();
  const city = page.getByLabel("City");
  const topic = page.getByLabel("Topic");
  const destination = page.locator("#dest");
  const session = await context.browser().newBrowserCDPSession();
  const { processInfo } = await session.send("SystemInfo.getProcessInfo");
  const pid = processInfo.find((entry) => entry.type === "browser")?.id;
  if (!Number.isSafeInteger(pid) || pid <= 0) throw new Error("Missing Chrome browser PID");

  await page.goto(url);
  if (!practice) await city.click();
  lines = createInterface({ input: process.stdin });
  console.log(JSON.stringify({ pid }));
  for await (const command of lines) {
    if (page.url() !== url) throw new Error("Unexpected navigation");
    if (practice) {
      if (command !== "verify") throw new Error("Unexpected practice command");
      console.log(JSON.stringify({ checked: await page.locator("input:checked").count() }));
    } else if (command.startsWith("{")) {
      const { card, allow } = JSON.parse(command);
      console.log(JSON.stringify(await review.decide(card, allow)));
    } else if (command === "faq") {
      await page.evaluate(() => {
        const faq = document.createElement("a");
        faq.href = "/faq";
        faq.textContent = "FAQ";
        document.querySelector("a").after(faq);
      });
      console.log(JSON.stringify({ added: true }));
    } else if (command === "focus") {
      console.log(JSON.stringify({ focused: await city.evaluate(
        (input) => document.hasFocus() && input === document.activeElement && input.value === ""
      ) }));
    } else if (command === "read") {
      console.log(JSON.stringify({
        city: await city.inputValue(),
        destination: await destination.inputValue(),
        topic: await topic.inputValue(),
      }));
    } else if (command === "scroll") {
      const offscreen = await city.evaluate((input) => {
        window.scrollTo(0, document.body.scrollHeight);
        return input === document.activeElement && input.getBoundingClientRect().bottom < 0;
      });
      console.log(JSON.stringify({ offscreen }));
    } else if (command === "autofill") {
      await topic.evaluate((input) => { input.value = "Travel"; });
      console.log(JSON.stringify({ autofilled: await topic.inputValue() === "Travel" }));
    } else if (command === "replace") {
      await destination.evaluate((input) => input.replaceWith(input.cloneNode(true)));
      console.log(JSON.stringify({ replaced: true }));
    } else if (command === "reset") {
      await page.reload();
      await page.evaluate(() => window.scrollTo(0, 0));
      await city.click();
      console.log(JSON.stringify({ reset: true }));
    } else {
      throw new Error("Unknown fixture command");
    }
  }
} finally {
  clearTimeout(timer);
  lines?.close();
  await Promise.all([context.close(), review?.close()]);
}
