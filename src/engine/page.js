// Runs in every document in a world of its own: the page's scripts cannot see it. It tells the engine when something changes,
// and it answers the engine's questions about one element.
(() => {
  if (globalThis.offhandy) return;
  const seen = new WeakSet();
  let last = 0, timer = 0;
  const tell = () => { timer = 0; last = performance.now(); offhandyChanged(''); };
  const changed = () => {
    if (timer) return;
    const rest = last + 4 - performance.now();
    if (rest > 0) timer = setTimeout(tell, rest); else tell();
  };
  const eye = new MutationObserver(changed);
  const scrolls = new WeakMap(); // when a part of the page has last scrolled
  const watch = root => {
    if (!seen.has(root)) {
      seen.add(root);
      root.addEventListener('scroll', e => { scrolls.set(e.target, Date.now()); changed(); }, true);
      eye.observe(root, {subtree: true, childList: true, attributes: true, characterData: true});
    }
    for (const e of root.querySelectorAll('*')) if (e.shadowRoot) watch(e.shadowRoot);
  };
  watch(document);
  for (const type of ['input', 'change']) addEventListener(type, () => offhandyCame('typed'), true);
  // Chrome gives a click to the page around a frame until it has drawn the frame, and says nothing. So each document tells what comes to it.
  const moved = e => { if (e.isTrusted) { offhandyCame('mouse'); removeEventListener('pointermove', moved, true); } };
  const came = e => { if (e.isTrusted) offhandyCame(e.type); };
  // Before each click and key again: document.open() takes all listeners from a page.
  const listen = () => { addEventListener('pointermove', moved, true); addEventListener('contextmenu', guard, true); aimAt(window); for (const type of ['pointerdown', 'keydown']) addEventListener(type, came, true); };
  // The control that a click is for: a page can move it away before the press, and also between press and release.
  let goal = null;
  const lands = n => offhandy.reaches(goal.e, n) >= goal.want || !goal.e.isConnected && twin(goal.e, n);
  const landed = e => {
    if (!goal || !e.isTrusted) return;
    const n = e.composedPath()[0], hit = lands(n);
    if (e.type === 'pointerdown') Object.assign(goal, {on: hit, under: n, at: document.elementFromPoint.bind(document, e.clientX, e.clientY), moved: place(goal.e) !== goal.place});
    else if (hit && !goal.clicked) { goal.clicked = true; offhandyCame('click'); }
  };
  const aimAt = root => { for (const type of ['pointerdown', 'click', 'contextmenu']) root.addEventListener(type, landed, true); };
  // A right click that the page does not take opens the menu of Chrome, over the windows of the user. The page has to see the event untouched, so it
  // is stopped where it ends: at the window, or at the place where the page keeps it from going on.
  let menu = null;
  const guard = e => {
    if (!menu || !e.isTrusted) return;
    const mine = menu, past = new AbortController();
    const last = e => { if (!mine.ended && (e.cancelBubble || e.currentTarget === window && e.eventPhase !== 1)) { mine.ended = true; mine.own = e.defaultPrevented; e.preventDefault(); } };
    for (const n of e.composedPath()) for (const capture of [true, false]) n.addEventListener('contextmenu', last, {capture, signal: past.signal});
    setTimeout(() => past.abort());
  };
  listen();
  // While the job itself leaves, the page does not hear of it, so it cannot ask "Leave site?". Once only: the page can come back from the history.
  let going = false;
  const unload = e => { if (going) { going = false; e.stopImmediatePropagation(); } };
  // Another program, such as a mail program, would open in front of the user. So no script sends the page itself there. Not stopped: window.open, a frame with such an address, a redirect of the server.
  const foreign = address => { try { return !!address && !/^(https?|javascript|blob|data|about):$/.test(new URL(address, document.baseURI).protocol); } catch { return false; } };
  navigation.addEventListener('navigate', e => { if (e.cancelable && foreign(e.destination.url)) { e.preventDefault(); offhandyChanged(e.destination.url); } });

  // A click can hit ::before or ::after, which is an object of its own kind and no node, or a text that stands in a shadow root by itself.
  const element = n => n.nodeType === 1 ? n : n.nodeType ? n.parentElement ?? (n.parentNode ?? n).host : n.element;
  const above = n => n.assignedSlot || n.parentNode || n.host;
  const holds = (outer, n) => { while (n && n !== outer) n = above(n); return !!n; };
  const frame = () => new Promise(done => { requestAnimationFrame(done); setTimeout(done, 100); }); // a minimized window draws none
  const place = e => { const r = e.getBoundingClientRect(); return [r.x, r.y, r.width, r.height].map(Math.round).join(); };
  // The page can draw a control anew, and the new one is as good as the old one. In a list each row can have such a control: then what was
  // removed with the old one has to be the same around the new one.
  const same = (e, n) => n.localName === e.localName && n.textContent === e.textContent && n.ariaLabel === e.ariaLabel;
  const like = (e, n) => { while (n && !same(e, n)) n = above(n); return n; };
  const twin = (e, n) => { n = like(e, n); while (n && (e = e.parentElement)) n = n.parentElement && same(e, n.parentElement) ? n.parentElement : null; return !!n; };
  const entry = n => { for (let e = element(n); e; e = above(e)) if (/^(menuitem.*|option|tab|checkbox|radio|switch|treeitem|gridcell|slider)$/.test(e.role)) return true; return false; };
  // What a press can change, also when no click follows.
  const state = e => (e.closest('[aria-expanded]') ?? e.querySelector('[aria-expanded]'))?.ariaExpanded + ' ' + offhandy.facts(e).on;
  const tag = e => e?.localName ?? ''; // in small letters on an XHTML page too, where tagName has the capitals of the source
  const field = e => /^(input|textarea|select)$/.test(tag(e));
  const secret = e => tag(e) === 'input' && (e.type === 'password' || /password/i.test(e.getAttribute('autocomplete')));
  const dropDown = e => tag(e) === 'select' && !e.multiple && e.size < 2;
  // While a picker for a colour or a date is open, it gets the keys, and the page hears nothing of them.
  const picks = a => CSS.supports('selector(:open)') && [...(a?.getRootNode() ?? document).querySelectorAll('input:open')].some(e => /^(color|date|datetime-local|month|time|week)$/.test(e.type));
  const isFrame = e => /^(i?frame|fencedframe|object|embed)$/.test(tag(e));
  const active = root => { let a = (root ?? document).activeElement; while (a?.shadowRoot?.activeElement) a = a.shadowRoot.activeElement; return a; };
  const elsewhere = a => !document.hasFocus() || isFrame(a);
  const text = e => tag(e) === 'select' ? e.selectedOptions[0]?.label ?? ''
    : field(e) ? e.value
    : e.isContentEditable ? e.innerText
    : e.querySelector('input:not([type=hidden]),textarea')?.value || e.innerText || '';
  const fire = (e, ...types) => { for (const type of types) e.dispatchEvent(new Event(type, {bubbles: true, composed: true})); };

  // What scrolls: the last part that a step has scrolled, and how high it was then. And the last event of files that are dragged over the page.
  let part = null, high = 0, files = null, took = null;
  const dragged = e => { files = e; };
  const dropped = e => { took = e.defaultPrevented; e.preventDefault(); }; // else Chrome opens a file that nobody takes in a new window
  const scrolls_on = e => e.scrollHeight > e.clientHeight + 1 && /auto|scroll|overlay/.test(getComputedStyle(e).overflowY);
  const largest = root => [...root.querySelectorAll('*')].filter(scrolls_on).sort((a, b) => b.clientWidth * b.clientHeight - a.clientWidth * a.clientHeight)[0];
  const page_scrolls = e => e && e.scrollHeight > e.clientHeight + 1 && ![document.documentElement, document.body].some(e => e && /hidden|clip/.test(getComputedStyle(e).overflowY));
  // What scrolls when nobody names a part: the page, but not when only its frame can move a little and the content scrolls in a large part of it.
  const main_part = () => {
    const page = document.scrollingElement, inside = largest(document);
    return page_scrolls(page) && (!inside || inside.clientHeight < page.clientHeight / 2 || page.scrollHeight - page.clientHeight > page.clientHeight / 10) ? page : inside;
  };

  // The text in reading order, also of open shadow roots and of what stands in their slots, which innerText leaves out.
  const words = (n, hosts) => {
    if (n.nodeType === 3) return n.data.replace(/\s+/g, ' ');
    if (n.nodeType !== 1 && n.nodeType !== 11) return '';
    if (n.nodeType === 1) {
      const style = getComputedStyle(n);
      if (style.display === 'none' || style.visibility === 'hidden') return '';
      const parts = () => [...(n.shadowRoot || (tag(n) === 'slot' && n.assignedNodes().length ? {childNodes: n.assignedNodes()} : n)).childNodes];
      const inside = hosts.has(n) ? parts().map(c => words(c, hosts)).join('') : n.innerText ?? '';
      return /^(inline|contents)/.test(style.display) ? inside : '\n' + inside + '\n'; // a slot has no box of its own: contents
    }
    return [...n.childNodes].map(c => words(c, hosts)).join('');
  };

  globalThis.offhandy = {
    // Only in a browser of the user, before the first script of the page and around each way out of it.
    leaves(yes) { going = yes; addEventListener('beforeunload', unload, true); },
    // What a click on this control has to hit: a box to tick is often hidden behind its label.
    target(n) {
      const e = element(n), r = e?.getBoundingClientRect();
      const hidden = e?.matches('input[type=checkbox],input[type=radio],input[type=file]') && (r.width < 3 || r.height < 3 || getComputedStyle(e).opacity === '0');
      return hidden && e.labels?.[0] || e;
    },
    // Before a picture: from here on it knows what scrolls, also in the shadow roots that have come since the last step. The time now.
    before_look() { watch(document); return Date.now(); },
    // Waits until the element stands still. False when it has left the page.
    async steady(e, scroll) {
      watch(document);
      const moves = () => performance.now() - last < 12 || document.getAnimations().some(a => a.playState === 'running' && a.effect?.target && holds(a.effect.target, e));
      if (scroll) e.scrollIntoView({block: 'center', inline: 'nearest', behavior: 'instant'});
      if (scroll || moves()) {
        await frame();
        for (let was, end = performance.now() + 600; was !== (was = place(e)) && performance.now() < end;) await frame();
      }
      return e.isConnected;
    },
    // Whether a click on n reaches the element e: 2 yes, 1 a control inside it gets the click, 0 something else covers it.
    reaches(e, n) {
      n = element(n);
      const label = n.closest('label'), inner = n.closest('a[href],button,input,select,textarea,[role=button],[role=link]');
      if (holds(e, n)) return inner && inner !== e && holds(e, inner) && !field(inner) ? 1 : 2;
      if (label?.control === e && !(inner && holds(label, inner))) return 2;
      if (e.useMap && n.closest('map')?.name === e.useMap.slice(1)) return 2; // Chrome names the part of an image map, not the image
      return getComputedStyle(e).pointerEvents === 'none' && holds(n, e) ? 2 : 0;
    },
    about(n) { const e = element(n); return {tag: e.localName, text: (e.getAttribute('aria-label') || e.innerText || e.id || '').slice(0, 200)}; },
    clickable(n) {
      const e = element(n);
      return getComputedStyle(e).cursor === 'pointer' || field(e) || e.isContentEditable || !!e.closest('a,button,label,summary,[onclick],[tabindex],[role=button],[role=link]');
    },
    facts(n) {
      watch(document);
      if (timer) { clearTimeout(timer); tell(); } // the engine knows of each change until now before it gets the answer
      const e = element(n), on = e.matches('input[type=checkbox],input[type=radio]') ? (e.indeterminate ? 'mixed' : String(e.checked))
        : e.getAttribute('aria-checked') ?? e.getAttribute('aria-pressed') ?? e.getAttribute('aria-selected');
      return {there: e.isConnected, type: field(e) ? e.type : '', secret: secret(e), on, open: e.getAttribute('aria-expanded') === 'true',
        now: e.getAttribute('aria-valuenow'), text: text(e), rich: e.isContentEditable, many: e.multiple === true};
    },
    // Whether a field is empty. An empty editor can show a hint: the one of aria-placeholder, or its name in a part that nobody can edit.
    blank(n, name) {
      const e = element(n), bare = s => (s ?? '').replace(/[\s\u200b\u2060\ufeff]/g, ''), shown = bare(text(e));
      return !shown || e.isContentEditable && (shown === bare(e.ariaPlaceholder) || shown === bare(name) && [...e.querySelectorAll('[contenteditable=false]')].some(p => bare(p.innerText) === shown));
    },
    focus(n) { element(n).focus(); return this.focused(n); },
    // The usual way into a field: true when it has the focus now and is empty.
    enter(n, name) { return (this.focused(n) || this.focus(n)) && this.blank(n, name); },
    focused(n) {
      const e = element(n), a = active();
      return document.hasFocus() && !!a && (a === e || a !== document.body && (holds(e, a) || a.isContentEditable && holds(a, e)));
    },
    // Whether the focus is in a password field. null: it is not here, or in a frame. 'closed': it can be in a closed shadow root, which shows
    // nothing to this script, not even that it is there. 'list': it is on a closed drop-down. 'picker': the picker of a field beside it
    // is open. root: such a closed one, to look in there.
    secret(root) {
      listen();
      const a = active(root), hides = a && !a.shadowRoot && /-|^(article|aside|blockquote|body|div|footer|h[1-6]|header|main|nav|p|section|span)$/.test(tag(a));
      return elsewhere(a) ? null : hides ? 'closed' : dropDown(a) ? 'list' : secret(a) || picks(a) && 'picker';
    },
    focus_host() { const a = active(); return elsewhere(a) ? null : a; },
    // What has the focus: 'lines' a field for many lines, 'line' for one, 'rich' an editor, 'list' a closed drop-down, 'none' nothing, 'other'
    // for example a button. null: see secret.
    focus_kind() {
      const a = active(), button = /^(button|checkbox|color|file|image|radio|range|reset|submit)$/;
      if (elsewhere(a)) return null;
      return tag(a) === 'textarea' ? 'lines' : tag(a) === 'input' && !button.test(a.type) ? 'line' : a?.isContentEditable ? 'rich' : dropDown(a) ? 'list' : !a || a === document.body ? 'none' : 'other';
    },
    // Whether an entry is in the list that the field names as its own. null: it names none. No entry: one of another document.
    owns(n, entry) {
      const e = element(n), names = f => ['aria-controls', 'aria-owns'].flatMap(name => f?.getAttribute(name)?.split(/\s+/) ?? []);
      const lists = [e, e.closest('[role=combobox]'), e.querySelector('input')].flatMap(names).map(id => e.getRootNode().getElementById(id)).filter(Boolean);
      return lists.length ? !!entry && lists.some(list => holds(list, element(entry))) : null;
    },
    // Scrolls the element, or what scrolls in it or around it. Without one, or with the document itself, see main_part. null: nothing scrolls
    // there. 'frame': it is a frame, which knows itself what scrolls in it.
    scroll(n, way) {
      const page = document.scrollingElement;
      if (n?.nodeType === 9) n = null;
      let e = n && element(n);
      if (isFrame(e)) return 'frame';
      if (e && !scrolls_on(e)) {
        const inside = largest(e);
        while (!inside && e && !(e.nodeType === 1 && scrolls_on(e))) e = above(e);
        e = inside ?? e;
      }
      part = e || (n ? page_scrolls(page) ? page : null : main_part());
      if (!part) return null;
      const was = part.scrollTop, far = part.scrollHeight, most = part.clientHeight * .85;
      part.scrollTo({top: was + {down: most, up: -most, bottom: far, top: -far}[way], behavior: 'instant'});
      high = far;
      if (part.scrollTop !== was) scrolls.set(part === page ? document : part, Date.now()); // the event comes later
      const all = far - part.clientHeight, at = part.scrollTop + (getComputedStyle(part).flexDirection === 'column-reverse' ? all : 0); // that one counts from its end
      return {moved: part.scrollTop !== was, end: way === 'down' || way === 'bottom' ? at >= all - 1 : at <= 1};
    },
    grew: () => Math.round(part.scrollHeight - high),
    // Whether a file with the whole page lacks what a part of it shows only when it scrolls.
    cut_off() { const e = main_part(); return !!e && e !== document.scrollingElement; },
    // Before files are dragged over the page. Then: whether a part of it wants them. Chrome would open them in a new tab where none does.
    watch_files() { files = took = null; for (const type of ['dragover', 'drop']) addEventListener(type, dragged, true); addEventListener('drop', dropped); },
    wants_files: () => !!files?.defaultPrevented,
    got_files: () => files?.type === 'drop' && (took ?? files.defaultPrevented),
    // Whether nothing around this place has scrolled since then.
    rests(n, since) { for (let e = element(n); e; e = above(e)) if (scrolls.get(e) >= since) return false; return true; },
    // Whether one of the two is in the other one.
    one: (n, other) => holds(element(n), element(other)) || holds(element(other), element(n)),
    // The entry of an open list that Enter takes.
    highlighted: e => !!e.id && active()?.getAttribute('aria-activedescendant') === e.id,
    // Before a click there, which is for the element e: its address for another program, and whether another document gets the click.
    // right: it is a right click.
    before(n, e, right) {
      listen();
      menu = right ? {} : null;
      goal = e && {e, want: Math.max(1, this.reaches(e, n)), place: place(e), before: state(e)};
      if (e && e.getRootNode() !== document) aimAt(e.getRootNode()); // a closed shadow root shows only itself to the outside
      return {address: this.outside(n), frame: isFrame(element(n))};
    },
    // After a right click: whether the page has a menu of its own there. null: it kept the event from everybody else, so Chrome can open its menu.
    own_menu: () => menu?.ended ? menu.own : null,
    // After a click that has not come to its element. null: the press was enough, as for a menu that opens or an entry that goes away then.
    // Else whether the press came to it, whether it hit nothing at all because the element had moved, and what it hit.
    missed() {
      const {e, on, under, at, moved, before, clicked} = goal;
      if (clicked) return null;
      // Drawn anew on the press, for example with an error beside it, it gets no click either.
      const now = e.isConnected ? e : on && !entry(e) && (like(e, at()) ?? [...document.querySelectorAll(e.localName)].find(n => twin(e, n)));
      if (on && (!now || !now.checkVisibility({visibilityProperty: true}) || state(now) !== before)) return null;
      return {pressed: !!on, moved: !on && moved && !this.clickable(under) && !entry(under), under: this.about(under)};
    },
    // The address that Chrome would give to another program: of a link around this place, or of the form that a button sends. enter: or the
    // Enter key in a field.
    outside(n, enter) {
      const all = [];
      for (let e = n && element(n); e; e = above(e)) {
        if (/^(a|area)$/.test(tag(e))) all.push(e.href?.baseVal ?? e.href);
        if (e.form && (/^(submit|image)$/.test(e.type) || enter && tag(e) === 'input')) all.push(e.getAttribute('formaction') ?? e.form.getAttribute('action'));
      }
      return all.find(foreign) ?? '';
    },
    // The same for what has the focus. null: see secret.
    outside_focus(enter) { const a = active(); return elsewhere(a) ? null : this.outside(a, enter); },
    // Where each of these entries with one text stands, its group and the entry before it, when they stand for different values.
    differ: (select, ...all) => all.some(o => o.value !== all[0].value) && all.map(o => [o.closest('optgroup')?.label, o.previousElementSibling?.label].filter(Boolean).join(', ')),
    // Takes an entry of a <select>. same: it was chosen already. shows: its text, as facts() has it.
    choose(select, o) {
      const same = o.selected;
      if (!same) { select.focus(); o.selected = true; fire(select, 'input', 'change'); }
      return {same, shows: o.label};
    },
    // For fields that nobody types into: a slider, a date, a colour. The page's own value setter is not in this world. A value that the browser
    // does not take would empty the field: then the old one stays, and the page hears nothing.
    assign(e, value) {
      const was = e.value;
      if (was !== value) {
        e.focus(); e.value = value;
        if (e.type !== 'range' && e.value.toLowerCase() !== value.toLowerCase().replace(' ', 't')) e.value = was;
        if (e.value !== was) fire(e, 'input', 'change');
      }
      return e.value;
    },
    byId: id => document.querySelector(`[id="${CSS.escape(id)}" i]`),
    read() {
      if (window !== parent && !(innerWidth && innerHeight)) return ''; // a hidden frame has no layout: innerText would give its scripts too
      const hosts = new Set();
      const look = root => { for (const e of root.querySelectorAll('*')) {
        if (e.shadowRoot || tag(e) === 'slot' && e.assignedNodes().length) for (let n = e; n && !hosts.has(n); n = n.parentNode || n.host) hosts.add(n);
        if (e.shadowRoot) look(e.shadowRoot);
      } };
      look(document);
      return document.body ? words(document.body, hosts) : '';
    },
  };
})();
