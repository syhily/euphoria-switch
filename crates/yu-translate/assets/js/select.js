const wrappers = new WeakMap();

let openBox = null;

let openCleanup = null;

function closeOpen() {
  if (!openBox) return;
  const { select, wrapper, trigger, menu } = openBox;
  openBox = null;
  wrapper.classList.remove("gs-open");
  trigger.setAttribute("aria-expanded", "false");
  menu.hidden = true;
  if (openCleanup) { openCleanup(); openCleanup = null; }
}

function syncOptions(select, menu) {
  for (const el of menu.querySelectorAll(".gs-option")) {
    const active = el.dataset.value === select.value;
    el.classList.toggle("gs-selected", active);
    el.setAttribute("aria-selected", String(active));
  }
}

function sync(select) {
  const w = wrappers.get(select);
  if (!w) return;
  const selected = select.selectedOptions[0];
  const text = selected ? selected.textContent : "";
  w.label.textContent = text || w.placeholder;
  w.trigger.title = select.title || text || "";
  w.trigger.disabled = select.disabled;
  w.trigger.classList.toggle("is-disabled", select.disabled);
  if (w.menu) syncOptions(select, w.menu);
}

function positionMenu(box) {
  const { trigger, menu } = box;
  const r = trigger.getBoundingClientRect();
  const vw = document.documentElement.clientWidth;
  const vh = window.innerHeight;
  const width = Math.min(Math.max(r.width, 180), Math.min(360, vw - 24));
  menu.style.width = `${Math.round(width)}px`;
  menu.style.visibility = "hidden";
  menu.hidden = false;
  const mh = menu.offsetHeight;
  const below = vh - r.bottom - 8;
  const above = r.top - 8;
  let top = r.bottom + 4;
  if (mh > below && above > below) top = Math.max(8, r.top - mh - 4);
  else if (top + mh > vh - 8) top = Math.max(8, vh - mh - 8);
  let left = r.left;
  if (left + width > vw - 8) left = Math.max(8, vw - width - 8);
  menu.style.top = `${Math.round(top)}px`;
  menu.style.left = `${Math.round(left)}px`;
  menu.style.visibility = "";
}

function buildOptions(select, menu, filterText) {
  menu.replaceChildren();
  const list = document.createElement("div");
  list.className = "gs-options";
  list.setAttribute("role", "listbox");
  menu.append(list);
  menu.tabIndex = -1;

  let groupEl = null;
  let groupLabelEl = null;
  const frag = document.createDocumentFragment();
  const query = (filterText || "").trim().toLowerCase();
  const items = [];

  for (const child of select.children) {
    if (child.tagName === "OPTGROUP") {
      const opts = [...child.querySelectorAll("option")].filter(o => !o.hidden);
      const visibleOpts = query ? opts.filter(o => o.textContent.toLowerCase().includes(query) || (child.label || "").toLowerCase().includes(query)) : opts;
      if (!visibleOpts.length) continue;
      groupEl = document.createElement("div");
      groupEl.className = "gs-group";
      groupLabelEl = document.createElement("div");
      groupLabelEl.className = "gs-group-label";
      groupLabelEl.textContent = child.label || "";
      groupEl.append(groupLabelEl);
      frag.append(groupEl);
      for (const o of visibleOpts) {
        const el = document.createElement("div");
        el.className = "gs-option";
        el.id = `${select.id || "gs"}-opt-${items.length}`;
        el.setAttribute("role", "option");
        el.textContent = o.textContent;
        el.dataset.value = o.value;
        const check = document.createElement("span");
        check.className = "gs-check";
        check.textContent = "✓";
        const labelSpan = document.createElement("span");
        labelSpan.className = "gs-option-text";
        labelSpan.textContent = o.textContent;
        el.replaceChildren(labelSpan, check);
        groupEl.append(el);
        items.push({ el, option: o });
      }
    } else if (child.tagName === "OPTION" && !child.hidden) {
      if (query && !child.textContent.toLowerCase().includes(query) && !child.value.toLowerCase().includes(query)) continue;
      const el = document.createElement("div");
      el.className = "gs-option";
      el.id = `${select.id || "gs"}-opt-${items.length}`;
      el.setAttribute("role", "option");
      const labelSpan = document.createElement("span");
      labelSpan.className = "gs-option-text";
      labelSpan.textContent = child.textContent;
      const check = document.createElement("span");
      check.className = "gs-check";
      check.textContent = "✓";
      el.append(labelSpan, check);
      el.dataset.value = child.value;
      frag.append(el);
      items.push({ el, option: child });
    }
  }
  list.append(frag);
  if (!items.length) {
    const empty = document.createElement("div");
    empty.className = "gs-empty";
    empty.textContent = "没有匹配的选项";
    list.append(empty);
  }

  for (const { el, option } of items) {
    el.addEventListener("mousedown", ev => ev.preventDefault());
    el.addEventListener("mouseenter", () => setActive(el));
    el.addEventListener("click", () => choose(option.value));
  }

  function setActive(el) {
    for (const i of items) i.el.classList.toggle("gs-active", i.el === el);
    items.find(i => i.el === el)?.el.scrollIntoView({ block: "nearest" });
  }

  function choose(value) {
    closeOpen();
    select.value = value;
    sync(select);
    select.dispatchEvent(new Event("change", { bubbles: true }));
    select.focus({ preventScroll: true });
  }

  return { items, setActive, choose };
}

function openMenu(select) {
  const w = wrappers.get(select);
  if (!w || select.disabled || select.options.length === 0) return;
  if (openBox && openBox.select === select) { closeOpen(); return; }
  closeOpen();

  const { wrapper, trigger } = w;
  const menu = document.createElement("div");
  menu.className = "gs-menu";
  menu.setAttribute("role", "presentation");

  let searchInput = null;
  let searchWrap = null;
  const ensureSearch = () => {
    const optionCount = select.options.length;
    const need = optionCount > 12 || select.id === "route-menu" || select.id === "scene-jump" || select.id === "constraint-filter";
    if (need && !searchInput) {
      searchWrap = document.createElement("div");
      searchWrap.className = "gs-search-wrap";
      searchInput = document.createElement("input");
      searchInput.type = "text";
      searchInput.className = "gs-search";
      searchInput.placeholder = "筛选选项…";
      searchInput.setAttribute("aria-label", "筛选选项");
      searchInput.autocomplete = "off";
      searchWrap.append(searchInput);
      menu.prepend(searchWrap);
      bindSearch();
    } else if (!need && searchWrap) {
      searchWrap.remove();
      searchWrap = null;
      searchInput = null;
    }
  };

  menu.addEventListener("mousedown", e => { if (e.target !== searchInput) e.preventDefault(); });
  document.body.append(menu);
  wrapper.classList.add("gs-open");
  trigger.setAttribute("aria-expanded", "true");
  w.menu = menu;

  let currentList = buildOptions(select, menu, "");

  let activeIdx = 0;
  function highlight(idx) {
    if (!currentList.items.length) return;
    activeIdx = (idx + currentList.items.length) % currentList.items.length;
    for (let i = 0; i < currentList.items.length; i++) {
      const on = i === activeIdx;
      currentList.items[i].el.classList.toggle("gs-active", on);
      if (on) {
        trigger.setAttribute("aria-activedescendant", currentList.items[i].el.id);
        currentList.items[i].el.scrollIntoView({ block: "nearest" });
      }
    }
  }
  syncOptions(select, menu);
  activeIdx = Math.max(0, currentList.items.findIndex(i => i.option.value === select.value));
  highlight(activeIdx);

  function onDocPointer(e) {
    if (!wrapper.contains(e.target) && !menu.contains(e.target)) closeOpen();
  }
  function onDocFocus(e) {
    if (!wrapper.contains(e.target) && !menu.contains(e.target)) closeOpen();
  }
  function onViewport() { if (openBox && openBox.select === select) positionMenu({ trigger, menu }); }

  menu.addEventListener("keydown", e => {
    e.stopPropagation();
    if (e.key === "ArrowDown") { e.preventDefault(); highlight(activeIdx + 1); }
    else if (e.key === "ArrowUp") { e.preventDefault(); highlight(activeIdx - 1); }
    else if (e.key === "Home") { e.preventDefault(); highlight(0); }
    else if (e.key === "End") { e.preventDefault(); highlight(currentList.items.length - 1); }
    else if (e.key === "Enter" && document.activeElement !== searchInput) { e.preventDefault(); if (currentList.items[activeIdx]) currentList.choose(currentList.items[activeIdx].option.value); }
    else if (e.key === "Escape") { e.preventDefault(); closeOpen(); trigger.focus({ preventScroll: true }); }
    else if (e.key === "Tab") { closeOpen(); }
  });

  function bindSearch() {
    searchInput.addEventListener("input", () => {
      currentList = buildOptions(select, menu, searchInput.value);
      activeIdx = 0;
      highlight(0);
      syncOptions(select, menu);
      positionMenu({ trigger, menu });
    });
    searchInput.addEventListener("keydown", e => {
      if (e.key === "Enter") {
        e.preventDefault();
        e.stopPropagation();
        if (currentList.items[activeIdx]) currentList.choose(currentList.items[activeIdx].option.value);
      }
    });
  }

  ensureSearch();
  positionMenu({ trigger, menu });
  if (searchInput) requestAnimationFrame(() => searchInput.focus({ preventScroll: true }));
  else requestAnimationFrame(() => menu.focus({ preventScroll: true }));

  document.addEventListener("mousedown", onDocPointer, true);
  document.addEventListener("focusin", onDocFocus);
  window.addEventListener("resize", onViewport);
  window.addEventListener("scroll", onViewport, true);
  openCleanup = () => {
    menu.remove();
    w.menu = null;
    document.removeEventListener("mousedown", onDocPointer, true);
    document.removeEventListener("focusin", onDocFocus);
    window.removeEventListener("resize", onViewport);
    window.removeEventListener("scroll", onViewport, true);
  };
  openBox = { select, wrapper, trigger, menu };
  sync(select);
}

function enhance(select) {
  if (wrappers.has(select)) {
    const w = wrappers.get(select);
    if (openBox && openBox.select === select && !w.menu.contains(document.activeElement)) closeOpen();
    sync(select);
    return;
  }
  if (select.dataset.noCustom === "1") return;

  const wrapper = document.createElement("div");
  wrapper.className = "gs-select" + (select.closest(".route-menu") ? " gs-route" : "");

  const trigger = document.createElement("button");
  trigger.type = "button";
  trigger.className = "gs-trigger";
  trigger.setAttribute("aria-haspopup", "listbox");
  trigger.setAttribute("aria-expanded", "false");
  if (select.getAttribute("aria-label")) trigger.setAttribute("aria-label", select.getAttribute("aria-label"));
  trigger.tabIndex = -1;

  const label = document.createElement("span");
  label.className = "gs-label";
  const chevron = document.createElement("span");
  chevron.className = "gs-chevron";
  chevron.setAttribute("aria-hidden", "true");
  chevron.innerHTML = '<svg viewBox="0 0 16 16" width="12" height="12" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="square" stroke-linejoin="miter"><path d="m4 6 4 4 4-4"/></svg>';
  trigger.append(label, chevron);

  const w = { wrapper, trigger, label, menu: null, options: [], placeholder: select.getAttribute("data-placeholder") || "请选择" };
  wrappers.set(select, w);

  select.parentNode.insertBefore(wrapper, select);
  wrapper.append(trigger);
  wrapper.append(select);
  select.classList.add("gs-native");
  select.tabIndex = -1;
  select.setAttribute("aria-hidden", "true");

  trigger.addEventListener("click", e => { e.stopPropagation(); openMenu(select); });
  trigger.addEventListener("keydown", e => {
    e.stopPropagation();
    if (e.key === "ArrowDown" || e.key === "ArrowUp" || e.key === "Enter" || e.key === " " || e.key === "ArrowLeft" || e.key === "ArrowRight") {
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
        const idx = select.selectedIndex + (e.key === "ArrowRight" ? 1 : -1);
        const clamped = Math.max(0, Math.min(select.options.length - 1, idx));
        if (select.options[clamped]) {
          e.preventDefault();
          select.value = select.options[clamped].value;
          sync(select);
          select.dispatchEvent(new Event("change", { bubbles: true }));
        }
        return;
      }
      e.preventDefault();
      openMenu(select);
    } else if (e.key === "Escape") {
      closeOpen();
    }
  });

  select.addEventListener("change", () => sync(select));
  const mo = new MutationObserver(() => sync(select));
  mo.observe(select, { childList: true, subtree: true, characterData: true, attributes: true, attributeFilter: ["label", "disabled"] });

  sync(select);
}

function scan(root = document) {
  for (const sel of root.querySelectorAll("select")) enhance(sel);
  if (root !== document && root.tagName === "SELECT") enhance(root);
}

function initSelects() {
  scan(document);
  document.addEventListener("click", e => {
    const label = e.target.closest("label[for]");
    if (!label || e.defaultPrevented) return;
    const sel = document.getElementById(label.getAttribute("for"));
    if (!sel || sel.tagName !== "SELECT" || !wrappers.has(sel)) return;
    if (label.querySelector(".gs-trigger")) return;
    e.preventDefault();
    const w = wrappers.get(sel);
    w.trigger.focus({ preventScroll: true });
    openMenu(sel);
  });
  const rootObserver = new MutationObserver(mutations => {
    for (const m of mutations) {
      for (const node of m.addedNodes) {
        if (node.nodeType !== 1) continue;
        if (node.tagName === "SELECT") enhance(node);
        else if (node.querySelectorAll) scan(node);
      }
    }
  });
  rootObserver.observe(document.body, { childList: true, subtree: true });
}

function gsSyncSelects() { scan(document); }

function installSelectHooks() {
  for (const prop of ["value", "selectedIndex"]) {
    const desc = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, prop);
    if (desc && desc.set) {
      Object.defineProperty(HTMLSelectElement.prototype, prop, {
        configurable: true,
        enumerable: desc.enumerable,
        get() { return desc.get.call(this); },
        set(v) { desc.set.call(this, v); queueMicrotask(() => sync(this)); },
      });
    }
  }
}

export {
  initSelects,
  gsSyncSelects,
  installSelectHooks,
};
