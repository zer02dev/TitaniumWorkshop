// Zrzuty ekranu do README z interfejsu z danymi demo.
//
//   npm run dev                      (w osobnym terminalu)
//   npm run screenshots
//
// Interfejs po angielsku; po polsku: SCREENSHOT_LANG=pl npm run screenshots.
// Dane demo są po angielsku w obu wersjach.
// Używa zainstalowanego Chrome. Inna ścieżka: zmienna CHROME.
// Zapisuje do .github/assets/screenshots/.
import puppeteer from "puppeteer-core";
import { mkdirSync } from "node:fs";

const url = process.env.UI_URL ?? "http://localhost:1420/";
const lang = process.env.SCREENSHOT_LANG === "pl" ? "pl" : "en";
const out = new URL("../.github/assets/screenshots/", import.meta.url).pathname;
const chrome =
  process.env.CHROME ??
  {
    darwin: "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    win32: "C:/Program Files/Google/Chrome/Application/chrome.exe",
  }[process.platform] ??
  "/usr/bin/google-chrome";

mkdirSync(out, { recursive: true });
const browser = await puppeteer.launch({
  executablePath: chrome,
  headless: true,
  defaultViewport: { width: 1440, height: 900, deviceScaleFactor: 2 },
});
const page = await browser.newPage();
// Język interfejsu jest zapisany w localStorage (tak jak w ustawieniach aplikacji).
await page.evaluateOnNewDocument((lang) => localStorage.setItem("ui.lang", lang), lang);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Klika przycisk lub kartę, której tekst zaczyna się od `text`. */
async function clickButton(text) {
  const ok = await page.evaluate((text) => {
    const el = [...document.querySelectorAll("button,[role=tab],a,[role=button]")].find(
      (e) => e.offsetParent !== null && e.textContent.replace(/\s+/g, " ").trim().startsWith(text),
    );
    el?.click();
    return Boolean(el);
  }, text);
  if (!ok) throw new Error(`Nie ma przycisku: ${text}`);
  await sleep(700);
}

/** Klika element z dokładnie takim tekstem (np. kartę planu). */
async function clickText(text) {
  const ok = await page.evaluate((text) => {
    const el = [...document.querySelectorAll("*")].find(
      (e) => e.children.length === 0 && e.offsetParent !== null && e.textContent.trim() === text,
    );
    el?.click();
    return Boolean(el);
  }, text);
  if (!ok) throw new Error(`Nie ma elementu: ${text}`);
  await sleep(700);
}

/** Ukrywa oznaczenie danych demo i ostrzeżenie o konfliktach synchronizacji. */
async function shot(name) {
  await page.evaluate(() => {
    for (const el of document.querySelectorAll("span,div")) {
      if (el.children.length === 0 && /dane demo|demo data/.test(el.textContent)) el.style.visibility = "hidden";
    }
    for (const b of document.querySelectorAll("button")) {
      if (/^(Synchronizacja|Sync)/.test(b.title) || /Konflikty|Conflicts/.test(b.textContent)) b.style.visibility = "hidden";
    }
  });
  await sleep(300);
  await page.screenshot({ path: `${out}${name}.webp`, type: "webp", quality: 92 });
  console.log(`${name}.webp`);
}

await page.goto(url, { waitUntil: "networkidle0" });
await sleep(800);
await shot("overview");
await clickButton("Engine");
// Nazwy kart w obu językach; region i plan to dane demo.
const TABS = {
  tasks: ["Zadania", "Tasks"],
  notes: ["Notatki", "Notes"],
  plans: ["Planowanie", "Planning"],
  parts: ["Części", "Parts"],
  specs: ["Specyfikacje", "Specs"],
  budget: ["Budżet", "Budget"],
  canvas: ["Canvas", "Canvas"],
  files: ["Pliki", "Files"],
};
const THEN = { plans: "Forced induction: turbo or supercharger" };
for (const [name, labels] of Object.entries(TABS)) {
  const tab = labels[lang === "pl" ? 0 : 1];
  const then = THEN[name];
  await clickButton(tab);
  if (then) await clickText(then);
  await shot(name);
}
await browser.close();
