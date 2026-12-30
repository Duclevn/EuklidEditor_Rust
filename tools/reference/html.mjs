// node html.mjs OUT-FOLDER -   pages as a browser shows them without scripts and without a network: OUT/N.png, 900 wide, at most 6000 tall
import chromium from "./npm/node_modules/@sparticuz/chromium/build/index.js";
import puppeteer from "./npm/node_modules/puppeteer-core/lib/puppeteer/puppeteer-core.js";
import fs from "node:fs";
const out = process.argv[2], files = fs.readFileSync(0, "utf8").split("\n").filter(Boolean);
const browser = await puppeteer.launch({ executablePath: await chromium.executablePath(), headless: "shell", args: ["--no-sandbox", "--disable-gpu", "--headless", "--hide-scrollbars"] });
let next = 0;
await Promise.all([1, 2].map(async () => {
  while (next < files.length) {
    const n = next++; const page = await browser.newPage(); await page.setJavaScriptEnabled(false); await page.setOfflineMode(true); await page.setViewport({ width: 900, height: 900 });
    try {
      await page.setContent(fs.readFileSync(files[n], "utf8"), { timeout: 8000, waitUntil: "domcontentloaded" });
      const h = await Promise.race([page.$eval("html", e => Math.ceil(Math.max(e.scrollHeight, e.getBoundingClientRect().height))), new Promise(r => setTimeout(() => r(900), 4000))]);
      await page.screenshot({ path: `${out}/${n}.png`, clip: { x: 0, y: 0, width: 900, height: Math.min(6000, Math.max(900, h)) }, captureBeyondViewport: true });
    } catch (e) { console.log(n, files[n], String(e.message).slice(0, 100)); }
    await page.close().catch(() => {});
  }
}));
await browser.close(); process.exit(0);
