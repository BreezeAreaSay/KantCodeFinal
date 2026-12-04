// Снимок страницы: node shot.mjs <url> <png> [ширина] [высота] [full] [js-после-загрузки]
import { createRequire } from "node:module";
const require = createRequire("/opt/argentum/node_modules/");
const { chromium } = require("playwright-core");
const exe = "/srv/argentum/users/pivo/.cache/ms-playwright/chromium_headless_shell-1248/chrome-headless-shell-linux64/chrome-headless-shell";
const [url, out, w = "1440", h = "900", full = "", js = ""] = process.argv.slice(2);
const browser = await chromium.launch({ executablePath: exe, args: ["--no-sandbox"] });
const page = await browser.newPage({ viewport: { width: +w, height: +h }, locale: "ru-RU", deviceScaleFactor: 1 });
const problems = [];
page.on("console", (m) => { if (m.type() === "error") problems.push("console: " + m.text().slice(0, 200)); });
page.on("pageerror", (e) => problems.push("pageerror: " + String(e).slice(0, 300)));
page.on("requestfailed", (r) => problems.push("failed: " + r.url().slice(0, 120)));
await page.goto(url, { waitUntil: "networkidle", timeout: 60000 });
await page.evaluate(() => document.fonts.ready);
if (js) await page.evaluate(js);
await page.waitForTimeout(400);
await page.screenshot({ path: out, fullPage: full === "full" });
console.log(JSON.stringify({ out, problems, height: await page.evaluate(() => document.documentElement.scrollHeight) }));
await browser.close();
