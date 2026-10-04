export function initTabs() {
  $$("[data-seg]").forEach((b) => {
    b.onclick = () => {
      $$("[data-seg]").forEach((x) => x.classList.toggle("on", x === b));
    };
  });
}
