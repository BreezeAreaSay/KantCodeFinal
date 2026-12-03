// Открывает экран «Выезды» с адреса localhost (как у команды на своей машине) и смотрит, какая карта нарисовалась.
import { createRequire } from "node:module";
const require = createRequire("/opt/argentum/node_modules/");
const { chromium } = require("playwright-core");
const exe = "/srv/argentum/users/pivo/.cache/ms-playwright/chromium_headless_shell-1248/chrome-headless-shell-linux64/chrome-headless-shell";
const out = process.argv[2] ?? "/tmp/kant-t137/out/yandex.png";
const BACKEND = process.argv[3] ?? "http://127.0.0.1:8000";
const PATH = process.argv[4] ?? "/visits";
const browser = await chromium.launch({ executablePath: exe, args: ["--no-sandbox"] });
const page = await browser.newPage({ viewport: { width: 1280, height: 800 }, locale: "ru-RU" });
const problems = [], yandex = [];
page.on("console", (m) => { if (m.type() === "error" || m.type() === "warning") problems.push(`console.${m.type()}: ${m.text().slice(0, 300)}`); });
page.on("pageerror", (e) => problems.push(`pageerror: ${String(e).slice(0, 400)}`));
page.on("requestfailed", (r) => { if (/yandex/.test(r.url())) problems.push("failed: " + r.url().replace(/apikey=[^&]+/, "apikey=…").slice(0, 100) + " " + r.failure()?.errorText); });
page.on("response", (r) => { if (/yandex/.test(r.url())) yandex.push(`${r.status()} ${r.url().replace(/apikey=[^&]+/, "apikey=…").slice(0, 110)}`); });
// страница как будто открыта с адреса команды: запросы к нему отдаём с локального сервера
await page.route("http://hackathon.iampiligrim.space/**", async (route) => {
  const url = route.request().url().replace("http://hackathon.iampiligrim.space", BACKEND);
  try { const r = await route.fetch({ url }); await route.fulfill({ response: r }); } catch (e) { await route.abort(); }
});
await page.goto("http://hackathon.iampiligrim.space" + PATH, { waitUntil: "networkidle", timeout: 60000 }).catch((e) => problems.push("goto: " + e));
await page.waitForTimeout(9000);
const state = await page.evaluate(() => ({
  leaflet: document.querySelectorAll(".leaflet-container").length,
  yandexNodes: document.querySelectorAll('[class*="ymaps3"]').length,
  canvases: document.querySelectorAll(".visits__map canvas").length,
  pins: [...document.querySelectorAll(".visits__map .visits__pin")].map((e) => e.textContent),
  rows: document.querySelectorAll(".visits__row").length,
  notes: [...document.querySelectorAll(".visits__notes p")].map((e) => e.textContent),
}));
await page.screenshot({ path: out });
console.log(JSON.stringify({ state, yandex: yandex.slice(0, 12), yandexTotal: yandex.length, problems: problems.slice(0, 10) }, null, 1));
await browser.close();
