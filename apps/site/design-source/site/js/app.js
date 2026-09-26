/* Lorx app — shared chrome and behaviour for the signed-in product. Load after js/lorx.js.
   Page contract (on <body class="app">):
     data-nav="dashboard|crs|issues|projects|actions"   active app-bar tab
     data-rtab="code|crs|issues|actions|review|settings" active repo tab (needs <div data-slot="repo">)
     data-set="access|rules|secrets|..."                 active settings item (needs <nav data-slot="settings-nav">)
*/
(() => {
  const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const esc = s => String(s).replace(/[&<>"]/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' }[c]));
  const I = (id, cls = '') => `<svg${cls ? ` class="${cls}"` : ''} aria-hidden="true"><use href="#${id}"/></svg>`;
  const body = document.body, D = body.dataset;
  const toast = m => window.lorxToast && lorxToast(m);

  // ?font=urbanist renders the previous type (Urbanist + JetBrains Mono) for before/after comparisons
  if (new URLSearchParams(location.search).get('font') === 'urbanist') {
    body.style.setProperty('--font', "'Urbanist', ui-sans-serif, system-ui, sans-serif");
    body.style.setProperty('--mono', "'JetBrains Mono', ui-monospace, monospace");
    body.style.fontWeight = '500'; body.style.letterSpacing = '0';
  }

  /* ─── app icons ─── */
  const S = (id, d, extra = '') => `<symbol id="${id}" viewBox="0 0 24 24"><path d="${d}" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"${extra}/></symbol>`;
  body.insertAdjacentHTML('afterbegin', `<svg width="0" height="0" style="position:absolute" aria-hidden="true"><defs>
    ${S('d-home', 'M4 10.5 12 4l8 6.5V20H4Z M10 20v-5h4v5')}
    ${S('d-bell', 'M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15ZM10 20.5a2 2 0 0 0 4 0')}
    ${S('d-plus', 'M12 5v14M5 12h14')}
    ${S('d-x', 'M6 6l12 12M18 6 6 18')}
    ${S('d-ok', 'm5 12.5 4.5 4.5L19 7.5')}
    <symbol id="d-issue" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><circle cx="12" cy="12" r="1.8" fill="currentColor"/></symbol>
    <symbol id="d-issue-done" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="m8.5 12.2 2.4 2.4 4.6-4.9" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="d-okc" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="m8.5 12.2 2.4 2.4 4.6-4.9" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="d-fail" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="m9 9 6 6M15 9l-6 6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></symbol>
    <symbol id="d-skip" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M8.5 12h7" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></symbol>
    <symbol id="d-run" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7" opacity=".3"/><path d="M12 3.5a8.5 8.5 0 0 1 8.5 8.5" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><animateTransform attributeName="transform" type="rotate" from="0 12 12" to="360 12 12" dur="1s" repeatCount="indefinite"/></path></symbol>
    <symbol id="d-wait" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-dasharray="3 2.6"/></symbol>
    ${S('d-gear', 'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6ZM12 2.8v2.4M12 18.8v2.4M4.9 4.9l1.7 1.7M17.4 17.4l1.7 1.7M2.8 12h2.4M18.8 12h2.4M4.9 19.1l1.7-1.7M17.4 6.6l1.7-1.7')}
    ${S('d-tag', 'M3.5 12.5V4.5h8l9 9-8 8ZM8 8.2h.01')}
    ${S('d-lock', 'M5 10.5h14v10H5ZM8 10.5V8a4 4 0 0 1 8 0v2.5')}
    ${S('d-copy', 'M8.5 8.5h12v12h-12ZM15.5 8.5V5a1.5 1.5 0 0 0-1.5-1.5H5A1.5 1.5 0 0 0 3.5 5v9A1.5 1.5 0 0 0 5 15.5h3.5')}
    <symbol id="d-bot" viewBox="0 0 24 24"><rect x="4.5" y="7.5" width="15" height="11" rx="3.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M12 7.5V4.5M9 12.5h.01M15 12.5h.01" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></symbol>
    ${S('d-swap', 'M7 4 3.5 7.5 7 11M3.5 7.5h13M17 13l3.5 3.5L17 20M20.5 16.5h-13')}
    ${S('d-logout', 'M15 4h3a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-3M10 16l-4-4 4-4M6 12h10')}
    ${S('d-folder', 'M3.5 6.5A1.5 1.5 0 0 1 5 5h4.5l2 2.5H19a1.5 1.5 0 0 1 1.5 1.5v8.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5Z')}
    ${S('d-file', 'M6.5 3h7.5l4.5 4.5V21h-12ZM14 3v4.5h4.5')}
    ${S('d-clock', 'M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17ZM12 7.5V12l3 2')}
    ${S('d-edit', 'M4 20h4L19 9l-4-4L4 16ZM13.5 6.5l4 4')}
    ${S('d-trash', 'M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13M10 11v5M14 11v5')}
    ${S('d-dots', 'M5 12h.01M12 12h.01M19 12h.01', ' stroke-width="3"')}
    ${S('d-chev-r', 'm9 6 6 6-6 6')}
    ${S('d-chev-d', 'm6 9 6 6 6-6')}
    ${S('d-filter', 'M4 6h16M7 12h10M10 18h4')}
    ${S('d-sort', 'M7 4v16m0 0-3-3m3 3 3-3M17 20V4m0 0-3 3m3-3 3 3')}
    ${S('d-board', 'M4 4.5h4.5v15H4ZM9.75 4.5h4.5v9h-4.5ZM15.5 4.5H20v12h-4.5Z')}
    ${S('d-list', 'M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01')}
    ${S('d-link', 'M10 14a4 4 0 0 0 5.6 0l3-3a4 4 0 0 0-5.6-5.6l-1 1M14 10a4 4 0 0 0-5.6 0l-3 3a4 4 0 0 0 5.6 5.6l1-1')}
    ${S('d-history', 'M3.5 12a8.5 8.5 0 1 0 2.5-6M3.5 4v4h4M12 8v4l3 2')}
    ${S('d-rerun', 'M20 12a8 8 0 1 1-2.3-5.7M20 4v5h-5')}
    ${S('d-stop', 'M7 7h10v10H7Z')}
    ${S('d-download', 'M12 4v11m0 0-4-4m4 4 4-4M5 20h14')}
    ${S('d-eye-off', 'M3 3l18 18M10.6 5.2A9.7 9.7 0 0 1 12 5c6 0 9.5 7 9.5 7a16 16 0 0 1-3 3.9M6.6 6.6A16 16 0 0 0 2.5 12S6 19 12 19a9 9 0 0 0 4.3-1.1M9.9 9.9a3 3 0 0 0 4.2 4.2')}
    ${S('d-shield', 'M12 3 5 6v5.5c0 4.4 3 8 7 9.5 4-1.5 7-5.1 7-9.5V6Z')}
    ${S('d-webhook', 'M9 16.5a4 4 0 1 1-4-4M12 7.5a4 4 0 1 1 4 4.5M15 16.5h-5l3-8.5M19 20.5a4 4 0 0 0 0-8')}
    ${S('d-scale', 'M12 4v16M7 20h10M5 7h14M12 4.5l-1 1.5h2ZM5 7l-3 6.5a3 3 0 0 0 6 0ZM19 7l-3 6.5a3 3 0 0 0 6 0Z')}
    ${S('d-heart', 'M12 20s-7.5-4.6-7.5-10.2A4.3 4.3 0 0 1 12 7.2a4.3 4.3 0 0 1 7.5 2.6C19.5 15.4 12 20 12 20Z')}
    ${S('d-book-open', 'M12 6.5C10.3 5 7.8 4.5 4 4.5v13c3.8 0 6.3.5 8 2 1.7-1.5 4.2-2 8-2v-13c-3.8 0-6.3.5-8 2ZM12 6.5v13')}
    ${S('d-sparkle', 'M12 3.5 13.8 10 20.5 12l-6.7 2L12 20.5 10.2 14 3.5 12l6.7-2Z')}
    ${S('d-template', 'M4 4h16v6H4ZM4 13h7v7H4ZM14 13h6v7h-6Z')}
    ${S('d-key', 'M8 11a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM11 12l9-9m-4 4 3 3m-5-1 2 2')}
    ${S('d-user-plus', 'M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7ZM2.5 20c.8-3.5 3.4-5.5 6.5-5.5s5.7 2 6.5 5.5M19 8v6M16 11h6')}
    ${S('d-mail', 'M3 5h18v14H3ZM4 7l8 6 8-6')}
    ${S('d-milestone', 'M12 3v18M12 4h7l-2 3 2 3h-7')}
    ${S('d-cycle', 'M20 12a8 8 0 0 1-14.3 4.9M4 12a8 8 0 0 1 14.3-4.9M18 3v4.5h-4.5M6 21v-4.5h4.5')}
    ${S('d-agent', 'M12 3.5l1.5 3.5 3.5 1.5-3.5 1.5L12 13.5 10.5 10 7 8.5 10.5 7ZM18 14l.8 2 2 .8-2 .8-.8 2-.8-2-2-.8 2-.8ZM6.5 15l.6 1.4 1.4.6-1.4.6-.6 1.4-.6-1.4L4.5 17l1.4-.6Z')}
    <symbol id="d-mark" viewBox="0 0 48 48"><g fill="none" stroke="currentColor" stroke-linecap="round"><path d="M40 17A18 18 0 1 0 31 40.6" stroke-width="3.2"/><path d="M17 11v19a6 6 0 0 0 6 6h13" stroke-width="4"/></g><circle cx="17" cy="11" r="4.2" fill="currentColor"/><circle cx="37" cy="36" r="4.6" fill="currentColor"/></symbol>
    <symbol id="s-todo" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-dasharray="2.4 1.8"/></symbol>
    <symbol id="s-prog" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 4.5a3.5 3.5 0 0 1 0 7Z" fill="currentColor"/></symbol>
    <symbol id="s-rev" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 4.5a3.5 3.5 0 1 1-3.5 3.5H8Z" fill="currentColor"/></symbol>
    <symbol id="s-done" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6.75" fill="currentColor"/><path d="m5.3 8.2 1.8 1.8 3.6-3.8" fill="none" stroke="var(--surface)" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
    <symbol id="s-back" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-dasharray="1 2.2" stroke-linecap="round"/></symbol>
  </defs></svg>`);

  const brand = `<svg viewBox="0 0 48 48" fill="none" aria-hidden="true"><path d="M40 17A18 18 0 1 0 31 40.6" stroke="var(--accent)" stroke-width="2.6" stroke-linecap="round"/><path d="M17 11v19a6 6 0 0 0 6 6h13" stroke="var(--accent)" stroke-width="3.4" stroke-linecap="round"/><path d="M17 21c0 5.5 4 8 10 8" stroke="var(--accent)" stroke-width="2.6" stroke-linecap="round"/><circle cx="17" cy="11" r="3.6" fill="var(--accent)"/><circle cx="37" cy="36" r="4.2" fill="var(--accent)"/></svg>`;
  const ME = '../assets/people/men-32.jpg';

  /* ─── app bar ─── */
  const NAV = [['dashboard', 'Dashboard', 'dashboard.html', 'd-home'], ['crs', 'Change requests', 'change-requests.html', 'i-cr'], ['issues', 'Issues', 'issues.html', 'd-issue'], ['projects', 'Projects', 'projects.html', 'i-doc'], ['actions', 'Actions', 'actions.html', 'i-actions']];
  const barSlot = $('[data-slot="appbar"]');
  if (barSlot) barSlot.outerHTML = `<a class="skip" href="#main">Skip to content</a>
  <header class="appbar" data-od-id="app-bar"><div class="appbar-row">
    <a href="dashboard.html" class="brand" aria-label="Lorx dashboard">${brand}Lorx</a>
    <nav class="app-links" aria-label="Main">${NAV.map(([k, t, h, ic]) => `<a href="${h}"${D.nav === k ? ' aria-current="page"' : ''}>${I(ic)}<span>${t}</span></a>`).join('')}</nav>
    <button class="cmdk" data-open-pal>${I('i-search')}Search or jump to<kbd>⌘K</kbd></button>
    <div class="tools">
      <div class="dd"><button class="btn btn-dark btn-sm new-btn" data-dd="m-new" aria-expanded="false" aria-haspopup="menu">${I('d-plus')}New</button>
        <div class="menu" id="m-new" role="menu" hidden>
          <a href="#" role="menuitem" data-modal="new-repo">${I('i-repo')}<span>Repository<small>Empty, or import with a mirror push</small></span></a>
          <a href="issues.html?new" role="menuitem">${I('d-issue')}<span>Issue</span></a>
          <a href="compare.html" role="menuitem">${I('i-cr')}<span>Change request</span></a>
          <a href="agents.html?new" role="menuitem">${I('d-bot')}<span>Agent session<small>Scoped workspace and token</small></span></a>
          <div class="sep"></div>
          <a href="workflows.html" role="menuitem">${I('d-template')}<span>Workflow from a template</span></a>
          <a href="settings-runners.html?register" role="menuitem">${I('i-runner')}<span>Register a runner</span></a>
        </div></div>
      <div class="dd"><button class="icon-btn" data-dd="m-notif" aria-label="Notifications, 4 unread" aria-expanded="false">${I('d-bell')}<span class="dot"></span></button>
        <div class="menu" id="m-notif" hidden style="min-width:340px">
          <div class="menu-h">Notifications</div>
          <a href="change-request.html">${I('i-review')}<span>anna requested your review on #42<small>lorx/lorx · 12m</small></span></a>
          <a href="run.html?fail">${I('d-fail')}<span>ci failed on runner-images<small>test (macos) · 34m</small></span></a>
          <a href="change-request.html">${I('d-bot')}<span>An agent opened #45 for LX-131<small>needs your approval · 1h</small></span></a>
          <a href="issue.html">${I('d-issue')}<span>LX-123 moved to In Review<small>from #42</small></span></a>
          <div class="sep"></div>
          <div style="display:flex;gap:4px"><a href="inbox.html" style="justify-content:center;flex:1">Open inbox</a><button class="mi" data-mark-read style="justify-content:center;color:var(--muted);flex:1">Mark all read</button></div>
        </div></div>
      <button class="icon-btn theme-btn" data-theme-btn aria-label="Switch theme"><svg class="sun" viewBox="0 0 24 24" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"><circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/></g></svg><svg class="moon" viewBox="0 0 24 24" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/></svg></button>
      <div class="dd"><button data-dd="m-me" aria-label="Your account" aria-expanded="false" style="border-radius:50%;margin-left:4px"><img class="me" src="${ME}" width="128" height="128" alt="" /></button>
        <div class="menu" id="m-me" hidden>
          <div class="menu-h">Signed in as hallelx2</div>
          <a href="profile.html">${I('i-users')}<span>Your profile</span></a><a href="inbox.html">${I('d-bell')}<span>Inbox</span></a><a href="agents.html">${I('d-agent')}<span>Agent sessions</span></a>
          <a href="org.html">${I('i-repo')}<span>lorx organisation</span></a>
          <a href="settings-account.html#keys">${I('i-key')}<span>Tokens and SSH keys</span></a>
          <a href="settings-account.html">${I('d-gear')}<span>Settings</span></a>
          <button class="mi" data-open-keys>${I('d-dots')}<span>Keyboard shortcuts</span></button>
          <div class="sep"></div>
          <a href="index.html">${I('d-logout')}<span>Sign out</span></a>
        </div></div>
    </div></div></header>`;

  /* ─── repo header ─── */
  const RTABS = [['code', 'Code', 'repo.html', 'i-code'], ['crs', 'Change requests', 'change-requests.html', 'i-cr', 4], ['issues', 'Issues', 'issues.html', 'd-issue', 12], ['actions', 'Actions', 'actions.html', 'i-actions'], ['review', 'Review', 'settings-rules.html#review', 'i-review'], ['settings', 'Settings', 'settings-general.html', 'd-gear']];
  const [RO, RN] = (new URLSearchParams(location.search).get('repo') || D.repo || 'lorx/lorx').split('/');
  const repoSlot = $('[data-slot="repo"]');
  if (repoSlot) repoSlot.outerHTML = `<div class="rhead" data-od-id="repo-header"><div class="wrap">
    <div class="rhead-top">
      <div class="rname">${RO === 'lorx' ? `<span class="av">${I('d-mark')}</span>` : `<img src="${ME}" alt="" style="width:28px;height:28px;border-radius:8px;object-fit:cover" />`}<a href="org.html" class="own">${esc(RO)}</a><span class="sl">/</span><a href="repo.html"><b>${esc(RN)}</b></a><span class="lb">${D.private ? 'Private' : 'Public'}</span></div>
      <div class="rhead-acts">
        <button class="btn btn-ghost btn-xs" data-watch>${I('i-eye')}<span>Watch</span></button>
        <button class="btn btn-ghost btn-xs" data-fork>${I('i-fork')}Fork <span class="muted">${D.empty ? 0 : 18}</span></button>
        <button class="btn btn-ghost btn-xs" data-star-repo aria-pressed="false">${I('i-star')}<span>Star</span> <span class="muted" data-star-n>${D.empty ? 0 : 212}</span></button>
        <div class="dd"><button class="btn btn-dark btn-xs" data-dd="m-clone" aria-expanded="false">${I('i-code')}Clone${I('d-chev-d')}</button>
          <div class="menu" id="m-clone" hidden style="min-width:400px;padding:14px">
            <div class="seg2" role="tablist" data-clone-tabs style="margin-bottom:12px"><button role="tab" aria-selected="true" data-v="https://lorx.dev/lorx/lorx.git">HTTPS</button><button role="tab" aria-selected="false" data-v="git@lorx.dev:lorx/lorx.git">SSH</button><button role="tab" aria-selected="false" data-v="bit clone lorx/lorx">bit</button></div>
            <div style="display:flex;gap:8px"><input class="inp mono" readonly data-clone-v value="https://lorx.dev/lorx/lorx.git" aria-label="Clone URL" /><button class="icon-btn sm" data-copy-from="[data-clone-v]" aria-label="Copy" style="box-shadow:inset 0 0 0 1px var(--line);width:40px;height:40px">${I('d-copy')}</button></div>
            <p class="muted" style="font-size:12.5px;margin-top:10px">It's plain git. Any client works; bit adds CI and review before you push.</p>
          </div></div>
      </div>
    </div>
    <nav class="rtabs" aria-label="Repository">${RTABS.map(([k, t, h, ic, n]) => `<a href="${h}"${D.rtab === k ? ' aria-current="page"' : ''}>${I(ic)}${t}${n && !D.empty ? `<span class="n">${n}</span>` : ''}</a>`).join('')}</nav>
  </div></div>`;

  /* ─── settings nav ─── */
  const SETS = [['Repository'], ['general', 'General', 'settings-general.html', 'd-gear'], ['access', 'Access', 'settings-access.html', 'i-users'], ['rules', 'Branch and review rules', 'settings-rules.html', 'd-shield'],
    ['CI and automation'], ['secrets', 'Secrets and variables', 'settings-secrets.html', 'd-key'], ['workflows', 'Workflows', 'workflows.html', 'd-template'], ['runners', 'Runners', 'settings-runners.html', 'i-runner'], ['hooks', 'Webhooks', 'settings-webhooks.html', 'd-webhook'],
    ['Agents'], ['agents', 'Agent access', 'settings-access.html#agents', 'd-bot'], ['sessions', 'Agent sessions', 'agents.html', 'd-agent']];
  const setSlot = $('[data-slot="settings-nav"]');
  if (setSlot) setSlot.outerHTML = `<nav class="snav sticky" aria-label="Settings">${SETS.map(([k, t, h, ic]) => t ? `<a href="${h}"${D.set === k ? ' aria-current="page"' : ''}>${I(ic)}${t}</a>` : `<div class="grp">${k}</div>`).join('')}</nav>`;

  /* ─── palette, modals, toast ─── */
  body.insertAdjacentHTML('beforeend', `
  <dialog class="pal" id="pal" aria-label="Search or jump to">
    <div class="pal-in">${I('i-search')}<label for="pq" class="sr-only">Search</label><input id="pq" placeholder="Search repositories, issues, change requests or commands" autocomplete="off" /></div>
    <div class="pal-list" data-pal-list></div>
    <div class="pal-foot"><span><kbd>↑</kbd> <kbd>↓</kbd> move</span><span><kbd>↵</kbd> open</span><span><kbd>esc</kbd> close</span><span style="margin-left:auto"><kbd>?</kbd> shortcuts</span></div>
  </dialog>
  <dialog class="modal" id="keys" aria-labelledby="keys-t">
    <div class="modal-h"><h2 id="keys-t">Keyboard shortcuts</h2><button class="icon-btn sm" data-close aria-label="Close">${I('d-x')}</button></div>
    <div class="modal-b"><div class="keys">
      <div><span>Search or jump to</span><span><kbd class="k">⌘</kbd><kbd class="k">K</kbd></span></div>
      <div><span>Search</span><span><kbd class="k">/</kbd></span></div>
      <div><span>Go to dashboard</span><span><kbd class="k">g</kbd><kbd class="k">d</kbd></span></div>
      <div><span>Go to code</span><span><kbd class="k">g</kbd><kbd class="k">r</kbd></span></div>
      <div><span>Go to change requests</span><span><kbd class="k">g</kbd><kbd class="k">c</kbd></span></div>
      <div><span>Go to issues</span><span><kbd class="k">g</kbd><kbd class="k">i</kbd></span></div>
      <div><span>Go to actions</span><span><kbd class="k">g</kbd><kbd class="k">a</kbd></span></div>
      <div><span>Go to projects</span><span><kbd class="k">g</kbd><kbd class="k">p</kbd></span></div>
      <div><span>Go to inbox</span><span><kbd class="k">g</kbd><kbd class="k">n</kbd></span></div>
      <div><span>Search everything</span><span><kbd class="k">g</kbd><kbd class="k">s</kbd></span></div>
      <div><span>New issue</span><span><kbd class="k">c</kbd></span></div>
      <div><span>Switch theme</span><span><kbd class="k">t</kbd></span></div>
    </div></div>
  </dialog>
  <dialog class="modal" id="new-repo" aria-labelledby="nr-t">
    <form method="dialog" data-new-repo novalidate>
      <div class="modal-h"><h2 id="nr-t">New repository</h2><button type="button" class="icon-btn sm" data-close aria-label="Close">${I('d-x')}</button></div>
      <div class="modal-b">
        <div style="display:grid;grid-template-columns:150px minmax(0,1fr);gap:10px;align-items:end">
          <div class="field"><label for="nr-o">Owner</label><select id="nr-o" class="sel"><option>hallelx2</option><option>lorx</option><option>design</option></select></div>
          <div class="field"><label for="nr-n">Name</label><input id="nr-n" class="inp" placeholder="my-project" autocomplete="off" /></div>
        </div>
        <p class="err-t" data-nr-err hidden>Use letters, numbers, dots, dashes or underscores.</p>
        <div class="field"><label for="nr-d">Description <span class="muted" style="font-weight:400">optional</span></label><input id="nr-d" class="inp" /></div>
        <div class="field"><span class="lbl">Visibility</span>
          <label class="check"><input type="radio" name="vis" checked /><span>Public<small>Anyone can see and clone it.</small></span></label>
          <label class="check"><input type="radio" name="vis" /><span>Private<small>Only people and agents you give access.</small></span></label></div>
        <div class="field"><span class="lbl">Start with</span>
          <label class="check"><input type="checkbox" checked /><span>A README</span></label>
          <label class="check"><input type="checkbox" checked /><span><code>.lorx/ci.yml</code> from a template<small>You can change it in Workflows.</small></span></label></div>
        <p class="muted" style="font-size:13px">Importing? Create it empty, then <code>git push --mirror https://lorx.dev/owner/name.git</code>.</p>
      </div>
      <div class="modal-f"><button type="button" class="btn btn-ghost btn-s" data-close>Cancel</button><button class="btn btn-dark btn-s" value="ok">Create repository</button></div>
    </form>
  </dialog>`);
  if (!$('.toast')) body.insertAdjacentHTML('beforeend', '<div class="toast" role="status" aria-live="polite"></div>');

  /* ─── theme ─── */
  const root = document.documentElement, tb = $('[data-theme-btn]');
  const lbl = () => tb && tb.setAttribute('aria-label', root.dataset.theme === 'dark' ? 'Switch to light mode' : 'Switch to dark mode');
  const flip = () => { root.dataset.theme = root.dataset.theme === 'dark' ? 'light' : 'dark'; try { localStorage.setItem('lorx-theme', root.dataset.theme); } catch (e) {} lbl(); };
  tb && tb.addEventListener('click', flip); lbl();

  /* ─── menus ─── */
  const closeMenus = () => { $$('.menu').forEach(x => x.hidden = true); $$('[data-dd]').forEach(x => x.setAttribute('aria-expanded', false)); };
  document.addEventListener('click', e => {
    const b = e.target.closest('[data-dd]');
    if (b) { e.stopPropagation(); const m = document.getElementById(b.dataset.dd), open = m.hidden; closeMenus(); m.hidden = !open; b.setAttribute('aria-expanded', open); return; }
    if (!e.target.closest('.menu')) closeMenus();
  });
  document.addEventListener('click', e => {
    if (e.target.closest('[data-mark-read]')) { $('.icon-btn .dot')?.remove(); closeMenus(); toast('All notifications marked as read.'); }
    const mo = e.target.closest('[data-modal]'); if (mo) { e.preventDefault(); closeMenus(); document.getElementById(mo.dataset.modal)?.showModal(); }
    if (e.target.closest('[data-close]')) e.target.closest('dialog')?.close();
    if (e.target.closest('[data-open-keys]')) { closeMenus(); $('#keys').showModal(); }
    if (e.target.tagName === 'DIALOG' && e.target.classList.contains('modal')) e.target.close();
  });

  /* ─── repo header actions ─── */
  document.addEventListener('click', e => {
    const s = e.target.closest('[data-star-repo]');
    if (s) { const on = s.getAttribute('aria-pressed') !== 'true', n = $('[data-star-n]', s); s.setAttribute('aria-pressed', on); $('span', s).textContent = on ? 'Starred' : 'Star'; n.textContent = +n.textContent + (on ? 1 : -1); s.classList.toggle('btn-dark', on); s.classList.toggle('btn-ghost', !on); }
    const w = e.target.closest('[data-watch]');
    if (w) { const on = w.classList.toggle('on'); $('span', w).textContent = on ? 'Watching' : 'Watch'; toast(on ? 'You will be notified about everything in lorx/lorx.' : 'Back to participating and mentions.'); }
    if (e.target.closest('[data-fork]')) toast('Forking lorx/lorx to hallelx2/lorx…');
    const ct = e.target.closest('[data-clone-tabs] button');
    if (ct) { $$('[data-clone-tabs] button').forEach(x => x.setAttribute('aria-selected', x === ct)); $('[data-clone-v]').value = ct.dataset.v; }
  });

  /* ─── copy ─── */
  const copy = async (text, what = 'Copied.') => { try { await navigator.clipboard.writeText(text); } catch (_) {} toast(what); };
  document.addEventListener('click', e => {
    const c = e.target.closest('[data-copy]'); if (c) copy(c.dataset.copy, c.dataset.copyMsg || 'Copied to clipboard.');
    const cf = e.target.closest('[data-copy-from]'); if (cf) copy($(cf.dataset.copyFrom).value, 'Copied to clipboard.');
  });

  /* ─── generic widgets ─── */
  // underline / segmented tabs that swap panels: <div data-utabs> buttons[aria-controls]
  $$('[data-utabs]').forEach(list => {
    const tabs = $$('[role="tab"]', list);
    tabs.forEach(t => t.addEventListener('click', () => {
      tabs.forEach(x => { x.setAttribute('aria-selected', x === t); const p = x.getAttribute('aria-controls'); if (p) document.getElementById(p).hidden = x !== t; });
      if (t.dataset.hash) history.replaceState(null, '', '#' + t.dataset.hash);
    }));
    const want = location.hash.slice(1); const hit = tabs.find(t => t.dataset.hash === want); if (hit) hit.click();
  });
  document.addEventListener('click', e => {
    const sw = e.target.closest('.switch'); if (sw) { const on = sw.getAttribute('aria-checked') !== 'true'; sw.setAttribute('aria-checked', on); if (sw.dataset.msg) toast(sw.dataset.msg.split('|')[on ? 0 : 1]); }
    const f = e.target.closest('[data-fold]'); if (f) { const d = f.closest('.diff'); d.classList.toggle('folded'); f.setAttribute('aria-expanded', !d.classList.contains('folded')); }
    const st = e.target.closest('.lstep > button'); if (st) { const s = st.parentElement; s.classList.toggle('open'); st.setAttribute('aria-expanded', s.classList.contains('open')); }
    const r = e.target.closest('.react'); if (r) { const on = r.classList.toggle('on'); const m = r.textContent.match(/(\D*)(\d+)/); if (m) r.textContent = m[1] + (+m[2] + (on ? 1 : -1)); }
  });
  document.addEventListener('keydown', e => { if ((e.key === 'Enter' || e.key === ' ') && e.target.classList?.contains('switch')) { e.preventDefault(); e.target.click(); } });

  // new repository
  const nr = $('[data-new-repo]');
  nr && nr.addEventListener('submit', e => {
    const n = $('#nr-n'), ok = /^[\w.-]{1,100}$/.test(n.value.trim());
    n.setAttribute('aria-invalid', !ok); $('[data-nr-err]').hidden = ok;
    if (!ok) { e.preventDefault(); n.focus(); return; }
    const full = `${$('#nr-o').value}/${n.value.trim()}`; toast(`Created ${full}.`); nr.reset(); setTimeout(() => location.href = `repo-new.html?repo=${encodeURIComponent(full)}`, 500);
  });

  /* ─── command palette ─── */
  const pal = $('#pal'), pq = $('#pq'), plist = $('[data-pal-list]');
  const REPOS = ['lorx/lorx', 'lorx/runner-images', 'hallelx2/bit-demo', 'lorx/docs', 'lorx/review-rules', 'hallelx2/dotfiles', 'lorx/microvm-snapshots', 'design/lorx-web', 'lorx/gix-bench', 'runner-crew/firecracker-images', 'lorx/nats-bridge', 'lorx/ci-importer'];
  const ITEMS = [
    { g: 'Pages', t: 'Dashboard', i: 'd-home', h: 'dashboard.html', k: 'g d' }, { g: 'Pages', t: 'Code · lorx/lorx', i: 'i-code', h: 'repo.html', k: 'g r' },
    { g: 'Pages', t: 'Change requests', i: 'i-cr', h: 'change-requests.html', k: 'g c' }, { g: 'Pages', t: 'Issues', i: 'd-issue', h: 'issues.html', k: 'g i' },
    { g: 'Pages', t: 'Projects', i: 'i-doc', h: 'projects.html', k: 'g p' }, { g: 'Pages', t: 'Actions', i: 'i-actions', h: 'actions.html', k: 'g a' },
    { g: 'Pages', t: 'Workflows and templates', i: 'd-template', h: 'workflows.html' }, { g: 'Pages', t: 'Secrets and variables', i: 'd-key', h: 'settings-secrets.html' },
    { g: 'Pages', t: 'Access and collaborators', i: 'i-users', h: 'settings-access.html' }, { g: 'Pages', t: 'Branch and review rules', i: 'd-shield', h: 'settings-rules.html' },
    { g: 'Pages', t: 'Inbox', i: 'd-bell', h: 'inbox.html', k: 'g n' }, { g: 'Pages', t: 'Search everything', i: 'i-search', h: 'search.html', k: 'g s' }, { g: 'Pages', t: 'Open a change request', i: 'i-cr', h: 'compare.html' }, { g: 'Pages', t: 'Releases', i: 'd-tag', h: 'releases.html' },
    { g: 'Pages', t: 'Your settings', i: 'd-gear', h: 'settings-account.html' }, { g: 'Pages', t: 'Access tokens', i: 'd-lock', h: 'settings-account.html#tokens' }, { g: 'Pages', t: 'lorx organisation settings', i: 'd-shield', h: 'settings-org.html' }, { g: 'Pages', t: 'Sign in bit on a device', i: 'i-terminal', h: 'device.html' }, { g: 'Pages', t: 'Agent sessions', i: 'd-agent', h: 'agents.html' }, { g: 'Pages', t: 'Runners', i: 'i-runner', h: 'settings-runners.html' },
    { g: 'Pages', t: 'Webhooks', i: 'd-webhook', h: 'settings-webhooks.html' }, { g: 'Pages', t: 'Repository settings', i: 'd-gear', h: 'settings-general.html' }, { g: 'Pages', t: 'Your profile', i: 'i-users', h: 'profile.html' }, { g: 'Pages', t: 'lorx organisation', i: 'd-mark', h: 'org.html' },
    ...REPOS.map(r => ({ g: 'Repositories', t: r, i: 'i-repo', h: 'repo.html' })),
    { g: 'Issues', t: 'LX-123 · Plan jobs from needs', i: 'd-issue', h: 'issue.html' }, { g: 'Issues', t: 'LX-127 · bit ci check error messages', i: 'd-issue', h: 'issue.html' }, { g: 'Issues', t: 'LX-131 · Retry failed leases', i: 'd-issue', h: 'issue.html' },
    { g: 'Change requests', t: '#42 · actions: plan the job graph from needs', i: 'i-cr', h: 'change-request.html' }, { g: 'Change requests', t: '#45 · retry failed leases with backoff', i: 'i-cr', h: 'change-request.html' },
    { g: 'Runs', t: 'ci #318 · feat/dag', i: 'i-actions', h: 'run.html' }, { g: 'Runs', t: 'ci #317 · main · failed', i: 'd-fail', h: 'run.html?fail' },
    { g: 'Commands', t: 'New repository', i: 'd-plus', act: () => $('#new-repo').showModal() }, { g: 'Commands', t: 'New issue', i: 'd-plus', h: 'issues.html?new', k: 'c' },
    { g: 'Commands', t: 'Switch theme', i: 'd-gear', act: flip, k: 't' }, { g: 'Commands', t: 'Keyboard shortcuts', i: 'd-dots', act: () => $('#keys').showModal(), k: '?' },
  ];
  let sel = 0, cur = [];
  const renderPal = () => {
    const q = pq.value.trim().toLowerCase();
    cur = ITEMS.filter(x => (x.g + ' ' + x.t).toLowerCase().includes(q)).slice(0, 15);
    if (q) cur.push({ g: 'Search', t: `Search everything for “${pq.value.trim()}”`, i: 'i-search', h: `search.html?q=${encodeURIComponent(pq.value.trim())}` });
    sel = Math.min(sel, Math.max(cur.length - 1, 0));
    let g = '';
    plist.innerHTML = cur.length ? cur.map((x, i) => `${x.g !== g ? `<div class="grp">${esc(g = x.g)}</div>` : ''}<a href="${x.h || '#'}" data-i="${i}" aria-selected="${i === sel}">${I(x.i)}${esc(x.t)}${x.k ? `<code>${esc(x.k)}</code>` : ''}</a>`).join('') : '<p style="padding:20px;color:var(--muted)">No results.</p>';
    plist.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
  };
  const openPal = () => { closeMenus(); pq.value = ''; sel = 0; renderPal(); pal.showModal(); pq.focus(); };
  const choose = i => { const x = cur[i]; if (!x) return; pal.close(); x.act ? x.act() : (location.href = x.h); };
  document.addEventListener('click', e => { if (e.target.closest('[data-open-pal]')) openPal(); });
  pq.addEventListener('input', () => { sel = 0; renderPal(); });
  pq.addEventListener('keydown', e => {
    if (e.key === 'ArrowDown') { e.preventDefault(); sel = Math.min(sel + 1, cur.length - 1); renderPal(); }
    if (e.key === 'ArrowUp') { e.preventDefault(); sel = Math.max(sel - 1, 0); renderPal(); }
    if (e.key === 'Enter') { e.preventDefault(); choose(sel); }
  });
  plist.addEventListener('click', e => { const a = e.target.closest('[data-i]'); if (a) { e.preventDefault(); choose(+a.dataset.i); } });
  pal.addEventListener('click', e => { if (e.target === pal) pal.close(); });

  /* ─── keyboard ─── */
  let gPending = 0;
  const GO = { s: 'search.html', n: 'inbox.html', d: 'dashboard.html', r: 'repo.html', c: 'change-requests.html', i: 'issues.html', a: 'actions.html', p: 'projects.html' };
  document.addEventListener('keydown', e => {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'k') { e.preventDefault(); pal.open ? pal.close() : openPal(); return; }
    if (e.key === 'Escape') closeMenus();
    const typing = /INPUT|TEXTAREA|SELECT/.test(document.activeElement.tagName) || document.activeElement.isContentEditable || $('dialog[open]');
    if (typing || e.metaKey || e.ctrlKey || e.altKey) return;
    if (gPending && GO[e.key]) { location.href = GO[e.key]; return; }
    gPending = 0;
    if (e.key === 'g') { gPending = 1; setTimeout(() => gPending = 0, 900); }
    else if (e.key === '/') { e.preventDefault(); openPal(); }
    else if (e.key === '?') { $('#keys').showModal(); }
    else if (e.key === 't') flip();
    else if (e.key === 'c') location.href = 'issues.html?new';
  });

  window.LorxApp = { $, $$, esc, I, toast, copy, closeMenus, ME };
})();
