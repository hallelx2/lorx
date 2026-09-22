/* Lorx — shared behaviour: chrome injection, tabs, accordions, forms, reveal. Same system as the Bank W. site. */
(() => {
  const qs = (s, r = document) => r.querySelector(s);
  const qsa = (s, r = document) => [...r.querySelectorAll(s)];
  const page = document.body.dataset.page || '';

  /* ─── icon sprite ─── */
  const sprite = `<svg width="0" height="0" style="position:absolute" aria-hidden="true"><defs>
    <symbol id="i-chev" viewBox="0 0 24 24"><path d="m6 9 6 6 6-6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-arrow" viewBox="0 0 24 24"><path d="M7 17 17 7M8 7h9v9" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-right" viewBox="0 0 24 24"><path d="M5 12h14m-6-6 6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-check" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10" fill="currentColor" opacity=".16"/><path d="m7.5 12.3 3 3 6-6.3" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-dash" viewBox="0 0 24 24"><path d="M8 12h8" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></symbol>
    <symbol id="i-swap" viewBox="0 0 24 24"><path d="M7 4v16m0 0-3-3m3 3 3-3M17 20V4m0 0-3 3m3-3 3 3" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-rings" viewBox="0 0 400 400"><g fill="none" stroke="currentColor" stroke-width="1.4"><circle cx="200" cy="200" r="40"/><circle cx="200" cy="200" r="70"/><circle cx="200" cy="200" r="100"/><circle cx="200" cy="200" r="130"/><circle cx="200" cy="200" r="160"/><circle cx="200" cy="200" r="190"/></g></symbol>
    <symbol id="i-dollar" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><circle cx="12" cy="12" r="9"/><path d="M14.6 9.2c-.4-.9-1.4-1.4-2.6-1.4-1.5 0-2.6.8-2.6 2s1.1 1.6 2.6 1.9 2.7.8 2.7 2.1-1.2 2.1-2.7 2.1c-1.3 0-2.4-.6-2.8-1.6M12 6.5v11"/></g></symbol>
    <symbol id="i-send" viewBox="0 0 24 24"><path d="M17 17 7 7m0 9V7h9M5 21h14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-globe" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3Z"/></g></symbol>
    <symbol id="i-card" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><rect x="3" y="5.5" width="18" height="13" rx="3"/><path d="M3 10h18M7 15h4"/></g></symbol>
    <symbol id="i-chart" viewBox="0 0 24 24"><path d="M4 19h16M7 16v-5m5 5V7m5 9v-8" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></symbol>
    <symbol id="i-shield" viewBox="0 0 24 24"><path d="M12 3 5 6v5.5c0 4.4 3 8 7 9.5 4-1.5 7-5.1 7-9.5V6Zm-3 9 2 2 4-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-lock" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><rect x="5" y="10" width="14" height="10" rx="2.5"/><path d="M8 10V7.5a4 4 0 0 1 8 0V10"/></g></symbol>
    <symbol id="i-key" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><circle cx="8" cy="15" r="4"/><path d="m11 12 9-9m-4 4 3 3m-5-1 2 2"/></g></symbol>
    <symbol id="i-eye" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><path d="M2.5 12S6 5 12 5s9.5 7 9.5 7-3.5 7-9.5 7-9.5-7-9.5-7Z"/><circle cx="12" cy="12" r="3"/></g></symbol>
    <symbol id="i-cloud" viewBox="0 0 24 24"><path d="M7 18a4.5 4.5 0 0 1-.6-9A6 6 0 0 1 18 9.5a4.3 4.3 0 0 1-.5 8.5Z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></symbol>
    <symbol id="i-users" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><circle cx="9" cy="8" r="3.5"/><path d="M2.5 20c.8-3.5 3.4-5.5 6.5-5.5s5.7 2 6.5 5.5M16 4.8a3.5 3.5 0 0 1 0 6.4M18 14.8c1.8.7 3 2.5 3.5 5.2"/></g></symbol>
    <symbol id="i-bolt" viewBox="0 0 24 24"><path d="M13 3 5 13.5h6L10 21l8-10.5h-6Z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></symbol>
    <symbol id="i-doc" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M6 3h8l4 4v14H6Z"/><path d="M14 3v4h4M9 12h6M9 16h6"/></g></symbol>
    <symbol id="i-code" viewBox="0 0 24 24"><path d="m8 7-5 5 5 5m8-10 5 5-5 5m-3-12-2 14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-chat" viewBox="0 0 24 24"><path d="M4 5h16v11H9l-5 4Z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></symbol>
    <symbol id="i-mail" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><rect x="3" y="5" width="18" height="14" rx="3"/><path d="m4 7 8 6 8-6"/></g></symbol>
    <symbol id="i-search" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/></g></symbol>
    <symbol id="i-download" viewBox="0 0 24 24"><path d="M12 4v11m0 0-4-4m4 4 4-4M5 20h14" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="i-pin" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><path d="M12 21s7-6.2 7-11.5a7 7 0 0 0-14 0C5 14.8 12 21 12 21Z"/><circle cx="12" cy="9.5" r="2.5"/></g></symbol>
    <symbol id="i-apple" viewBox="0 0 24 24"><path fill="currentColor" d="M16.4 12.6c0-2.4 2-3.6 2.1-3.7-1.1-1.7-2.9-1.9-3.5-1.9-1.5-.2-2.9.9-3.7.9s-1.9-.9-3.2-.8c-1.6 0-3.1 1-4 2.4-1.7 3-.4 7.4 1.2 9.8.8 1.2 1.8 2.5 3 2.4 1.2 0 1.7-.8 3.1-.8s1.9.8 3.2.8 2.1-1.2 2.9-2.4c.9-1.3 1.3-2.7 1.3-2.7s-2.4-1-2.4-4ZM14 5.5c.7-.8 1.1-1.9 1-3-1 0-2.1.7-2.8 1.5-.6.7-1.2 1.8-1 2.9 1 .1 2.1-.6 2.8-1.4Z"/></symbol>
    <symbol id="i-play" viewBox="0 0 24 24"><path fill="currentColor" d="M4 2.8v18.4c0 .6.7 1 1.2.7L21 13.1c.5-.3.5-1 0-1.3L5.2 2.1C4.7 1.8 4 2.2 4 2.8Zm2 2.6 8.3 6.6L6 18.6Z"/></symbol>
    <symbol id="i-x" viewBox="0 0 24 24"><path fill="currentColor" d="M17.8 3h3.1l-6.8 7.7L22 21h-6.2l-4.9-6.3L5.3 21H2.2l7.2-8.3L1.8 3h6.4l4.4 5.8Zm-1.1 16.2h1.7L7.4 4.7H5.6Z"/></symbol>
    <symbol id="i-in" viewBox="0 0 24 24"><path fill="currentColor" d="M4.5 3a2 2 0 1 1 0 4 2 2 0 0 1 0-4ZM3 8.5h3V21H3Zm5 0h2.9v1.7c.6-1 1.9-2 3.8-2 3.3 0 4.3 2 4.3 5.3V21h-3v-6.8c0-1.7-.3-3-2-3s-2.5 1.3-2.5 3V21H8Z"/></symbol>
    <symbol id="i-ig" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.8"><rect x="3.5" y="3.5" width="17" height="17" rx="5"/><circle cx="12" cy="12" r="4"/><circle cx="17.2" cy="6.8" r=".6" fill="currentColor"/></g></symbol>

    <symbol id="i-repo" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M5 4.5A1.5 1.5 0 0 1 6.5 3H19v15H6.5A1.5 1.5 0 0 0 5 19.5v-15Z"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M5 19.5A1.5 1.5 0 0 0 6.5 21H19v-3M9 7h6"/></symbol>
    <symbol id="i-branch" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="19" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="18" cy="7" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M6 7v10M18 9c0 5-12 3-12 8"/></symbol>
    <symbol id="i-merge" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="19" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="18" cy="15" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M6 7v10M6 7c0 5 6 8 10 8"/></symbol>
    <symbol id="i-commit" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="12" cy="12" r="3.5"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M3 12h5.5M15.5 12H21"/></symbol>
    <symbol id="i-cr" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="19" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="18" cy="19" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M6 7v10M18 17V9a3 3 0 0 0-3-3h-4m0 0 2.5-2.5M11 6l2.5 2.5"/></symbol>
    <symbol id="i-actions" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="5" cy="6" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="5" cy="18" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="19" cy="12" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M7 6h3.5a2 2 0 0 1 2 2v8a2 2 0 0 0 2 2M7 18h3.5M12.5 12H17"/></symbol>
    <symbol id="i-review" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M4 5h11v8H8.5L5 16v-3H4Z"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M13 17.5l2.2 2.2 4.3-4.7"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M7.5 8.5h4M7.5 10.5h2.5"/></symbol>
    <symbol id="i-runner" viewBox="0 0 24 24"><rect fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" x="3.5" y="4" width="17" height="6" rx="1.5"/><rect fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" x="3.5" y="14" width="17" height="6" rx="1.5"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M7 7h.01M7 17h.01M11 7h6M11 17h6"/></symbol>
    <symbol id="i-sandbox" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M12 2.8 20 7.3v9.4l-8 4.5-8-4.5V7.3Z"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M12 7.5l4 2.25v4.5L12 16.5l-4-2.25v-4.5Z"/></symbol>
    <symbol id="i-terminal" viewBox="0 0 24 24"><rect fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" x="2.5" y="4" width="19" height="16" rx="2.5"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="m7 9.5 3 2.5-3 2.5M12.5 15H17"/></symbol>
    <symbol id="i-star" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="m12 3.5 2.6 5.3 5.9.9-4.3 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.3-4.1 5.9-.9Z"/></symbol>
    <symbol id="i-fork" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="18" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="12" cy="19" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M6 7v1.5a3 3 0 0 0 3 3h6a3 3 0 0 0 3-3V7M12 11.5V17"/></symbol>
    <symbol id="i-mirror" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M4 8h13l-3-3M20 16H7l3 3"/></symbol>
    <symbol id="i-github" viewBox="0 0 24 24"><path fill="currentColor" d="M12 2.5a9.5 9.5 0 0 0-3 18.5c.5.1.7-.2.7-.5v-1.7c-2.7.6-3.2-1.2-3.2-1.2-.4-1.1-1.1-1.4-1.1-1.4-.9-.6.1-.6.1-.6 1 .1 1.5 1 1.5 1 .9 1.5 2.3 1.1 2.9.8.1-.6.3-1.1.6-1.3-2.1-.2-4.4-1.1-4.4-4.8 0-1 .4-1.9 1-2.6-.1-.3-.4-1.2.1-2.6 0 0 .8-.3 2.6 1a9 9 0 0 1 4.8 0c1.8-1.3 2.6-1 2.6-1 .5 1.4.2 2.3.1 2.6.6.7 1 1.6 1 2.6 0 3.7-2.3 4.6-4.4 4.8.3.3.6.9.6 1.8v2.6c0 .3.2.6.7.5A9.5 9.5 0 0 0 12 2.5Z"/></symbol>
  </defs></svg>`;
  document.body.insertAdjacentHTML('afterbegin', sprite);

  /* ─── brand mark ─── */
  const mark = `<svg viewBox="0 0 48 48" fill="none" aria-hidden="true">
    <path d="M40 17A18 18 0 1 0 31 40.6" stroke="var(--accent)" stroke-width="2.6" stroke-linecap="round"/>
    <path d="M17 11v19a6 6 0 0 0 6 6h13" stroke="var(--accent)" stroke-width="3.4" stroke-linecap="round"/>
    <path d="M17 21c0 5.5 4 8 10 8" stroke="var(--accent)" stroke-width="2.6" stroke-linecap="round"/>
    <circle cx="17" cy="11" r="3.6" fill="var(--accent)"/><circle cx="37" cy="36" r="4.2" fill="var(--accent)"/></svg>`;

  /* ─── nav ─── */
  const links = [['about', 'About', 'about.html'], ['product', 'Product', 'product.html'], ['pricing', 'Pricing', 'pricing.html'], ['company', 'Company', 'company.html'], ['docs', 'Docs', 'docs.html']];
  const navSlot = qs('[data-slot="nav"]');
  if (navSlot) {
    navSlot.outerHTML = `<a class="skip" href="#main">Skip to content</a>
    <header class="nav" data-od-id="topnav"><div class="container nav-row">
      <a href="index.html" class="brand" aria-label="Lorx home">${mark}Lorx</a>
      <nav class="nav-links" id="nav-links" aria-label="Primary">${links.map(([k, l, h]) => `<a href="${h}"${k === page ? ' aria-current="page"' : ''}>${l}</a>`).join('')}</nav>
      <div class="nav-cta"><button class="theme-btn" type="button" data-theme-toggle aria-label="Switch to dark mode" data-od-id="theme-toggle"><svg class="sun" viewBox="0 0 24 24" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/></g></svg><svg class="moon" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/></svg></button><a href="register.html#signin" class="signin">Sign in</a><a href="register.html" class="btn btn-accent btn-sm" data-od-id="nav-register">Get started</a>
      <button class="menu-btn" aria-label="Open menu" aria-expanded="false" aria-controls="nav-links"><svg width="20" height="20" viewBox="0 0 24 24" aria-hidden="true"><path d="M4 8h16M4 16h16" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"/></svg></button></div>
    </div></header>`;
    const nav = qs('.nav'), menu = qs('.menu-btn');
    menu.addEventListener('click', () => { const o = nav.classList.toggle('menu-open'); menu.setAttribute('aria-expanded', o); menu.setAttribute('aria-label', o ? 'Close menu' : 'Open menu'); });
    // theme: explicit choice persists; otherwise follow the OS setting live
    const root = document.documentElement, tbtn = qs('[data-theme-toggle]');
    const label = () => tbtn.setAttribute('aria-label', root.dataset.theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode');
    const setTheme = (t, save) => {
      root.classList.add('theme-switching'); root.dataset.theme = t; label();
      if (save) try { localStorage.setItem('lorx-theme', t); } catch (e) {}
      setTimeout(() => root.classList.remove('theme-switching'), 350);
    };
    if (!root.dataset.theme) root.dataset.theme = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
    label();
    tbtn.addEventListener('click', () => setTheme(root.dataset.theme === 'dark' ? 'light' : 'dark', true));
    matchMedia('(prefers-color-scheme: dark)').addEventListener('change', e => { let saved = null; try { saved = localStorage.getItem('lorx-theme'); } catch (_) {} if (!saved) setTheme(e.matches ? 'dark' : 'light', false); });
    const onScroll = () => nav.classList.toggle('scrolled', scrollY > 10);
    addEventListener('scroll', onScroll, { passive: true }); onScroll();
  }

  /* ─── footer ─── */
  const footSlot = qs('[data-slot="footer"]');
  if (footSlot) {
    const col = (t, items) => `<div class="foot-col"><h4>${t}</h4><ul>${items.map(([l, h]) => `<li><a href="${h}">${l}</a></li>`).join('')}</ul></div>`;
    footSlot.outerHTML = `<footer class="footer" data-od-id="footer"><div class="container">
      <div class="foot-top">
        <div class="foot-about"><a href="index.html" class="brand">${mark}Lorx</a>
          <p>The code forge built on plain git — with an actions engine, an automatic review engine and bit, a Rust CLI.</p>
          <form class="newsletter" novalidate data-newsletter><label for="nl-email" class="sr-only">Email for product updates</label><input id="nl-email" type="email" placeholder="Your email for product news" autocomplete="email"><button class="btn btn-accent btn-sm" type="submit">Subscribe</button></form>
          <p class="nl-msg" role="status"></p></div>
        ${col('Product', [['Git hosting', 'product.html#hosting'], ['Actions engine', 'product.html#actions'], ['Review engine', 'product.html#review'], ['bit CLI', 'product.html#bit'], ['Lorx for Teams', 'product.html#teams']])}
        ${col('Company', [['About us', 'about.html'], ['Careers', 'company.html#careers'], ['Press kit', 'company.html#press'], ['Contact', 'company.html#contact']])}
        ${col('Resources', [['Docs', 'docs.html'], ['Guides', 'docs.html#guides'], ['Security', 'about.html#security'], ['Pricing', 'pricing.html']])}
        ${col('Open source', [['Install bit', 'index.html#bit'], ['Source code', 'https://github.com/hallelx2/lorx'], ['Sign in', 'register.html#signin'], ['Create an account', 'register.html']])}
      </div>
      <div class="foot-bottom"><span>© 2026 Lorx · Apache-2.0</span>
        <div class="socials"><a href="https://github.com/hallelx2/lorx" aria-label="Lorx source on GitHub"><svg><use href="#i-github"/></svg></a><a href="#" aria-label="Lorx on X"><svg><use href="#i-x"/></svg></a><a href="#" aria-label="Lorx on LinkedIn"><svg><use href="#i-in"/></svg></a></div>
      </div>
      <p class="foot-legal">Lorx is open source under the Apache-2.0 licence. git is a trademark of Software Freedom Conservancy; Lorx is not affiliated with it.</p>
    </div></footer><div class="toast" role="status" aria-live="polite"></div>`;
  }

  /* ─── toast ─── */
  let toastT;
  const toast = msg => { const t = qs('.toast'); if (!t) return; t.textContent = msg; t.classList.add('show'); clearTimeout(toastT); toastT = setTimeout(() => t.classList.remove('show'), 3200); };
  window.lorxToast = toast;

  /* ─── validation ─── */
  const emailOk = v => /^[^\s@]+@[^\s@]+\.[^\s@]{2,}$/.test(v.trim());
  const validateField = el => {
    const v = el.type === 'checkbox' ? el.checked : el.value.trim();
    let ok = true;
    if (el.required && !v) ok = false;
    else if (el.type === 'email' && v && !emailOk(v)) ok = false;
    else if (el.minLength > 0 && v && v.length < el.minLength) ok = false;
    else if (el.pattern && v && !new RegExp(`^(?:${el.pattern})$`).test(v)) ok = false;
    else if (el.dataset.match && v !== qs(el.dataset.match).value) ok = false;
    el.setAttribute('aria-invalid', !ok);
    el.closest('.field-wrap')?.classList.toggle('invalid', !ok);
    return ok;
  };
  const validate = scope => { const fields = qsa('input, select, textarea', scope).filter(e => !e.disabled && e.closest('[hidden]') === null); const res = fields.map(validateField); const first = fields[res.indexOf(false)]; if (first) first.focus(); return !first; };
  window.lorxValidate = validate;
  document.addEventListener('input', e => { if (e.target.getAttribute('aria-invalid') === 'true') validateField(e.target); });

  qsa('[data-newsletter]').forEach(f => f.addEventListener('submit', e => {
    e.preventDefault(); const i = qs('input', f), m = f.nextElementSibling;
    if (emailOk(i.value)) { m.textContent = `Thanks, product news will go to ${i.value.trim()}.`; i.value = ''; }
    else { m.textContent = 'Enter a valid email address.'; i.focus(); }
  }));

  qsa('form[data-validate]').forEach(f => f.addEventListener('submit', e => {
    e.preventDefault();
    if (!validate(f)) return;
    const ok = f.dataset.success; if (ok) toast(ok);
    f.dispatchEvent(new CustomEvent('valid-submit'));
    if (f.dataset.reset !== undefined) f.reset();
  }));

  /* ─── accordions: single open ─── */
  qsa('[data-accordion]').forEach(group => {
    const items = qsa(':scope > *', group);
    items.forEach(item => qs('button', item).addEventListener('click', () => {
      const wasOpen = item.classList.contains('open');
      items.forEach(i => { i.classList.remove('open'); qs('button', i).setAttribute('aria-expanded', false); });
      if (!wasOpen || group.dataset.accordion === 'always') { item.classList.add('open'); qs('button', item).setAttribute('aria-expanded', true); }
    }));
  });

  /* ─── tabs: [data-tabs] buttons with aria-controls ─── */
  qsa('[data-tabs]').forEach(list => {
    const tabs = qsa('[role="tab"]', list);
    const select = t => tabs.forEach(x => { const on = x === t; x.setAttribute('aria-selected', on); x.tabIndex = on ? 0 : -1; const p = document.getElementById(x.getAttribute('aria-controls')); if (p) p.hidden = !on; });
    tabs.forEach((t, i) => {
      t.addEventListener('click', () => select(t));
      t.addEventListener('keydown', e => { const d = e.key === 'ArrowRight' ? 1 : e.key === 'ArrowLeft' ? -1 : 0; if (d) { const n = tabs[(i + d + tabs.length) % tabs.length]; n.focus(); select(n); } });
    });
  });

  /* ─── reveal on scroll ─── */
  const io = 'IntersectionObserver' in window ? new IntersectionObserver(es => es.forEach(e => { if (e.isIntersecting) { e.target.classList.add('in'); io.unobserve(e.target); } }), { rootMargin: '0px 0px -8% 0px' }) : null;
  qsa('.reveal').forEach(el => io ? io.observe(el) : el.classList.add('in'));

  /* ─── terminal player: Warp-style blocks, typed commands, staggered output ───
     LorxTerm.mount(el, { scenes, keep, cwd }) → { play(i), queue(list) }
     scene: { cmd, branch, status: [kind, text], dur, lines: [{ k, i, l, r }] } */
  const tesc = s => String(s).replace(/[&<>]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;' }[c]));
  const tmd = s => tesc(s).replace(/\*\*(.+?)\*\*/g, '<b>$1</b>').replace(/`(.+?)`/g, '<span class="hl">$1</span>');
  const branchIco = '<svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="6" cy="5" r="2" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="6" cy="19" r="2" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="18" cy="7" r="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="M6 7v10M18 9c0 5-12 3-12 8" fill="none" stroke="currentColor" stroke-width="2"/></svg>';
  window.LorxTerm = {
    mount(el, o) {
      const body = el.querySelector('.term-body'), reduce = matchMedia('(prefers-reduced-motion: reduce)').matches;
      const keep = o.keep || 2, cwd = o.cwd || '~/lorx';
      let token = 0;
      const wait = ms => new Promise(r => setTimeout(r, reduce ? 0 : ms));
      const fit = () => body.classList.toggle('over', body.scrollHeight > body.clientHeight + 2);
      const idle = () => { body.querySelector('.term-idle')?.remove(); body.insertAdjacentHTML('beforeend', '<div class="term-idle"><span class="caret"></span></div>'); fit(); };
      async function run(sc, me) {
        body.querySelector('.term-idle')?.remove();
        const b = document.createElement('div'); b.className = 'tb running';
        b.innerHTML = `<div class="tb-head"><span class="tb-path">${tesc(sc.cwd || cwd)}</span>${sc.branch ? `<span class="tb-branch">${branchIco}${tesc(sc.branch)}</span>` : ''}<span class="tb-status"><span class="spin"></span>running</span></div><div class="tb-cmd"><span class="t"></span><span class="caret"></span></div>`;
        body.append(b);
        [...body.querySelectorAll('.tb')].slice(0, -keep).forEach(x => x.remove());
        const t = b.querySelector('.t');
        for (const ch of sc.cmd) { if (me !== token) return false; t.textContent += ch; await wait(34 + Math.random() * 30); }
        await wait(260); if (me !== token) return false;
        b.querySelector('.caret').remove();
        if (sc.lines?.length) {
          const out = document.createElement('div'); out.className = 'tb-out'; b.append(out);
          for (const ln of sc.lines) {
            if (me !== token) return false;
            const tag = ln.i && ln.i.length > 2;
            out.insertAdjacentHTML('beforeend', `<div class="tl ${ln.k || ''}"><span class="i${tag ? ' tag' : ''}">${tesc(ln.i || '')}</span><span class="l">${tmd(ln.l || '')}</span><span class="r">${tesc(ln.r || '')}</span></div>`);
            fit(); await wait(ln.d || 170);
          }
        }
        const [k, txt] = sc.status || ['ok', 'done'];
        const st = b.querySelector('.tb-status'); st.className = 'tb-status ' + k;
        st.innerHTML = `${k === 'ok' ? '✓' : k === 'err' ? '✕' : '!'} ${tesc(txt)}${sc.dur ? ` <span class="tb-dur">${tesc(sc.dur)}</span>` : ''}`;
        b.classList.remove('running');
        return true;
      }
      const api = {
        async play(i) { const me = ++token; if (await run(o.scenes[i], me)) idle(); },
        async queue(list, gap = 900) { const me = ++token; for (const i of list) { if (!(await run(o.scenes[i], me))) return; await wait(gap); } idle(); },
        render(list) { token++; body.innerHTML = ''; list.forEach(i => { const sc = o.scenes[i], k = (sc.status || ['ok'])[0]; body.insertAdjacentHTML('beforeend', `<div class="tb"><div class="tb-head"><span class="tb-path">${tesc(sc.cwd || cwd)}</span>${sc.branch ? `<span class="tb-branch">${branchIco}${tesc(sc.branch)}</span>` : ''}<span class="tb-status ${k}">${k === 'ok' ? '✓' : '!'} ${tesc((sc.status || [0, 'done'])[1])}${sc.dur ? ` <span class="tb-dur">${tesc(sc.dur)}</span>` : ''}</span></div><div class="tb-cmd">${tesc(sc.cmd)}</div>${sc.lines?.length ? `<div class="tb-out">${sc.lines.map(ln => `<div class="tl ${ln.k || ''}"><span class="i${ln.i && ln.i.length > 2 ? ' tag' : ''}">${tesc(ln.i || '')}</span><span class="l">${tmd(ln.l || '')}</span><span class="r">${tesc(ln.r || '')}</span></div>`).join('')}</div>` : ''}</div>`); }); idle(); },
      };
      return api;
    },
  };

  /* ─── showcase framing (same contract as bank-w-landing.html):
     ?shot hides scrollbars and shows reveal content; &anchor=<id>&y=<px> pins an element at a viewport offset ─── */
  const sp = new URLSearchParams(location.search);
  if (sp.has('shot')) {
    document.documentElement.classList.add('shot');
    qsa('.reveal').forEach(el => el.classList.add('in'));
    const pin = () => { const el = sp.get('anchor') && document.getElementById(sp.get('anchor')); if (el) window.scrollTo({ top: el.getBoundingClientRect().top + window.scrollY - Number(sp.get('y') || 0), behavior: 'instant' }); };
    (document.fonts ? document.fonts.ready : Promise.resolve()).then(pin);
  }
})();
