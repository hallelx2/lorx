/* Lorx for iPhone — shared runtime.
   Builds the device (frame, status bar, Dynamic Island, tab bar), and owns the behaviour every screen shares:
   large-title collapse, push and pop transitions, sheets with drag to dismiss, banners, pull to refresh,
   segmented controls, and the Live Activity that follows ci #319 from screen to screen. */
(() => {
  const SPRITE = `<symbol id="i-code" viewBox="0 0 24 24"><path d="m8 7-5 5 5 5m8-10 5 5-5 5m-3-12-2 14" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="i-chat" viewBox="0 0 24 24"><path d="M4 5h16v11H9l-5 4Z" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linejoin="round"/></symbol>
<symbol id="i-search" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><circle cx="11" cy="11" r="7"/><path d="m20 20-4-4"/></g></symbol>
<symbol id="i-repo" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M5 4.5A1.5 1.5 0 0 1 6.5 3H19v15H6.5A1.5 1.5 0 0 0 5 19.5v-15Z"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M5 19.5A1.5 1.5 0 0 0 6.5 21H19v-3M9 7h6"/></symbol>
<symbol id="i-branch" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="19" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="18" cy="7" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M6 7v10M18 9c0 5-12 3-12 8"/></symbol>
<symbol id="i-merge" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="19" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="18" cy="15" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M6 7v10M6 7c0 5 6 8 10 8"/></symbol>
<symbol id="i-commit" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="12" cy="12" r="3.5"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M3 12h5.5M15.5 12H21"/></symbol>
<symbol id="i-cr" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="19" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="18" cy="19" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M6 7v10M18 17V9a3 3 0 0 0-3-3h-4m0 0 2.5-2.5M11 6l2.5 2.5"/></symbol>
<symbol id="i-actions" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="5" cy="6" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="5" cy="18" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="19" cy="12" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M7 6h3.5a2 2 0 0 1 2 2v8a2 2 0 0 0 2 2M7 18h3.5M12.5 12H17"/></symbol>
<symbol id="i-review" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M4 5h11v8H8.5L5 16v-3H4Z"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M13 17.5l2.2 2.2 4.3-4.7"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M7.5 8.5h4M7.5 10.5h2.5"/></symbol>
<symbol id="i-terminal" viewBox="0 0 24 24"><rect fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" x="2.5" y="4" width="19" height="16" rx="2.5"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="m7 9.5 3 2.5-3 2.5M12.5 15H17"/></symbol>
<symbol id="i-star" viewBox="0 0 24 24"><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="m12 3.5 2.6 5.3 5.9.9-4.3 4.1 1 5.8-5.2-2.7-5.2 2.7 1-5.8-4.3-4.1 5.9-.9Z"/></symbol>
<symbol id="i-fork" viewBox="0 0 24 24"><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="6" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="18" cy="5" r="2"/><circle fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" cx="12" cy="19" r="2"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M6 7v1.5a3 3 0 0 0 3 3h6a3 3 0 0 0 3-3V7M12 11.5V17"/></symbol>
<symbol id="i-eye" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><path d="M2.5 12S6 5 12 5s9.5 7 9.5 7-3.5 7-9.5 7-9.5-7-9.5-7Z"/><circle cx="12" cy="12" r="3"/></g></symbol>
<symbol id="i-users" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><circle cx="9" cy="8" r="3.5"/><path d="M2.5 20c.8-3.5 3.4-5.5 6.5-5.5s5.7 2 6.5 5.5M16 4.8a3.5 3.5 0 0 1 0 6.4M18 14.8c1.8.7 3 2.5 3.5 5.2"/></g></symbol>
<symbol id="i-doc" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><path d="M6 3h8l4 4v14H6Z"/><path d="M14 3v4h4M9 12h6M9 16h6"/></g></symbol>
<symbol id="i-shield" viewBox="0 0 24 24"><path d="M12 3 5 6v5.5c0 4.4 3 8 7 9.5 4-1.5 7-5.1 7-9.5V6Zm-3 9 2 2 4-4" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="i-runner" viewBox="0 0 24 24"><rect fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" x="3.5" y="4" width="17" height="6" rx="1.5"/><rect fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" x="3.5" y="14" width="17" height="6" rx="1.5"/><path fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round" d="M7 7h.01M7 17h.01M11 7h6M11 17h6"/></symbol>
<symbol id="i-play" viewBox="0 0 24 24"><path fill="currentColor" d="M4 2.8v18.4c0 .6.7 1 1.2.7L21 13.1c.5-.3.5-1 0-1.3L5.2 2.1C4.7 1.8 4 2.2 4 2.8Zm2 2.6 8.3 6.6L6 18.6Z"/></symbol>
<symbol id="i-right" viewBox="0 0 24 24"><path d="M5 12h14m-6-6 6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="i-chev" viewBox="0 0 24 24"><path d="m6 9 6 6 6-6" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="i-lock" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><rect x="5" y="10" width="14" height="10" rx="2.5"/><path d="M8 10V7.5a4 4 0 0 1 8 0V10"/></g></symbol>
<symbol id="i-key" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"><circle cx="8" cy="15" r="4"/><path d="m11 12 9-9m-4 4 3 3m-5-1 2 2"/></g></symbol>
<symbol id="i-globe" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c2.5 2.6 3.8 5.6 3.8 9s-1.3 6.4-3.8 9c-2.5-2.6-3.8-5.6-3.8-9S9.5 5.6 12 3Z"/></g></symbol>
<symbol id="i-pin" viewBox="0 0 24 24"><g fill="none" stroke="currentColor" stroke-width="1.6"><path d="M12 21s7-6.2 7-11.5a7 7 0 0 0-14 0C5 14.8 12 21 12 21Z"/><circle cx="12" cy="9.5" r="2.5"/></g></symbol>
<symbol id="d-home" viewBox="0 0 24 24"><path d="M4 10.5 12 4l8 6.5V20H4Z M10 20v-5h4v5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-bell" viewBox="0 0 24 24"><path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15ZM10 20.5a2 2 0 0 0 4 0" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-plus" viewBox="0 0 24 24"><path d="M12 5v14M5 12h14" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-x" viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-ok" viewBox="0 0 24 24"><path d="m5 12.5 4.5 4.5L19 7.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-gear" viewBox="0 0 24 24"><path d="M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6ZM12 2.8v2.4M12 18.8v2.4M4.9 4.9l1.7 1.7M17.4 17.4l1.7 1.7M2.8 12h2.4M18.8 12h2.4M4.9 19.1l1.7-1.7M17.4 6.6l1.7-1.7" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-tag" viewBox="0 0 24 24"><path d="M3.5 12.5V4.5h8l9 9-8 8ZM8 8.2h.01" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-lock" viewBox="0 0 24 24"><path d="M5 10.5h14v10H5ZM8 10.5V8a4 4 0 0 1 8 0v2.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-copy" viewBox="0 0 24 24"><path d="M8.5 8.5h12v12h-12ZM15.5 8.5V5a1.5 1.5 0 0 0-1.5-1.5H5A1.5 1.5 0 0 0 3.5 5v9A1.5 1.5 0 0 0 5 15.5h3.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-swap" viewBox="0 0 24 24"><path d="M7 4 3.5 7.5 7 11M3.5 7.5h13M17 13l3.5 3.5L17 20M20.5 16.5h-13" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-logout" viewBox="0 0 24 24"><path d="M15 4h3a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2h-3M10 16l-4-4 4-4M6 12h10" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-folder" viewBox="0 0 24 24"><path d="M3.5 6.5A1.5 1.5 0 0 1 5 5h4.5l2 2.5H19a1.5 1.5 0 0 1 1.5 1.5v8.5A1.5 1.5 0 0 1 19 19H5a1.5 1.5 0 0 1-1.5-1.5Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-file" viewBox="0 0 24 24"><path d="M6.5 3h7.5l4.5 4.5V21h-12ZM14 3v4.5h4.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-clock" viewBox="0 0 24 24"><path d="M12 3.5a8.5 8.5 0 1 0 0 17 8.5 8.5 0 0 0 0-17ZM12 7.5V12l3 2" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-edit" viewBox="0 0 24 24"><path d="M4 20h4L19 9l-4-4L4 16ZM13.5 6.5l4 4" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-trash" viewBox="0 0 24 24"><path d="M4.5 7h15M9.5 7V4.5h5V7M6.5 7l1 13h9l1-13M10 11v5M14 11v5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-dots" viewBox="0 0 24 24"><path d="M5 12h.01M12 12h.01M19 12h.01" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round" stroke-width="3"/></symbol>
<symbol id="d-chev-r" viewBox="0 0 24 24"><path d="m9 6 6 6-6 6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-chev-d" viewBox="0 0 24 24"><path d="m6 9 6 6 6-6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-filter" viewBox="0 0 24 24"><path d="M4 6h16M7 12h10M10 18h4" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-sort" viewBox="0 0 24 24"><path d="M7 4v16m0 0-3-3m3 3 3-3M17 20V4m0 0-3 3m3-3 3 3" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-board" viewBox="0 0 24 24"><path d="M4 4.5h4.5v15H4ZM9.75 4.5h4.5v9h-4.5ZM15.5 4.5H20v12h-4.5Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-list" viewBox="0 0 24 24"><path d="M8 6h12M8 12h12M8 18h12M4 6h.01M4 12h.01M4 18h.01" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-link" viewBox="0 0 24 24"><path d="M10 14a4 4 0 0 0 5.6 0l3-3a4 4 0 0 0-5.6-5.6l-1 1M14 10a4 4 0 0 0-5.6 0l-3 3a4 4 0 0 0 5.6 5.6l1-1" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-history" viewBox="0 0 24 24"><path d="M3.5 12a8.5 8.5 0 1 0 2.5-6M3.5 4v4h4M12 8v4l3 2" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-rerun" viewBox="0 0 24 24"><path d="M20 12a8 8 0 1 1-2.3-5.7M20 4v5h-5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-stop" viewBox="0 0 24 24"><path d="M7 7h10v10H7Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-download" viewBox="0 0 24 24"><path d="M12 4v11m0 0-4-4m4 4 4-4M5 20h14" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-eye-off" viewBox="0 0 24 24"><path d="M3 3l18 18M10.6 5.2A9.7 9.7 0 0 1 12 5c6 0 9.5 7 9.5 7a16 16 0 0 1-3 3.9M6.6 6.6A16 16 0 0 0 2.5 12S6 19 12 19a9 9 0 0 0 4.3-1.1M9.9 9.9a3 3 0 0 0 4.2 4.2" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-shield" viewBox="0 0 24 24"><path d="M12 3 5 6v5.5c0 4.4 3 8 7 9.5 4-1.5 7-5.1 7-9.5V6Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-webhook" viewBox="0 0 24 24"><path d="M9 16.5a4 4 0 1 1-4-4M12 7.5a4 4 0 1 1 4 4.5M15 16.5h-5l3-8.5M19 20.5a4 4 0 0 0 0-8" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-sparkle" viewBox="0 0 24 24"><path d="M12 3.5 13.8 10 20.5 12l-6.7 2L12 20.5 10.2 14 3.5 12l6.7-2Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-template" viewBox="0 0 24 24"><path d="M4 4h16v6H4ZM4 13h7v7H4ZM14 13h6v7h-6Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-key" viewBox="0 0 24 24"><path d="M8 11a4 4 0 1 0 0 8 4 4 0 0 0 0-8ZM11 12l9-9m-4 4 3 3m-5-1 2 2" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-user-plus" viewBox="0 0 24 24"><path d="M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7ZM2.5 20c.8-3.5 3.4-5.5 6.5-5.5s5.7 2 6.5 5.5M19 8v6M16 11h6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-mail" viewBox="0 0 24 24"><path d="M3 5h18v14H3ZM4 7l8 6 8-6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-milestone" viewBox="0 0 24 24"><path d="M12 3v18M12 4h7l-2 3 2 3h-7" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-cycle" viewBox="0 0 24 24"><path d="M20 12a8 8 0 0 1-14.3 4.9M4 12a8 8 0 0 1 14.3-4.9M18 3v4.5h-4.5M6 21v-4.5h4.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-agent" viewBox="0 0 24 24"><path d="M12 3.5l1.5 3.5 3.5 1.5-3.5 1.5L12 13.5 10.5 10 7 8.5 10.5 7ZM18 14l.8 2 2 .8-2 .8-.8 2-.8-2-2-.8 2-.8ZM6.5 15l.6 1.4 1.4.6-1.4.6-.6 1.4-.6-1.4L4.5 17l1.4-.6Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-issue" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><circle cx="12" cy="12" r="1.8" fill="currentColor"/></symbol>
<symbol id="d-issue-done" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="m8.5 12.2 2.4 2.4 4.6-4.9" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-okc" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="m8.5 12.2 2.4 2.4 4.6-4.9" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="d-fail" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="m9 9 6 6M15 9l-6 6" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></symbol>
<symbol id="d-skip" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M8.5 12h7" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></symbol>
<symbol id="d-run" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7" opacity=".3"/><path d="M12 3.5a8.5 8.5 0 0 1 8.5 8.5" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"><animateTransform attributeName="transform" type="rotate" from="0 12 12" to="360 12 12" dur="1s" repeatCount="indefinite"/></path></symbol>
<symbol id="d-wait" viewBox="0 0 24 24"><circle cx="12" cy="12" r="8.5" fill="none" stroke="currentColor" stroke-width="1.7" stroke-dasharray="3 2.6"/></symbol>
<symbol id="d-bot" viewBox="0 0 24 24"><rect x="4.5" y="7.5" width="15" height="11" rx="3.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M12 7.5V4.5M9 12.5h.01M15 12.5h.01" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></symbol>
<symbol id="d-mark" viewBox="0 0 48 48"><g fill="none" stroke="currentColor" stroke-linecap="round"><path d="M40 17A18 18 0 1 0 31 40.6" stroke-width="3.2"/><path d="M17 11v19a6 6 0 0 0 6 6h13" stroke-width="4"/></g><circle cx="17" cy="11" r="4.2" fill="currentColor"/><circle cx="37" cy="36" r="4.6" fill="currentColor"/></symbol>
<symbol id="s-todo" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-dasharray="2.4 1.8"/></symbol>
<symbol id="s-prog" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 4.5a3.5 3.5 0 0 1 0 7Z" fill="currentColor"/></symbol>
<symbol id="s-rev" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M8 4.5a3.5 3.5 0 1 1-3.5 3.5H8Z" fill="currentColor"/></symbol>
<symbol id="s-done" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6.75" fill="currentColor"/><path d="m5.3 8.2 1.8 1.8 3.6-3.8" fill="none" stroke="var(--surface)" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="s-back" viewBox="0 0 16 16"><circle cx="8" cy="8" r="6" fill="none" stroke="currentColor" stroke-width="1.5" stroke-dasharray="1 2.2" stroke-linecap="round"/></symbol>`;
  const EXTRA = `
<symbol id="m-signal" viewBox="0 0 18 12"><g fill="currentColor"><rect x="0" y="8" width="3" height="4" rx="1"/><rect x="5" y="5.5" width="3" height="6.5" rx="1"/><rect x="10" y="3" width="3" height="9" rx="1"/><rect x="15" y="0" width="3" height="12" rx="1"/></g></symbol>
<symbol id="m-wifi" viewBox="0 0 17 12"><path fill="currentColor" d="M8.5 2.3c2.4 0 4.6.9 6.2 2.5l1.2-1.2A10.4 10.4 0 0 0 8.5.6 10.4 10.4 0 0 0 1.1 3.6l1.2 1.2a8.7 8.7 0 0 1 6.2-2.5Zm0 3.4c1.5 0 2.8.6 3.8 1.5L13.5 6a7 7 0 0 0-10 0l1.2 1.2c1-.9 2.3-1.5 3.8-1.5Zm0 3.4c.6 0 1.1.2 1.5.6L8.5 11.2 7 9.7c.4-.4.9-.6 1.5-.6Z"/></symbol>
<symbol id="m-batt" viewBox="0 0 27 12"><rect x=".5" y=".5" width="23" height="11" rx="3.5" fill="none" stroke="currentColor" opacity=".4"/><rect x="2" y="2" width="17" height="8" rx="2" fill="currentColor"/><path d="M25 4v4c.8-.3 1.3-1.1 1.3-2S25.8 4.3 25 4Z" fill="currentColor" opacity=".45"/></symbol>
<symbol id="m-inbox" viewBox="0 0 24 24"><path d="M4 13.5 6.2 5.8A1.5 1.5 0 0 1 7.6 4.7h8.8a1.5 1.5 0 0 1 1.4 1.1L20 13.5V18a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18Zm0 0h4.5l1.2 2.2h4.6l1.2-2.2H20" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/></symbol>
<symbol id="m-archive" viewBox="0 0 24 24"><path d="M4 5h16v4H4Zm1.5 4v9.5A1.5 1.5 0 0 0 7 20h10a1.5 1.5 0 0 0 1.5-1.5V9M10 13h4" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="m-bookmark" viewBox="0 0 24 24"><path d="M6.5 4h11v16.5L12 16.6l-5.5 3.9Z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/></symbol>
<symbol id="m-tick" viewBox="0 0 24 24"><path d="m5 12.5 4.5 4.5L19 7.5" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="m-reply" viewBox="0 0 24 24"><path d="M10 6 4 11.5l6 5.5M4.5 11.5H14a6 6 0 0 1 6 6v1" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="m-send" viewBox="0 0 24 24"><path d="M12 19V5m-6 6 6-6 6 6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="m-pause" viewBox="0 0 24 24"><path d="M9 6v12m6-12v12" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/></symbol>
<symbol id="m-hand" viewBox="0 0 24 24"><path d="M8 12V6.5a1.5 1.5 0 0 1 3 0V11m0-5.5V4.5a1.5 1.5 0 0 1 3 0V11m0-5a1.5 1.5 0 0 1 3 0v6m0-3.5a1.5 1.5 0 0 1 3 0V14a7 7 0 0 1-7 7h-1a7 7 0 0 1-5.6-2.8L3.8 15a1.6 1.6 0 0 1 2.4-2.1L8 14.5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="m-share" viewBox="0 0 24 24"><path d="M12 3.5v11M8 7.5l4-4 4 4M6 11H5v9.5h14V11h-1" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="m-moon" viewBox="0 0 24 24"><path d="M19.5 14.5A8 8 0 0 1 9.5 4.5a8 8 0 1 0 10 10Z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/></symbol>
<symbol id="m-face" viewBox="0 0 24 24"><path d="M4 8V6a2 2 0 0 1 2-2h2m8 0h2a2 2 0 0 1 2 2v2m0 8v2a2 2 0 0 1-2 2h-2m-8 0H6a2 2 0 0 1-2-2v-2M9 9v1.5m6-1.5v1.5M12 9v4h-1m-2 3c1.8 1.4 4.2 1.4 6 0" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round"/></symbol>
<symbol id="m-phone" viewBox="0 0 24 24"><rect x="6.5" y="2.5" width="11" height="19" rx="2.5" fill="none" stroke="currentColor" stroke-width="1.7"/><path d="M10.5 18.5h3" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></symbol>
<symbol id="m-laptop" viewBox="0 0 24 24"><path d="M5 6.5A1.5 1.5 0 0 1 6.5 5h11A1.5 1.5 0 0 1 19 6.5V15H5Zm-2 8.5h18l-1 3H4Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/></symbol>`;

  const $ = (s, r = document) => r.querySelector(s);
  const $$ = (s, r = document) => [...r.querySelectorAll(s)];
  const esc = s => String(s).replace(/[&<>"']/g, c => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  const I = (id, cls = '') => `<svg${cls ? ` class="${cls}"` : ''} aria-hidden="true"><use href="#${id}"/></svg>`;
  const Q = new URLSearchParams(location.search);
  const EMBED = Q.has('embed');
  if (EMBED) document.documentElement.classList.add('embed');
  const haptic = (ms = 8) => { try { navigator.vibrate && navigator.vibrate(ms); } catch (e) {} };
  const ss = { get: (k, d) => { try { const v = sessionStorage.getItem(k); return v === null ? d : JSON.parse(v); } catch (e) { return d; } }, set: (k, v) => { try { sessionStorage.setItem(k, JSON.stringify(v)); } catch (e) {} } };

  // ── sprite
  const sp = document.createElement('div');
  sp.hidden = true;
  sp.innerHTML = `<svg xmlns="http://www.w3.org/2000/svg">${SPRITE}${EXTRA}</svg>`;
  document.body.prepend(sp);

  // ── device: move the page's content into the screen
  const B = document.body.dataset;
  const stage = document.createElement('div'); stage.className = 'stage';
  stage.innerHTML = `<div class="device"><div class="screen" data-screen-el></div></div>`;
  const screen = $('[data-screen-el]', stage);
  // markup shorthand: ${d-x} or ${d-chev-r:chev} in page HTML becomes an icon from the sprite
  const ICON_TOKEN = /\$\{([a-z]-[\w-]+)(?::([\w-]+))?\}/g;
  [...document.body.children].filter(n => n !== sp && !/^(SCRIPT|STYLE)$/.test(n.tagName)).forEach(n => {
    if (n.innerHTML.includes('${')) n.innerHTML = n.innerHTML.replace(ICON_TOKEN, (_, id, cls) => I(id, cls || ''));
    screen.append(n);
  });
  document.body.append(stage);
  if (EMBED) document.body.style.background = 'transparent';

  screen.insertAdjacentHTML('afterbegin', `<div class="status" aria-hidden="true"><span class="tnum">9:41</span><span class="icons">${I('m-signal')}${I('m-wifi')}<svg style="width:27px;height:12px"><use href="#m-batt"/></svg></span></div>
    <div class="island" data-island role="button" tabindex="-1" aria-label="Live activity"></div>`);
  const view = $('.view', screen);

  // ── tab bar
  const ME = '../assets/people/men-32.jpg';
  const TABS = [['home', 'Home', 'home.html', 'd-home'], ['inbox', 'Inbox', 'inbox.html', 'm-inbox'], ['search', 'Search', 'search.html', 'i-search'], ['profile', 'You', 'profile.html', null]];
  if (B.tab) {
    const unread = ss.get('lorx-m-unread', 5);
    screen.insertAdjacentHTML('beforeend', `<nav class="tabbar" aria-label="Tabs">${TABS.map(([k, l, h, ic]) => `<a href="${h}" data-tablink ${k === B.tab ? 'aria-current="page"' : ''}>${ic ? I(ic) : `<img src="${ME}" alt="">`}${k === 'inbox' && unread ? `<span class="pip" data-pip>${unread}</span>` : ''}<span>${l}</span></a>`).join('')}</nav>`);
  } else view.classList.add(document.querySelector('.dock') ? 'with-dock' : 'no-tabs');
  screen.insertAdjacentHTML('beforeend', `<div class="home-ind" aria-hidden="true"></div><div class="scrim" data-scrim></div><div class="toast" role="status" aria-live="polite" data-toast></div>`);
  $$('.sheet').forEach(s => { screen.append(s); if (!$('.grab', s)) s.insertAdjacentHTML('afterbegin', '<div class="grab" aria-hidden="true"></div>'); s.setAttribute('role', 'dialog'); s.setAttribute('aria-modal', 'true'); });

  // ── fit the device to the window on desktop
  const fit = () => {
    const d = $('.device', stage);
    if (innerWidth <= 500 && !EMBED) { d.style.transform = ''; return; }
    const s = Math.min(1, (innerHeight - (EMBED ? 0 : 32)) / 868, (innerWidth - (EMBED ? 0 : 16)) / 414);
    d.style.transform = s < 1 ? `scale(${s})` : '';
  };
  fit(); addEventListener('resize', fit);

  // ── large title collapse
  const nav = $('.nav', screen);
  if (nav) {
    const large = $('.large', screen);
    if (!large) nav.classList.add('inline');
    // pages fill their headers after this runs, so measure on every scroll rather than once
    const onScroll = () => nav.classList.toggle('stuck', view.scrollTop > (large ? Math.max(24, large.offsetHeight - 6) : 2));
    view.addEventListener('scroll', onScroll, { passive: true }); onScroll();
  }

  // ── toast
  let tt;
  const toast = (msg, icon = 'd-okc') => {
    const t = $('[data-toast]', screen);
    t.innerHTML = `${I(icon)}<span>${msg}</span>`;
    t.classList.add('on'); haptic(10);
    clearTimeout(tt); tt = setTimeout(() => t.classList.remove('on'), 2600);
  };

  // ── sheets, with drag to dismiss
  const scrim = $('[data-scrim]', screen);
  let openSheetEl = null, lastFocus = null;
  const openSheet = id => {
    const s = typeof id === 'string' ? document.getElementById(id) : id;
    if (!s) return;
    if (openSheetEl) closeSheet(true);
    lastFocus = document.activeElement;
    s.style.transform = ''; s.classList.add('on'); scrim.classList.add('on'); openSheetEl = s; haptic(6);
    setTimeout(() => { const f = $('input:not([type=checkbox]), textarea', s) || s; if (f === s) s.tabIndex = -1; f.focus({ preventScroll: true }); }, 380);
    s.dispatchEvent(new CustomEvent('sheet:open'));
  };
  const closeSheet = quick => {
    if (!openSheetEl) return;
    const s = openSheetEl; openSheetEl = null;
    s.style.transform = ''; s.classList.remove('on');
    if (!quick) scrim.classList.remove('on');
    lastFocus && lastFocus.focus && lastFocus.focus({ preventScroll: true });
    s.dispatchEvent(new CustomEvent('sheet:close'));
  };
  scrim.addEventListener('click', () => closeSheet());
  $$('.sheet', screen).forEach(s => {
    let y0 = null, dy = 0;
    const handles = [$('.grab', s), $('.sh-h', s)].filter(Boolean);
    handles.forEach(h => {
      h.addEventListener('pointerdown', e => { if (e.target.closest('button')) return; y0 = e.clientY; dy = 0; s.style.transition = 'none'; h.setPointerCapture(e.pointerId); });
      h.addEventListener('pointermove', e => { if (y0 === null) return; dy = Math.max(0, e.clientY - y0) / (parseFloat($('.device', stage).style.transform.replace(/[^\d.]/g, '')) || 1); s.style.transform = `translateY(${dy}px)`; scrim.style.opacity = String(1 - Math.min(dy / 400, .8)); });
      const end = () => { if (y0 === null) return; y0 = null; s.style.transition = ''; scrim.style.opacity = ''; if (dy > 110) closeSheet(); else s.style.transform = ''; };
      h.addEventListener('pointerup', end); h.addEventListener('pointercancel', end);
    });
  });
  document.addEventListener('keydown', e => { if (e.key === 'Escape') { if (openSheetEl) closeSheet(); else if (island.classList.contains('open')) island.classList.remove('open'); } });

  // ── navigation: push, pop, tabs
  // Each window keeps its own back stack (a named iframe in the showcase is its own phone); static showcase frames keep none.
  const NK = window.name ? ':' + window.name : '';
  const STATIC = Q.has('live') && !window.name;
  const DIRK = 'lorx-m-dir' + NK, STACKK = 'lorx-m-stack' + NK;
  const go = (href, dir = 'push') => {
    ss.set(DIRK, dir);
    screen.classList.add(dir === 'pop' ? 'leave-pop' : 'leave-push');
    setTimeout(() => { location.href = href + (EMBED && !href.includes('embed') ? (href.includes('?') ? '&' : '?') + 'embed' : ''); }, 170);
  };
  const dir = STATIC ? null : ss.get(DIRK, null);
  if (dir && dir !== 'tab') {
    screen.classList.add(dir === 'pop' ? 'enter-pop' : 'enter-push');
    requestAnimationFrame(() => requestAnimationFrame(() => screen.classList.remove('enter-push', 'enter-pop')));
  }
  if (!STATIC) ss.set(DIRK, null);
  // a small back stack so Back returns to wherever you came from
  const stack = ss.get(STACKK, []);
  const qs = new URLSearchParams(location.search); ['embed', 'theme', 'live', 'island'].forEach(k => qs.delete(k));
  const here = location.pathname.split('/').pop() + (qs.toString() ? '?' + qs : '');
  if (STATIC) {}
  else if (B.tab) ss.set(STACKK, [here]);
  else if (stack[stack.length - 1] !== here) { stack.push(here); ss.set(STACKK, stack.slice(-12)); }
  const back = () => {
    const s = ss.get(STACKK, []);
    s.pop();
    const to = s[s.length - 1] || B.parent || 'home.html';
    ss.set(STACKK, s);
    go(to, 'pop');
  };

  document.addEventListener('click', e => {
    const bk = e.target.closest('[data-back]');
    if (bk) { e.preventDefault(); back(); return; }
    const so = e.target.closest('[data-sheet-open]');
    if (so) { e.preventDefault(); openSheet(so.dataset.sheetOpen); return; }
    if (e.target.closest('[data-sheet-close]')) { e.preventDefault(); closeSheet(); return; }
    const tl = e.target.closest('[data-tablink]');
    if (tl) { e.preventDefault(); if (tl.getAttribute('aria-current')) { view.scrollTo({ top: 0, behavior: 'smooth' }); return; } haptic(4); ss.set(DIRK, 'tab'); location.href = tl.getAttribute('href') + (EMBED ? '?embed' : ''); return; }
    const a = e.target.closest('a[href]');
    if (a && !a.target && !e.defaultPrevented && /^[\w-]+\.html/.test(a.getAttribute('href'))) { e.preventDefault(); haptic(4); go(a.getAttribute('href'), 'push'); return; }
    const t = e.target.closest('[data-toast-msg]');
    if (t) toast(t.dataset.toastMsg, t.dataset.toastIcon);
  });

  // segmented controls: <div class="seg" data-seg="name"><button data-pane="a">…</button></div> + [data-pane-of="name"][data-pane-id="a"]
  const selectSeg = (seg, key) => {
    $$('button', seg).forEach(b => b.setAttribute('aria-selected', b.dataset.pane === key));
    $$(`[data-pane-of="${seg.dataset.seg}"]`).forEach(p => p.hidden = p.dataset.paneId !== key);
    seg.dispatchEvent(new CustomEvent('seg:change', { detail: key, bubbles: true }));
  };
  $$('.seg[data-seg]').forEach(seg => {
    seg.setAttribute('role', 'tablist');
    $$('button', seg).forEach(b => { b.setAttribute('role', 'tab'); b.addEventListener('click', () => { haptic(4); selectSeg(seg, b.dataset.pane); }); });
    const init = (location.hash.slice(1) && $(`[data-pane="${location.hash.slice(1)}"]`, seg)) ? location.hash.slice(1) : ($('[aria-selected="true"]', seg) || $('button', seg)).dataset.pane;
    selectSeg(seg, init);
  });

  // single-select chips
  $$('.chips[data-single]').forEach(c => c.addEventListener('click', e => {
    const b = e.target.closest('.chip'); if (!b) return;
    $$('.chip', c).forEach(x => x.setAttribute('aria-pressed', x === b)); haptic(4);
    c.dispatchEvent(new CustomEvent('chips:change', { detail: b.dataset.v, bubbles: true }));
  }));

  // ── pull to refresh (drag down at the top of a [data-ptr] view)
  if (view && view.hasAttribute('data-ptr')) {
    const ind = document.createElement('div');
    ind.className = 'ptr'; ind.innerHTML = `<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-dasharray="44 100"/></svg>`;
    screen.append(ind);
    const inner = view.firstElementChild ? view : null;
    let y0 = null, d = 0, busy = false, armed = false;
    view.addEventListener('pointerdown', e => { if (busy || view.scrollTop > 0 || e.pointerType === 'mouse' && e.button) return; if (e.target.closest('input, textarea, .swipe, .carousel, .chips')) return; y0 = e.clientY; d = 0; armed = false; });
    view.addEventListener('pointermove', e => {
      if (y0 === null) return;
      d = Math.max(0, e.clientY - y0);
      if (d < 8) return;
      armed = true;
      const p = Math.min(d * .5, 90);
      [...view.children].forEach(c => { c.style.transition = 'none'; c.style.transform = `translateY(${p}px)`; });
      ind.style.opacity = Math.min(1, p / 60); ind.style.transform = `translateX(-50%) rotate(${p * 4}deg)`;
      if (p >= 70 && !ind.dataset.hit) { ind.dataset.hit = 1; haptic(12); }
    });
    const release = () => {
      if (y0 === null) return; y0 = null;
      const hit = armed && d * .5 >= 70; delete ind.dataset.hit;
      const reset = () => { [...view.children].forEach(c => { c.style.transition = 'transform .4s var(--ease)'; c.style.transform = ''; }); ind.style.opacity = 0; ind.classList.remove('spin'); };
      if (!hit) { reset(); return; }
      busy = true;
      [...view.children].forEach(c => { c.style.transition = 'transform .3s var(--ease)'; c.style.transform = 'translateY(56px)'; });
      ind.classList.add('spin');
      setTimeout(() => { reset(); busy = false; view.dispatchEvent(new CustomEvent('ptr:refresh')); }, 1100);
    };
    view.addEventListener('pointerup', release); view.addEventListener('pointercancel', release); view.addEventListener('pointerleave', release);
    // swallow the click that ends a drag
    view.addEventListener('click', e => { if (armed) { e.preventDefault(); e.stopPropagation(); armed = false; } }, true);
  }

  // ── Live Activity: ci #319 on feat/dag, shared by every screen through sessionStorage
  const island = $('[data-island]', screen);
  const JOBS = ['plan', 'build', 'lint', 'test (linux)', 'test (macos)', 'e2e'];
  const DUR = 84000;
  const fixed = Q.get('live');
  let run = ss.get('lorx-m-run', null);
  if (!run) { run = { start: Date.now() - 31000, done: false }; ss.set('lorx-m-run', run); }
  const R = 8, C = 2 * Math.PI * R;
  island.innerHTML = `<div class="compact"><span class="l"><svg class="ring" viewBox="0 0 20 20"><circle class="bg" cx="10" cy="10" r="${R}"/><circle class="fg" cx="10" cy="10" r="${R}" stroke-dasharray="${C}" stroke-dashoffset="${C}"/></svg><span data-il>ci #319</span></span><span class="r" data-ir>0%</span></div>
    <div class="expanded"><div class="ex-top"><span class="mark">${I('i-actions')}</span><div><b data-ih>ci #319 is running</b><small>lorx/lorx · feat/dag · “Planner: run jobs as a DAG”</small></div><span class="pct tnum" data-ip>0%</span></div>
    <div class="jobs" aria-hidden="true">${JOBS.map(() => '<i></i>').join('')}</div>
    <div class="ex-foot"><span data-ij>building</span><a href="run.html" data-il-open>Open run</a></div></div>`;
  const progress = () => fixed !== null ? Math.min(1, Math.max(0, parseFloat(fixed) || 0)) : run.cancelled != null ? run.cancelled : Math.min(1, (Date.now() - run.start) / DUR);
  const paint = () => {
    const p = progress();
    const done = p >= 1;
    const pct = Math.round(p * 100);
    $('.fg', island).style.strokeDashoffset = C * (1 - p);
    $('[data-ir]', island).textContent = done ? 'passed' : pct + '%';
    $('[data-ip]', island).textContent = pct + '%';
    $('[data-ih]', island).textContent = done ? 'ci #319 passed' : 'ci #319 is running';
    const k = Math.min(JOBS.length - 1, Math.floor(p * JOBS.length));
    $$('.jobs i', island).forEach((j, i) => j.className = done || i < k ? 'ok' : i === k ? 'run' : '');
    $('[data-ij]', island).textContent = done ? `${JOBS.length} jobs passed in 1m 24s` : `${k} of ${JOBS.length} jobs · ${JOBS[k]}`;
    return done;
  };
  const showLive = B.live !== 'off' && !run.dismissed && run.cancelled == null;
  if (showLive) {
    island.classList.add('live'); island.tabIndex = 0;
    if (paint() && fixed === null) { run.dismissed = true; ss.set('lorx-m-run', run); }
    const tick = setInterval(() => {
      if (paint() && fixed === null) {
        clearInterval(tick);
        if (!run.done) { run.done = true; ss.set('lorx-m-run', run); toast('ci #319 passed on feat/dag. #42 is ready to merge.', 'd-okc'); }
        setTimeout(() => { island.classList.remove('live', 'open'); run.dismissed = true; ss.set('lorx-m-run', run); }, 7000);
      }
    }, 500);
    if (Q.get('island') === 'open') island.classList.add('open');
  }
  island.addEventListener('click', e => {
    if (!island.classList.contains('live')) return;
    if (e.target.closest('[data-il-open]')) { e.preventDefault(); island.classList.remove('open'); if (!/run\.html/.test(location.pathname)) go('run.html', 'push'); return; }
    island.classList.toggle('open'); haptic(8);
  });
  island.addEventListener('keydown', e => { if (e.key === 'Enter' || e.key === ' ') { e.preventDefault(); island.click(); } });
  document.addEventListener('pointerdown', e => { if (island.classList.contains('open') && !island.contains(e.target)) island.classList.remove('open'); });

  // restart the live run (used by the showcase and by "Re-run" on the run screen)
  const restartRun = href => { run = { start: Date.now(), done: false }; ss.set('lorx-m-run', run); if (href) location.href = href + (EMBED ? (href.includes('?') ? '&' : '?') + 'embed' : ''); else location.reload(); };
  const cancelRun = () => { run.cancelled = progress(); run.dismissed = true; ss.set('lorx-m-run', run); island.classList.remove('live', 'open'); };

  // ?sheet=id opens a sheet on load (used by the showcase)
  if (Q.get('sheet')) setTimeout(() => openSheet(Q.get('sheet')), 60);

  window.M = { $, $$, esc, I, toast, haptic, openSheet, closeSheet, go, back, selectSeg, screen, view, ss, restartRun, cancelRun, ME, EMBED, run: () => run, progress, JOBS, DUR };
})();
