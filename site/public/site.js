// trigon.sh: the bar over the hero and its menu, and the workspace tabs. Nothing else runs.

// The bar: clear over the hero render, graphite once the hero has scrolled up under it.
(() => {
  const bar = document.querySelector('[data-bar]');
  const hero = document.querySelector('[data-hero]');
  if (!bar) return;
  if (hero && 'IntersectionObserver' in window) {
    new IntersectionObserver(([entry]) => bar.classList.toggle('solid', !entry.isIntersecting), {
      rootMargin: `-${bar.offsetHeight + 12}px 0px 0px 0px`,
    }).observe(hero);
  } else {
    bar.classList.add('solid');
  }

  // On phones the sections fold into a menu under the bar; a link, Escape or a tap outside
  // closes it.
  const menu = bar.querySelector('[data-menu]');
  if (!menu) return;
  const setOpen = (open) => {
    bar.classList.toggle('open', open);
    menu.setAttribute('aria-expanded', String(open));
  };
  menu.addEventListener('click', () => setOpen(!bar.classList.contains('open')));
  for (const link of bar.querySelectorAll('nav a')) link.addEventListener('click', () => setOpen(false));
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && bar.classList.contains('open')) {
      setOpen(false);
      menu.focus();
    }
  });
  document.addEventListener('click', (e) => {
    if (bar.classList.contains('open') && !bar.contains(e.target)) setOpen(false);
  });
})();

// Workspace tabs: click, or arrow keys / Home / End between them (WAI-ARIA tabs pattern). The
// chosen tab scrolls into view where the tabs scroll sideways (phones).
(() => {
  const tabs = [...document.querySelectorAll('[role="tab"]')];
  if (!tabs.length) return;
  const select = (tab, focus) => {
    for (const t of tabs) {
      const on = t === tab;
      t.setAttribute('aria-selected', String(on));
      t.tabIndex = on ? 0 : -1;
      const panel = document.getElementById(t.getAttribute('aria-controls'));
      if (panel) panel.hidden = !on;
    }
    if (focus) tab.focus();
    tab.scrollIntoView({ block: 'nearest', inline: 'nearest' });
  };
  for (const [i, t] of tabs.entries()) {
    t.addEventListener('click', () => select(t, false));
    t.addEventListener('keydown', (e) => {
      const next = { ArrowRight: i + 1, ArrowLeft: i - 1, Home: 0, End: tabs.length - 1 }[e.key];
      if (next === undefined) return;
      e.preventDefault();
      select(tabs[(next + tabs.length) % tabs.length], true);
    });
  }
})();
