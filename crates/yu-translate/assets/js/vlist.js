import { columns } from './delivery.js';
import { readingTargets } from './reading.js';
import { $, entriesNode, entryNodes, panel, state } from './review.js';
import { prefs } from './workbench.js';

const vs = {
  items: [],
  enabled: false,
  start: 0,
  end: 0,
  prefixes: null,
  heights: null,
  cache: new Map(),
  modelKey: "",
  scheduled: false,
  installed: false,
  onAfterRender: null,
  signature: "",
  lastAnchorKey: "",
};

function computeSignature() {
  return [prefs.size, prefs.leading, prefs.spacing, prefs.width, prefs.face, prefs.numbering, state.reviewMode, columns().join(","), document.body.classList.contains("inspecting"), entriesNode.clientWidth].join("|");
}

function estimateHeight(item) {
  const cached = vs.cache.get(item.hKey);
  if (cached != null) return cached;
  if (item.kind === "header") return 72;
  if (item.kind === "note") return 36;
  const group = item.group;
  const fontSize = prefs.size || 18;
  const leading = prefs.leading || 1.9;
  const spacing = prefs.spacing ?? 10;
  const width = entriesNode.clientWidth || 1000;
  const cols = Math.max(1, columns().length);
  const railW = panel.dataset.numbering === "off" ? 0 : 3.6 * 16;
  const linePx = Math.max(120, (width - railW - 90) / cols);
  const charsPerLine = Math.max(10, Math.floor(linePx / (fontSize * 0.96)));
  let maxLines = 1;
  for (const e of group) {
    const len = Math.max(Array.from(e.before || "").length, Array.from(e.after || "").length, Array.from(e.japanese || "").length);
    const lines = Math.max(1, Math.ceil(len / charsPerLine));
    if (lines > maxLines) maxLines = lines;
  }
  const blockLines = Math.max(maxLines, Math.ceil(group.length * 0.85));
  return Math.ceil(blockLines * fontSize * leading + Math.min(group.length, 8) * spacing * 0.6 + 10);
}

function rebuildMetrics(preserveCache = true) {
  const sig = computeSignature();
  if (!preserveCache || sig !== vs.signature) {
    vs.cache.clear();
    vs.signature = sig;
  }
  const n = vs.items.length;
  const heights = new Float64Array(n);
  const prefixes = new Float64Array(n + 1);
  for (let i = 0; i < n; i++) {
    heights[i] = estimateHeight(vs.items[i]);
    prefixes[i + 1] = prefixes[i] + heights[i];
  }
  vs.heights = heights;
  vs.prefixes = prefixes;
}

function listDocTop() {
  return entriesNode.getBoundingClientRect().top + window.scrollY;
}

function findIndexAtOffset(offset) {
  const p = vs.prefixes;
  if (!p || p.length <= 1) return 0;
  let lo = 0, hi = p.length - 1;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (p[mid] <= offset) lo = mid + 1;
    else hi = mid;
  }
  return Math.max(0, Math.min(vs.items.length - 1, lo - 1));
}

function stickyBottomY() {
  const bar = document.querySelector(".toolbar");
  const hb = bar ? bar.getBoundingClientRect().bottom : 0;
  const mh = $("manuscript-head");
  const mb = mh ? mh.getBoundingClientRect().bottom : 0;
  return Math.max(hb, mb, parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--header")) || 56);
}

function computeRange() {
  const n = vs.items.length;
  if (!n) return [0, 0];
  const vh = window.innerHeight || 800;
  const base = listDocTop();
  const topY = window.scrollY + stickyBottomY() - vh * 0.75;
  const botY = window.scrollY + vh * 2.2;
  const start = findIndexAtOffset(Math.max(0, topY - base));
  const endIdx = findIndexAtOffset(Math.max(0, botY - base));
  return [start, Math.min(n, Math.max(start + 1, endIdx + 6))];
}

function buildItemNode(item, index) {
  const node = item.render();
  node.dataset.vi = String(index);
  if (item.kind === "group") {
    for (const e of item.group) entryNodes.set(e.key, node);
  }
  return node;
}

function syncEntryNodes() {
  for (const [k, el] of entryNodes) {
    if (!el || !el.isConnected) entryNodes.delete(k);
  }
}

function measureAndUpdateSpacers() {
  const nodes = entriesNode.querySelectorAll("[data-vi]");
  if (!nodes.length || !vs.prefixes) return false;
  const base = listDocTop();
  const anchorY = window.scrollY + stickyBottomY();
  const anchorIdx = findIndexAtOffset(Math.max(0, anchorY - base));
  let deltaAboveAnchor = 0;
  let changed = false;
  const localHeights = new Map();

  for (const el of nodes) {
    const vi = Number(el.dataset.vi);
    if (!Number.isInteger(vi) || vi < 0 || vi >= vs.items.length) continue;
    const h = el.getBoundingClientRect().height;
    if (h > 0 && Math.abs(vs.heights[vi] - h) > 1.5) {
      localHeights.set(vi, { h, bottom: el.getBoundingClientRect().bottom });
    }
  }
  if (!localHeights.size) return false;

  for (const [vi, info] of localHeights) {
    const diff = info.h - vs.heights[vi];
    vs.cache.set(vs.items[vi].hKey, info.h);
    vs.heights[vi] = info.h;
    for (let j = vi + 1; j < vs.prefixes.length; j++) vs.prefixes[j] += diff;
    if (vi < anchorIdx && info.bottom <= anchorY + 20) deltaAboveAnchor += diff;
    changed = true;
  }
  updateSpacers();
  if (Math.abs(deltaAboveAnchor) > 1) {
    window.scrollBy(0, deltaAboveAnchor);
  }
  return changed;
}

function updateSpacers() {
  if (!vs.prefixes) return;
  const topSp = entriesNode.querySelector(".vs-top-spacer");
  const botSp = entriesNode.querySelector(".vs-bottom-spacer");
  if (topSp) topSp.style.height = `${Math.round(vs.prefixes[vs.start] || 0)}px`;
  if (botSp) {
    const total = vs.prefixes[vs.items.length] || 0;
    const endH = vs.prefixes[vs.end] || 0;
    botSp.style.height = `${Math.max(0, Math.round(total - endH))}px`;
  }
}

function renderRange(start, end, force = false) {
  if (!vs.enabled) return;
  const n = vs.items.length;
  if (!n) {
    entryNodes.clear();
    entriesNode.replaceChildren();
    return;
  }
  start = Math.max(0, Math.min(n - 1, start));
  end = Math.min(n, Math.max(start + 1, end));

  if (!force && start === vs.start && end === vs.end) {
    updateSpacers();
    return;
  }

  entryNodes.clear();
  const fragment = document.createDocumentFragment();
  const topSp = document.createElement("div");
  topSp.className = "vs-top-spacer";
  topSp.style.height = `${Math.round(vs.prefixes[start] || 0)}px`;
  topSp.setAttribute("aria-hidden", "true");
  fragment.append(topSp);

  for (let i = start; i < end; i++) {
    fragment.append(buildItemNode(vs.items[i], i));
  }

  const botSp = document.createElement("div");
  botSp.className = "vs-bottom-spacer";
  botSp.style.height = `${Math.max(0, Math.round((vs.prefixes[n] || 0) - (vs.prefixes[end] || 0)))}px`;
  botSp.setAttribute("aria-hidden", "true");
  fragment.append(botSp);

  entriesNode.replaceChildren(fragment);
  vs.start = start;
  vs.end = end;
  measureAndUpdateSpacers();
  updateSpacers();
  if (vs.onAfterRender) vs.onAfterRender(start, end);
}

function schedule() {
  if (!vs.enabled || vs.scheduled || document.documentElement.classList.contains("vt-busy")) return;
  vs.scheduled = true;
  requestAnimationFrame(() => {
    vs.scheduled = false;
    if (!vs.enabled || !vs.prefixes) return;
    const [s, e] = computeRange();
    if (s !== vs.start || e !== vs.end || !entriesNode.querySelector(".vs-top-spacer")) renderRange(s, e);
  });
}

function installListeners() {
  if (vs.installed) return;
  vs.installed = true;
  window.addEventListener("scroll", schedule, { passive: true });
  let resizeTimer = null;
  window.addEventListener("resize", () => {
    if (!vs.enabled) return;
    clearTimeout(resizeTimer);
    resizeTimer = setTimeout(() => {
      rebuildMetrics(true);
      renderRange(...computeRange(), true);
    }, 80);
  }, { passive: true });
}

function mount({ items, startIndex = 0, onAfterRender = null, align = "top" }) {
  installListeners();
  const prevEnabled = vs.enabled;
  const oldItems = vs.items;
  const sameModel = prevEnabled && vs.cache.size > 0;
  vs.items = items;
  vs.enabled = true;
  vs.onAfterRender = onAfterRender;
  rebuildMetrics(sameModel);
  entryNodes.clear();

  const n = items.length;
  vs.modelKey = String(Math.random());
  entriesNode.dataset.vsig = vs.modelKey;
  if (!n) {
    entriesNode.replaceChildren();
    entryNodes.clear();
    return;
  }

  if (startIndex > 0) {
    scrollToItemIndex(startIndex, align);
  } else {
    window.scrollTo({ top: 0, behavior: "instant" });
    renderRange(0, Math.min(n, 45), true);
  }
}

function scrollToItemIndex(idx, align = "top") {
  if (!vs.prefixes || !vs.items.length) return;
  idx = Math.max(0, Math.min(vs.items.length - 1, idx));
  const vh = window.innerHeight || 800;
  const offset = vs.prefixes[idx] || 0;
  const estS = findIndexAtOffset(Math.max(0, offset - vh * 0.4));
  const estE = Math.min(vs.items.length, findIndexAtOffset(offset + vh * 1.6) + 4);
  if (idx < vs.start || idx >= vs.end || !entriesNode.querySelector(".vs-top-spacer")) {
    renderRange(estS, estE, true);
  }
  const measureReal = () => {
    const el = entriesNode.querySelector(`[data-vi="${idx}"]`);
    if (!el) return null;
    const mh = $("manuscript-head");
    const bar = document.querySelector(".toolbar");
    const sticky = Math.max(mh ? mh.getBoundingClientRect().bottom : 0, bar ? bar.getBoundingClientRect().bottom : 0, 56);
    const currentTop = el.getBoundingClientRect().top;
    const targetScreenTop = align === "center" ? sticky + (vh - sticky) * 0.25 : sticky + 8;
    window.scrollBy(0, currentTop - targetScreenTop);
    return true;
  };
  measureReal();
  const [s, e] = computeRange();
  if (s !== vs.start || e !== vs.end || !entriesNode.querySelector(`[data-vi="${idx}"]`)) {
    renderRange(s, e, true);
  }
  measureReal();
}

function unmount() {
  if (!vs.enabled) return;
  vs.enabled = false;
  vs.items = [];
  vs.prefixes = null;
  vs.heights = null;
  delete entriesNode.dataset.vsig;
}

function findIndexForKey(key) {
  return vs.items.findIndex(it => it.kind === "group" && it.group.some(g => g.key === key));
}

function keyOrder() {
  if (vs.keyOrderCache && vs.keyOrderFor === vs.items) return vs.keyOrderCache;
  const out = [];
  for (const it of vs.items) {
    if (it.kind === "group") {
      for (const e of it.group) if (readingTargets.has(e.key)) out.push(e.key);
    }
  }
  vs.keyOrderCache = out;
  vs.keyOrderFor = vs.items;
  return out;
}

function sceneHeaderIndices(sceneId) {
  const out = [];
  for (let i = 0; i < vs.items.length; i++) {
    const it = vs.items[i];
    if (it.kind === "header" && it.sceneId === sceneId) out.push(i);
  }
  if (!out.length) {
    for (let i = 0; i < vs.items.length; i++) {
      if (vs.items[i].sceneId === sceneId) { out.push(i); break; }
    }
  }
  return out;
}

function updateItems(items, onAfterRender = null) {
  if (!vs.enabled) return false;
  const prevStart = vs.start, prevEnd = vs.end;
  vs.items = items;
  vs.keyOrderCache = null;
  if (onAfterRender) vs.onAfterRender = onAfterRender;
  rebuildMetrics(true);
  const n = items.length;
  if (!n) { entriesNode.replaceChildren(); entryNodes.clear(); vs.start = vs.end = 0; return true; }
  const start = Math.min(prevStart, n - 1);
  const end = Math.min(n, Math.max(start + 1, prevEnd > prevStart ? prevEnd : start + 30));
  const y = window.scrollY;
  renderRange(start, end, true);
  window.scrollTo({ top: y, behavior: "instant" });
  return true;
}

function ensureKeyMounted(key, align = "center") {
  if (!vs.enabled) return entryNodes.get(key) || null;
  const idx = findIndexForKey(key);
  if (idx === -1) return null;
  let node = entryNodes.get(key);
  if (node && node.isConnected) {
    const el = entriesNode.querySelector(`[data-vi="${idx}"]`);
    if (el && Number(el.dataset.vi) === idx) {
      const r = el.getBoundingClientRect();
      const sticky = stickyBottomY();
      if (align !== "center" && r.top >= sticky - 4 && r.bottom <= window.innerHeight - 8) return node;
    }
  }
  scrollToItemIndex(idx, align);
  return entryNodes.get(key) || null;
}

function ensureItemMounted(idx, align = "center") {
  if (!vs.enabled) return null;
  scrollToItemIndex(idx, align);
  return entriesNode.querySelector(`[data-vi="${idx}"]`) || null;
}

const VirtualList = {
  keyOrder,
  sceneHeaderIndices,
  updateItems,
  mount,
  unmount,
  isActive: () => vs.enabled,
  items: () => vs.items,
  findIndexForKey,
  ensureKeyMounted,
  ensureItemMounted,
  ensureIndexMounted: ensureItemMounted,
  scrollToIndex: (idx, align) => scrollToItemIndex(idx, align),
  indexRange: () => [vs.start, vs.end],
  totalCount: () => vs.items.length,
  forceRefresh: () => {
    if (!vs.enabled) return;
    rebuildMetrics(false);
    renderRange(vs.start, vs.end, true);
  },
};

export {
  VirtualList,
};
