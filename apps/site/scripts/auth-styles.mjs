// Auth and public-page styles, checked from computed CSS rather than markup alone.
import { chromium } from "playwright";

const base = process.env.BASE ?? "http://127.0.0.1:8787";
const failures = [];
const check = (ok, msg) => {
  if (!ok) failures.push(msg);
};

const browser = await chromium.launch({ chromiumSandbox: true });

async function authState(page, path) {
  await page.goto(base + path, { waitUntil: "networkidle" });
  return page.evaluate(() => {
    const auth = document.querySelector(".auth");
    const visible = (el) => el && !el.closest("[hidden]") && getComputedStyle(el).display !== "none";
    const input = [...document.querySelectorAll(".auth input.t")].find(visible);
    const button = [...document.querySelectorAll(".auth button.btn")].find(visible);
    const icon = [...document.querySelectorAll(".auth .eye svg")].find(visible);
    const errors = [...document.querySelectorAll(".auth .err")];
    const panel = [...document.querySelectorAll(".auth .panel")].find(visible) ?? document.querySelector(".auth .panel");
    const panelBox = panel?.getBoundingClientRect();
    const authBox = auth?.getBoundingClientRect();
    const art = document.querySelector(".auth .art");
    return {
      sheets: [...document.querySelectorAll('link[rel="stylesheet"]')].map((l) => l.getAttribute("href") || ""),
      header: Boolean(document.querySelector("header.nav")),
      wrapDisplay: auth ? getComputedStyle(auth).display : "",
      artBg: art ? getComputedStyle(art).backgroundImage : "",
      inputBorder: input ? getComputedStyle(input).borderTopWidth : "",
      inputHeight: input ? getComputedStyle(input).height : "",
      buttonBg: button ? getComputedStyle(button).backgroundColor : "",
      buttonHeight: button ? getComputedStyle(button).height : "",
      iconWidth: icon ? getComputedStyle(icon).width : "",
      visibleErrors: errors.filter((el) => getComputedStyle(el).display !== "none").length,
      panelLeft: panelBox?.left ?? 0,
      authLeft: authBox?.left ?? 0,
      authWidth: authBox?.width ?? 0,
      keep: document.body.innerText.includes("Keep me signed in") || !document.body.innerText.includes("Keep me login"),
      github: [...document.querySelectorAll("[data-github]")].some((b) => !b.hidden && getComputedStyle(b).display !== "none" && !b.closest("[hidden]")),
      google: [...document.querySelectorAll("[data-google]")].some((b) => !b.hidden && getComputedStyle(b).display !== "none" && !b.closest("[hidden]")),
      passkey: [...document.querySelectorAll("button")].some((b) => b.textContent.includes("Passkey") && !b.hidden && getComputedStyle(b).display !== "none"),
      dividerHidden: [...document.querySelectorAll("[data-alt-divider]")].every((el) => el.hidden || getComputedStyle(el).display === "none" || el.closest("[hidden]")),
      fieldGap: (() => {
        const sub = [...document.querySelectorAll(".auth .sub")].find(visible);
        const label = [...document.querySelectorAll(".auth label.f, .auth .legend")].find(visible);
        if (!sub || !label) return 0;
        return label.getBoundingClientRect().top - sub.getBoundingClientRect().bottom;
      })(),
      overflow: document.documentElement.scrollWidth - document.documentElement.clientWidth,
      checkMark: (() => {
        const box = [...document.querySelectorAll(".auth .check input:checked")].find(visible);
        return box ? getComputedStyle(box, "::after").borderLeftWidth || getComputedStyle(box, "::after").width : "";
      })(),
      forgotDelta: (() => {
        const label = document.querySelector("[data-signin-view] .check");
        const forgot = document.querySelector("[data-forgot]");
        if (!label || !forgot || label.closest("[hidden]")) return 0;
        const a = label.getBoundingClientRect();
        const b = forgot.getBoundingClientRect();
        return Math.abs(a.top + a.height / 2 - (b.top + b.height / 2));
      })(),
      claim: document.body.innerText.includes("end-to-end encryption"),
      wordmark: document.querySelector(".auth .home img")?.getAttribute("src") ?? "",
      panelRight: panelBox?.right ?? 0,
      viewport: document.documentElement.clientWidth,
    };
  });
}

for (const width of [1440, 390, 320]) {
  const page = await browser.newPage({ viewport: { width, height: width === 1440 ? 900 : 844 } });
  for (const path of ["/sign-in", "/sign-up"]) {
    const state = await authState(page, path);
    check(state.sheets.some((h) => h.includes("/css/design/auth.css")), `${path} ${width} missing auth.css`);
    check(!state.header, `${path} ${width} still shows the site header`);
    check(state.wrapDisplay === "grid", `${path} ${width} auth layout is ${state.wrapDisplay}`);
    check(state.artBg.includes("radial-gradient") || state.artBg.includes("gradient"), `${path} ${width} art panel background ${state.artBg}`);
    check(parseFloat(state.inputBorder) >= 1, `${path} ${width} input border ${state.inputBorder}`);
    check(parseFloat(state.inputHeight) >= 40, `${path} ${width} input height ${state.inputHeight}`);
    check(state.buttonBg === "rgb(31, 138, 91)", `${path} ${width} button background ${state.buttonBg}`);
    check(parseFloat(state.buttonHeight) >= 40, `${path} ${width} button height ${state.buttonHeight}`);
    check(parseFloat(state.iconWidth) > 0 && parseFloat(state.iconWidth) <= 24, `${path} ${width} icon width ${state.iconWidth}`);
    check(state.visibleErrors === 0, `${path} ${width} shows ${state.visibleErrors} errors on load`);
    check(state.keep, `${path} ${width} still says Keep me login`);
    check(!state.claim, `${path} ${width} still claims end-to-end encryption`);
    check(state.wordmark.includes("lorx-wordmark"), `${path} ${width} wordmark ${state.wordmark}`);
    check(!state.passkey, `${path} ${width} Passkey button is visible`);
    check(!state.google, `${path} ${width} Google button shows before the server offers it`);
    if (!state.github) check(state.dividerHidden, `${path} ${width} divider shows with no provider buttons`);
    if (!state.github && !state.google) check(state.fieldGap >= 20, `${path} ${width} first field sits ${state.fieldGap}px under the subtitle`);
    if (path === "/sign-in") check(state.forgotDelta <= 2, `${path} ${width} Forgot password is off by ${state.forgotDelta}px`);
    check(state.overflow <= 0, `${path} ${width} horizontal overflow ${state.overflow}`);
    if (path === "/sign-in") check(parseFloat(state.checkMark) > 0, `${path} ${width} checked box has no checkmark`);
    if (width <= 390) check(state.panelRight <= state.viewport - 8, `${path} ${width} form runs to ${state.panelRight}`);
    if (width === 1440) {
      const mid = state.authLeft + state.authWidth / 2;
      check(state.panelLeft > mid - 40, `${path} form is not in the right column`);
    }
  }
  await page.close();
}

const nav = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await nav.goto(base + "/benchmarks", { waitUntil: "networkidle" });
const bench = await nav.evaluate(() => ({
  benchCss: [...document.styleSheets].some((s) => (s.href || "").includes("v8-bench")),
  body: document.body.className,
}));
check(bench.benchCss, "benchmarks dropped v8-bench.css");
check(bench.body.includes("v8b"), `benchmarks body class ${bench.body}`);

await nav.click('a[href="/sign-in"]');
await nav.waitForURL("**/sign-in");
await nav.waitForTimeout(400);
const back = await nav.evaluate(() => ({
  authCss: [...document.styleSheets].some((s) => (s.href || "").includes("auth.css")),
  errors: [...document.querySelectorAll(".auth .err")].filter((el) => getComputedStyle(el).display !== "none").length,
  icon: getComputedStyle(document.querySelector(".auth .eye svg")).width,
  header: Boolean(document.querySelector("header.nav")),
}));
check(back.authCss, "sign-in dropped auth.css");
check(back.errors === 0, "sign-in shows errors on load");
check(parseFloat(back.icon) <= 24, `sign-in icon ${back.icon}`);
check(!back.header, "sign-in shows the site header");

await browser.close();
if (failures.length) {
  console.error(failures.join("\n"));
  process.exit(1);
}
console.log("auth style checks passed");
