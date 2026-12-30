// Auth and public-page styles, checked from computed CSS rather than markup alone.
import { chromium } from "playwright";

const base = process.env.BASE ?? "http://127.0.0.1:8787";
const failures = [];
const check = (ok, msg) => {
  if (!ok) failures.push(msg);
};

const browser = await chromium.launch();

async function authState(page, path) {
  await page.goto(base + path, { waitUntil: "networkidle" });
  return page.evaluate(() => {
    const card = document.querySelector(".auth-card");
    const wrap = document.querySelector(".auth-wrap");
    const visible = (el) => el && !el.closest("[hidden]") && getComputedStyle(el).display !== "none";
    const input = [...document.querySelectorAll(".auth-card input.input")].find(visible);
    const button = [...document.querySelectorAll(".auth-card button.btn")].find(visible);
    const icon = [...document.querySelectorAll(".auth-card .eye svg, .auth-card .alt svg")].find(visible);
    const errors = [...document.querySelectorAll(".auth-card .err")];
    const cardBox = card?.getBoundingClientRect();
    const wrapBox = wrap?.getBoundingClientRect();
    return {
      sheets: [...document.querySelectorAll('link[rel="stylesheet"]')].map((l) => l.getAttribute("href") || ""),
      wrapDisplay: wrap ? getComputedStyle(wrap).display : "",
      cardBorder: card ? getComputedStyle(card).borderTopWidth : "",
      cardBg: card ? getComputedStyle(card).backgroundColor : "",
      inputBorder: input ? getComputedStyle(input).borderTopWidth : "",
      inputHeight: input ? getComputedStyle(input).height : "",
      buttonBg: button ? getComputedStyle(button).backgroundColor : "",
      buttonHeight: button ? getComputedStyle(button).height : "",
      iconWidth: icon ? getComputedStyle(icon).width : "",
      visibleErrors: errors.filter((el) => getComputedStyle(el).display !== "none").length,
      cardLeft: cardBox?.left ?? 0,
      wrapLeft: wrapBox?.left ?? 0,
      wrapWidth: wrapBox?.width ?? 0,
      keep: document.body.innerText.includes("Keep me signed in") || !document.body.innerText.includes("Keep me login"),
      github: [...document.querySelectorAll(".auth-card .alt button")].some((b) => b.textContent.includes("GitHub") && !b.hidden && getComputedStyle(b).display !== "none"),
      passkey: [...document.querySelectorAll(".auth-card .alt button")].some((b) => b.textContent.includes("Passkey") && !b.hidden && getComputedStyle(b).display !== "none"),
      dividerHidden: document.querySelector("[data-alt-divider]") ? document.querySelector("[data-alt-divider]").hidden || getComputedStyle(document.querySelector("[data-alt-divider]")).display === "none" : true,
      overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      checkMark: (() => {
        const box = document.querySelector(".auth-card .check input:checked");
        return box ? getComputedStyle(box, "::after").borderRightWidth : "";
      })(),
      forgotDelta: (() => {
        const label = document.querySelector("#signin .check");
        const forgot = document.querySelector("[data-forgot]");
        if (!label || !forgot || label.closest("[hidden]")) return 0;
        const a = label.getBoundingClientRect();
        const b = forgot.getBoundingClientRect();
        return Math.abs((a.top + a.height / 2) - (b.top + b.height / 2));
      })(),
      claim: document.body.innerText.includes("end-to-end encryption"),
      checkBorder: document.querySelector(".auth-card .check") ? getComputedStyle(document.querySelector(".auth-card .check")).borderTopWidth : "0",
      railRight: document.querySelector(".rail-r")?.getBoundingClientRect().left ?? 0,
      cardRight: cardBox?.right ?? 0,
    };
  });
}

for (const width of [1440, 390]) {
  const page = await browser.newPage({ viewport: { width, height: 900 } });
  for (const path of ["/sign-in", "/sign-up"]) {
    const state = await authState(page, path);
    check(state.sheets.some((h) => h.includes("/css/design/auth.css")), `${path} ${width} missing auth.css`);
    check(state.wrapDisplay === "grid", `${path} ${width} auth layout is ${state.wrapDisplay}`);
    check(parseFloat(state.cardBorder) >= 1, `${path} ${width} card border ${state.cardBorder}`);
    check(state.cardBg === "rgb(255, 255, 255)", `${path} ${width} card background ${state.cardBg}`);
    check(parseFloat(state.inputBorder) >= 1, `${path} ${width} input border ${state.inputBorder}`);
    check(parseFloat(state.inputHeight) >= 40, `${path} ${width} input height ${state.inputHeight}`);
    check(state.buttonBg !== "rgba(0, 0, 0, 0)" && state.buttonBg !== "rgb(239, 239, 239)", `${path} ${width} button background ${state.buttonBg}`);
    check(parseFloat(state.buttonHeight) >= 40, `${path} ${width} button height ${state.buttonHeight}`);
    check(parseFloat(state.iconWidth) > 0 && parseFloat(state.iconWidth) <= 24, `${path} ${width} icon width ${state.iconWidth}`);
    check(state.visibleErrors === 0, `${path} ${width} shows ${state.visibleErrors} errors on load`);
    check(state.keep, `${path} ${width} still says Keep me login`);
    check(!state.claim, `${path} ${width} still claims end-to-end encryption`);
    check(parseFloat(state.checkBorder) === 0, `${path} ${width} checkbox row border ${state.checkBorder}`);
    if (path === "/sign-in") {
      check(!state.passkey, `${path} ${width} Passkey button is visible`);
      if (!state.github) check(state.dividerHidden, `${path} ${width} divider shows with no provider buttons`);
      check(state.forgotDelta <= 1, `${path} ${width} Forgot Password is off by ${state.forgotDelta}px`);
    }
    check(state.overflow <= 0, `${path} ${width} horizontal overflow ${state.overflow}`);
    check(parseFloat(state.checkMark) >= 1, `${path} ${width} checked box has no checkmark`);
    if (width === 390) {
      check(state.cardRight < state.railRight - 4, `${path} card right ${state.cardRight} crosses rail ${state.railRight}`);
    }
    if (width === 1440) {
      const mid = state.wrapLeft + state.wrapWidth / 2;
      check(state.cardLeft > mid - 40, `${path} card is not in the form column`);
    }
  }
  await page.close();
}

const nav = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await nav.goto(base + "/sign-in", { waitUntil: "networkidle" });
await nav.click('a[href="/benchmarks"]');
await nav.waitForURL("**/benchmarks");
await nav.waitForTimeout(400);
const bench = await nav.evaluate(() => {
  const stat = document.querySelector(".stat, .stats, .bench-stat, .score");
  const hero = document.querySelector("h1");
  return {
    benchCss: [...document.styleSheets].some((s) => (s.href || "").includes("v8-bench")),
    heroAlign: hero ? getComputedStyle(hero).textAlign : "",
    body: document.body.className,
  };
});
check(bench.benchCss, "client navigation to benchmarks dropped v8-bench.css");
check(bench.body.includes("v8b"), `benchmarks body class ${bench.body}`);

await nav.goto(base + "/benchmarks", { waitUntil: "networkidle" });
await nav.click('a[href="/sign-in"]');
await nav.waitForURL("**/sign-in");
await nav.waitForTimeout(400);
const back = await nav.evaluate(() => ({
  authCss: [...document.styleSheets].some((s) => (s.href || "").includes("auth.css")),
  errors: [...document.querySelectorAll(".auth-card .err")].filter((el) => getComputedStyle(el).display !== "none").length,
  icon: getComputedStyle(document.querySelector(".auth-card .eye svg")).width,
}));
check(back.authCss, "client navigation to sign-in dropped auth.css");
check(back.errors === 0, "sign-in after navigation shows errors on load");
check(parseFloat(back.icon) <= 24, `sign-in icon after navigation ${back.icon}`);

await browser.close();
if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log("auth style checks passed");
