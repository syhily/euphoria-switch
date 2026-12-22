import { canBatch, drawHeadings } from './delivery.js';
import { closeInspector } from './inspector.js';
import { bookGroups, conflictByText } from './notebook.js';
import { withRechecks } from './quality.js';
import { setReadingTargets } from './reading.js';
import { $, applyFilters, baseLabel, busy, button, change, choicesFor, element, entriesNode, entryNodes, jump, library, matchesConstraint, matchesSearch, notify, offline, panel, renderScene, renderSceneConstraints, review, saveState, sceneById, selectScene, setBusy, state, storageKey, tabs, updateProgress } from './review.js';
import { VirtualList } from './vlist.js';
import { paragraph, post, prefs, selectKey, selectedKey, syncTimer } from './workbench.js';

function routeLines() {
  return Array.isArray(review.routeLines) ? review.routeLines : [];
}

function currentRouteLine() {
  if (!state.routeLine) return null;
  return routeLines().find(line => line.name === state.routeLine) || null;
}

function routeModeActive() {
  return Boolean(currentRouteLine());
}

function chainContinuousActive() {
  return Boolean(currentRouteLine() && state.routeContinuous !== false && !review.pr && !["delivery", "game"].includes(state.reviewMode));
}

function chainSceneOrder(line) {
  const map = new Map();
  line.nodes.forEach((node, i) => {
    if (!map.has(node.sceneId)) map.set(node.sceneId, i);
  });
  return map;
}

function entryInRouteNode(node, entry) {
  if (entry.pc == null) return false;
  if (node.full) return true;
  return (node.ranges || []).some(([lo, hi]) => lo <= entry.pc && entry.pc <= hi);
}

function routeOwnerScene(entry) {
  return library.entries.get(entry.key)?.scene || sceneById.get(state.activeScene);
}

function chainNodeContainsKey(line, key) {
  const entry = library.entries.get(key)?.entry;
  if (!entry || entry.pc == null) return false;
  const sid = Number(entry.key.split(":")[1]?.replace(/^s/, ""));
  return line.nodes.some(node => node.sid === sid && entryInRouteNode(node, entry));
}

function chainGroupEntries(entries) {
  const result = [];
  for (const entry of entries) {
    const last = result[result.length - 1];
    const owner = routeOwnerScene(entry);
    const ownerId = owner ? owner.id : entry.key;
    if (entry.line != null && last && last[0].line === entry.line && last[0]._chainOwner === ownerId) {
      last.push(entry);
    } else {
      result.push([entry]);
    }
  }
  return result;
}

function chainNodeAllItems(node) {
  const scene = sceneById.get(node.sceneId);
  if (!scene) return [];
  const items = scene.entries.filter(e => entryInRouteNode(node, e)).map(e => Object.assign({}, e, { _chainOwner: scene.id }));
  if (!review.pr && /^s\d+$/.test(node.sceneId)) {
    const choiceScene = sceneById.get("choices");
    if (choiceScene) {
      const opts = choiceScene.entries
        .filter(e => e.key.startsWith(`choice:${node.sceneId}:`) && entryInRouteNode(node, e))
        .map(e => Object.assign({}, e, { _chainOwner: "choices" }));
      if (opts.length) {
        items.push(...opts);
        items.sort((a, b) => {
          if (a.pc !== b.pc) return (a.pc ?? 0) - (b.pc ?? 0);
          const ao = a._chainOwner === "choices" ? 0 : 1;
          const bo = b._chainOwner === "choices" ? 0 : 1;
          return ao - bo;
        });
      }
    }
  }
  return items;
}

let chainModelCache = null;

let chainModelCacheSig = "";

function invalidateChainModel() { chainModelCacheSig = ""; }

function chainModelSignature() {
  const line = currentRouteLine();
  const sig = [
    state.routeLine || "",
    line ? line.nodes.length : 0,
    state.diffOnly ? 1 : 0,
    state.query,
    state.constraintFilter,
    state.constraintFilter.startsWith("notes") ? Object.keys(state.notes || {}).length : "",
    state.constraintFilter === "conflicts" ? conflictByText.size : "",
    state.constraintFilter === "risk" ? Object.keys(state.checks || {}).length : "",
    state.constraintFilter === "deferred" ? Object.keys(state.deferred || {}).length : "",
    state.constraintFilter === "flagged" ? Object.keys(state.flags || {}).length : "",
    sceneById.size,
    line ? line.nodes.reduce((acc, n) => acc + (sceneById.get(n.sceneId)?.entries.length || 0), 0) : 0,
  ];
  if (["chosen", "custom", "pending"].includes(state.constraintFilter)) sig.push(Object.keys(state.choices).length, Object.values(state.choices).reduce((s, g) => s + Object.keys(g).length, 0));
  return sig.join("|");
}

function chainBuildModel(force = false) {
  const line = currentRouteLine();
  if (!line) return { line: null, blocks: [], missingScenes: 0, totalItems: 0 };
  const sig = chainModelSignature();
  if (!force && chainModelCache && chainModelCacheSig === sig && chainModelCache.line === line) return chainModelCache;

  const blocks = [];
  let missingScenes = 0;
  const nodesWithContent = new Set();
  for (const node of line.nodes) {
    const scene = sceneById.get(node.sceneId);
    if (!scene) { missingScenes++; continue; }
    const allItems = chainNodeAllItems(node);
    const matched = allItems.filter((entry, index) => (
      (!state.diffOnly || entry.changed) && matchesSearch(scene, entry) && matchesConstraint(entry, index, scene)
    ));
    const groupsAll = chainGroupEntries(allItems);
    const targetKeys = new Set(matched.map(e => e.key));
    const keep = new Set();
    groupsAll.forEach((group, i) => {
      if (!group.some(e => targetKeys.has(e.key))) return;
      for (let n = i - 1; n <= i + 1; n++) keep.add(n);
    });
    const groups = groupsAll.filter((_, i) => keep.has(i));
    if (groups.length) nodesWithContent.add(node.order);
    blocks.push({ node, scene, allItems, matched, groups, targetKeys });
  }
  const totalItems = blocks.reduce((sum, b) => sum + b.matched.length, 0);
  chainModelCache = { line, blocks, missingScenes, totalItems, nodesWithContent };
  chainModelCacheSig = sig;
  return chainModelCache;
}

function chainBuildItems(model) {
  const targetKeys = new Set();
  for (const block of model.blocks) for (const e of block.matched) targetKeys.add(e.key);
  setReadingTargets(targetKeys);

  const items = [];
  const sceneSeen = new Map();
  const sectionScenes = [];
  for (const block of model.blocks) {
    const { node, scene, allItems, groups } = block;
    if (!groups || !groups.length) continue;
    const occurrence = (sceneSeen.get(scene.id) || 0) + 1;
    sceneSeen.set(scene.id, occurrence);

    items.push({
      kind: "header",
      hKey: `h:${node.order}`,
      sceneId: scene.id,
      order: node.order,
      render: () => {
        const section = element("section", "route-chapter route-chapter-shell");
        section.id = `route-node-${node.order}`;
        section.dataset.scene = scene.id;
        section.dataset.order = String(node.order);

        const head = element("div", "route-chapter-head");
        const seq = element("span", "route-chapter-seq", occurrence > 1 ? `${scene.id}（续）` : scene.id);
        head.append(seq);
        head.append(element("strong", "route-chapter-title", `第 ${node.order} 段 · ${node.label}`));
        head.append(element("span", "route-chapter-stage", scene.stage));
        const tools = element("span", "route-chapter-tools");
        tools.append(
          button("本段首句", () => {
            const firstKey = groups[0][0].key;
            const ref = library.entries.get(firstKey);
            if (ref) updateChainActiveScene(ref.scene.id);
            selectKey(firstKey, true);
          }),
          button("单场精读", () => openSingleSceneFromChain(scene.id)),
        );
        head.append(tools);
        section.append(head);
        return section;
      },
    });
    items.push({
      kind: "note",
      hKey: `n:${node.order}`,
      sceneId: scene.id,
      render: () => {
        const p = element("p", "route-chapter-note route-chapter-shell-note", node.note);
        p.dataset.scene = scene.id;
        return p;
      },
    });
    for (const group of groups) {
      const groupScene = routeOwnerScene(group[0]);
      if (!groupScene) continue;
      items.push({
        kind: "group",
        hKey: `g:${group[0].key}:${group.length}`,
        sceneId: groupScene.id,
        group,
        render: () => {
          const row = paragraph(groupScene, group);
          row.dataset.scene = groupScene.id;
          return row;
        },
      });
    }
    sectionScenes.push(scene.id);
  }
  return { items, sectionScenes, renderedBlocks: sceneSeen.size };
}

function highlightChainSelection(start, end) {
  const inRange = new Set();
  for (const k of entryNodes.keys()) {
    if (library.entries.get(k)?.scene?.id === state.activeScene) inRange.add(k);
  }
  for (const node of entriesNode.querySelectorAll(".entry")) {
    const key = node.dataset.key;
    if (!key) continue;
    const parts = node.querySelectorAll(".part");
    let isSel = false;
    for (const p of parts) {
      const on = p.dataset.key === selectedKey;
      p.classList.toggle("active-part", on);
      if (on) isSel = true;
    }
    node.classList.toggle("current", isSel);
    for (const lbl of node.querySelectorAll(".line-number")) {
      lbl.classList.toggle("active-line", (lbl.dataset.keys || "").split(" ").includes(selectedKey));
    }
  }
}

function renderChainScene(options = {}) {
  const model = chainBuildModel();
  if (!model.line) {
    VirtualList.unmount();
    renderScene(sceneById.get(state.activeScene));
    return;
  }
  drawHeadings();
  if (!model.itemsBuilt) {
    const built = chainBuildItems(model);
    model.itemsBuilt = built.items;
    model.sectionScenes = built.sectionScenes;
  }
  const items = model.itemsBuilt;
  $("empty-filter").hidden = items.length > 0;

  if (items.length) {
    if ((VirtualList.isActive() || options.preserveScroll)) {
      if (VirtualList.isActive()) {
        VirtualList.updateItems(items, () => {
          highlightChainSelection();
          syncChainActiveFromViewport(true);
        });
      } else {
        VirtualList.mount({
          items,
          startIndex: Math.max(0, model.line.nodes.findIndex(n => n.sceneId === state.activeScene)),
          onAfterRender: () => {
            highlightChainSelection();
            syncChainActiveFromViewport(true);
          },
        });
      }
    } else {
      VirtualList.mount({
        items,
        startIndex: 0,
        onAfterRender: () => {
          highlightChainSelection();
          syncChainActiveFromViewport(true);
        },
      });
    }
    highlightChainSelection();
  } else {
    VirtualList.unmount();
    entryNodes.clear();
    entriesNode.replaceChildren();
  }

  $("scene-title").textContent = `路线 · ${state.routeLine}`;
  $("view").value = state.reviewMode;
  refreshChainHeader(model);
  refreshChainBatchBar(model);
}

function syncChainActiveFromViewport(silent = false) {
  if (!chainContinuousActive() || busy) return;
  const stickyBottom = ($("manuscript-head")?.getBoundingClientRect().bottom || parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--header") || "56")) + 16;
  const nodes = entriesNode.querySelectorAll("[data-scene]");
  let currentScene = null;
  for (const n of nodes) {
    const r = n.getBoundingClientRect();
    if (r.height === 0) continue;
    if (r.top <= stickyBottom + 8) currentScene = n.dataset.scene;
    else break;
  }
  if (!currentScene) {
    const first = nodes[0];
    if (first) currentScene = first.dataset.scene;
  }
  if (currentScene && currentScene !== state.activeScene && sceneById.has(currentScene)) {
    updateChainActiveScene(currentScene);
    if (!silent) updateProgress();
  }
}

function updateChainActiveScene(sceneId) {
  state.activeScene = sceneId;
  for (const tab of tabs) {
    const selected = tab.dataset.scene === sceneId && !tab.hidden;
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
    if (selected) panel.setAttribute("aria-labelledby", tab.id);
  }
  jump.value = sceneId;
  const scene = sceneById.get(sceneId);
  if (scene) {
    $("scene-kicker").textContent = `${state.routeLine} · 当前场 ${scene.id} · ${scene.stage}`;
    if (!$("scene-constraints").hidden) renderSceneConstraints(scene);
  }
}

function refreshChainHeader(model) {
  const scene = sceneById.get(state.activeScene) || model.blocks[0]?.scene;
  $("scene-title").textContent = `路线 · ${state.routeLine}`;
  if (scene) {
    $("scene-kicker").textContent = `当前场 ${scene.id} · ${scene.stage}`;
    $("scene-meta").textContent = `共 ${model.line.nodes.length} 段 · ${new Set(model.line.nodes.map(n => n.sceneId)).size} 场 · ${model.missingScenes ? `未载入 ${model.missingScenes} 场` : "按剧情顺序连续展示"} · 视图：${(review.constraints.modes.find(m => m.id === state.reviewMode) || {}).label || state.reviewMode}`;
  }
  $("zen-progress").textContent = `${state.routeLine} · ${model.totalItems} 句`;
  renderRouteSidebarHead(model);
}

function renderRouteSidebarHead(model) {
  const box = $("route-sidebar-head");
  if (!box) return;
  if (!routeModeActive()) {
    if (!box.hidden) {
      box.hidden = true;
      box.dataset.sig = "";
      box.replaceChildren();
    }
    return;
  }
  const line = model.line || currentRouteLine();
  const sig = `${line.name}|${chainContinuousActive()}|${state.reviewMode}|${Boolean(review.pr)}`;
  if (box.dataset.sig === sig) return;
  box.dataset.sig = sig;
  box.hidden = false;
  box.replaceChildren();
  const scenes = new Set(line.nodes.map(n => n.sceneId)).size;
  box.append(element("strong", "route-sidebar-title", line.name));
  box.append(element("p", "route-sidebar-meta", `${scenes} 场 · ${line.nodes.length} 段 · 剧情顺序`));
  const actions = element("div", "route-sidebar-actions");
  if (chainContinuousActive()) {
    actions.append(button("从头开始读", () => {
      const firstSection = entriesNode.querySelector(".route-chapter");
      if (!firstSection) return;
      firstSection.scrollIntoView({ block: "start" });
      const firstKey = firstSection.querySelector(".part[data-key]")?.dataset.key;
      if (firstKey) {
        const owner = library.entries.get(firstKey)?.scene;
        if (owner) updateChainActiveScene(owner.id);
        selectKey(firstKey, false);
      }
    }));
  } else {
    actions.append(button("连续连读全文", () => setRouteContinuous(true)));
  }
  box.append(actions);
  const hintText = review.pr
    ? "PR 审校按单场对照；左侧已按本线剧情顺序排列。"
    : (["delivery", "game"].includes(state.reviewMode)
      ? "当前视图按单场显示；切回对照校／冷读等视图即恢复路线连续阅读。"
      : (chainContinuousActive() ? "左侧仅列本线场景（按剧情先后），点场景跳转；右侧跨场连续展示。" : "单场精读中；点「连续连读全文」恢复整线连读。"));
  box.append(element("p", "route-sidebar-hint", hintText));
}

function refreshChainBatchBar(model) {
  const all = [];
  const seen = new Set();
  for (const block of model.blocks) {
    for (const e of block.matched) {
      if (seen.has(e.key)) continue;
      seen.add(e.key);
      all.push(e);
    }
  }
  const count = all.filter(e => e.changed).length;
  const eligible = all.filter(e => e.initialChange && canBatch(routeOwnerScene(e), e, $("override").checked)).length;
  $("scope").textContent = `${count} 条变更 · 可批选 ${eligible}（本线）`;
  $("scene-old").disabled = $("scene-new").disabled = !eligible || state.reviewMode === "delivery";
  $("scene-clear").disabled = state.reviewMode === "blind" || !$("override").checked || !count || state.reviewMode === "delivery";
  for (const base of ["old", "new"]) $("scene-" + base).textContent = ($("override").checked ? "覆盖为" : "剩余选") + baseLabel(base);
}

function setRouteContinuous(continuous) {
  state.routeContinuous = continuous;
  applyFilters();
  saveState();
}

function exitRouteMode() {
  state.routeLine = "";
  state.routeContinuous = true;
  const select = $("route-menu");
  if (select) select.value = "";
  applyFilters();
  saveState();
}

function openSingleSceneFromChain(sceneId) {
  state.routeContinuous = false;
  applyFilters();
  selectScene(sceneId);
  saveState();
}

function chainGoToScene(sceneId, options = {}) {
  const model = chainBuildModel();
  if (!model.line) return false;
  const matches = model.blocks.filter(b => b.scene.id === sceneId);
  if (!matches.length) { notify(`${sceneId} 不在路线「${model.line.name}」中`); return true; }
  if (!chainContinuousActive()) {
    selectScene(sceneId);
    return true;
  }
  updateChainActiveScene(sceneId);
  if (VirtualList.isActive()) {
    const indices = VirtualList.sceneHeaderIndices(sceneId);
    const [curStart] = VirtualList.indexRange();
    let chosenIdx = indices[0];
    if (!options.first) {
      for (const i of indices) { if (i > curStart - 2) { chosenIdx = i; break; } }
    } else {
      chosenIdx = indices[0];
    }
    VirtualList.scrollToIndex(chosenIdx, "top");
    const items = VirtualList.items();
    for (let j = chosenIdx; j < items.length; j++) {
      if (j > chosenIdx && items[j].kind === "header") break;
      if (items[j].kind === "group" && items[j].group[0]) {
        selectKey(items[j].group[0].key, false);
        break;
      }
    }
    syncChainActiveFromViewport(true);
    saveState();
    return true;
  }
  saveState();
  return true;
}

function chainVisibleItems() {
  const model = chainBuildModel();
  const out = [];
  const seen = new Set();
  for (const block of model.blocks) {
    for (const e of block.matched) {
      if (seen.has(e.key)) continue;
      seen.add(e.key);
      out.push(e);
    }
  }
  return out;
}

function chainPendingItems() {
  const model = chainBuildModel();
  const out = [];
  const seen = new Set();
  for (const block of model.blocks) {
    for (const e of block.matched) {
      if (seen.has(e.key)) continue;
      seen.add(e.key);
      const s = routeOwnerScene(e);
      if (!s || state.finished[s.id]) continue;
      if (state.constraintFilter === "deferred") { if (state.deferred[e.key]) out.push(e); continue; }
      if (state.deferred[e.key] || state.locks[e.key]) continue;
      if (["risk", "notes", "flagged", "unresolved", "conflicts", "layout"].includes(state.constraintFilter) || state.constraintFilter.startsWith("issue:")) {
        out.push(e);
      } else if (e.changed && !choicesFor(s.id)[e.key]) {
        out.push(e);
      }
    }
  }
  return out;
}

function chainBatch(entries, base, force = false) {
  const groups = new Map();
  for (const e of entries) {
    if (!e.initialChange || !canBatch(routeOwnerScene(e), e, force)) continue;
    const s = routeOwnerScene(e);
    if (!groups.has(s.id)) groups.set(s.id, { scene: s, keys: [] });
    groups.get(s.id).keys.push(e.key);
  }
  const patches = [];
  for (const { scene, keys } of groups.values()) {
    for (const key of keys) {
      if (state.locks[key] || state.finished[scene.id]) continue;
      patches.push(["choices", key, choicesFor(scene.id)[key] || null, base, scene.id]);
    }
  }
  if (!patches.length) { notify("本范围的译文均已处理或受保护"); return; }
  change(`${state.routeLine || "路线"} · 选${baseLabel(base)} ${patches.length} 条`, withRechecks(patches), true);
}

function chainBatchVisible(kind) {
  const visible = chainVisibleItems();
  const force = $("override").checked;
  if (kind === "clear") {
    const patches = [];
    for (const e of visible) {
      const s = routeOwnerScene(e);
      if (state.locks[e.key] || state.finished[s.id]) continue;
      if (choicesFor(s.id)[e.key]) patches.push(["choices", e.key, choicesFor(s.id)[e.key], null, s.id]);
    }
    if (patches.length) change(`${state.routeLine} · 清除未锁定选择 ${patches.length} 条`, patches, true);
    else notify("当前路线范围内没有可清除的选择");
  } else {
    chainBatch(visible, kind, force);
  }
  $("override").checked = false;
}

function syncRouteChrome(visibleScenes) {
  const active = routeModeActive();
  document.body.dataset.routeMode = active ? "active" : "";
  document.body.dataset.chainContinuous = chainContinuousActive() ? "1" : "0";
  const menu = $("route-menu");
  if (menu && menu.value !== (state.routeLine || "")) menu.value = state.routeLine || "";
  const exitBtn = $("exit-route");
  if (exitBtn) exitBtn.hidden = !active;
  const seqByScene = new Map(visibleScenes.map((s, i) => [s.id, i + 1]));
  for (const tab of tabs) {
    let badge = tab.querySelector(".tab-order");
    const seq = seqByScene.get(tab.dataset.scene);
    if (active && seq) {
      const nameCell = tab.querySelector(".tab-name") || tab;
      if (!badge) {
        badge = element("span", "tab-order");
        nameCell.prepend(badge);
      } else if (badge.parentElement !== nameCell) {
        nameCell.prepend(badge);
      }
      badge.textContent = `${seq}.`;
      badge.hidden = false;
    } else if (badge) {
      badge.remove();
    }
  }
}

function updateRouteSummaryText() {
  if (!routeModeActive()) {
    renderRouteSidebarHead({ line: null, blocks: [] });
    return;
  }
  renderRouteSidebarHead(chainContinuousActive() ? chainBuildModel() : { line: currentRouteLine(), blocks: [] });
}

function routeMissingScenes(line) {
  return [...new Set(line.nodes.map(n => n.sceneId))].filter(id => !sceneById.has(id));
}

function requestRouteRefresh(nextRoute) {
  if (busy) return;
  clearTimeout(syncTimer);
  setBusy(true);
  document.querySelector("main").inert = true;
  notify(`正在载入「${nextRoute}」全部场景并进入路线连读…`);
  state.routeLine = nextRoute;
  state.routeContinuous = true;
  if (!review.full) {
    state.full = true;
  }
  $("workspace-mode").value = state.full ? "full" : "changes";
  state.category = "all";
  state.stage = "all";
  state.activeBlock = null;
  state.diffOnly = false;
  state.query = $("search").value = "";
  state.constraintFilter = "all";
  const targetLineObj = routeLines().find(l => l.name === nextRoute);
  state.activeScene = review.scenes.find(s => targetLineObj.nodes.some(n => n.sceneId === s.id))?.id || "";
  if (["game", "delivery"].includes(state.reviewMode)) state.reviewMode = review.pr ? "proposal" : "compare";
  state.anchor = { key: "", top: 0 };
  const copy = Object.assign({}, state);
  for (const k of bookGroups.concat(["revision", "reviewId", "syncRevision", "bookError"])) delete copy[k];
  copy.routeLine = nextRoute;
  post("refresh", { route: nextRoute, state: copy, preferences: prefs, revision: state.syncRevision }).then(() => {
    try { localStorage.removeItem(storageKey); } catch (error) {}
    setBusy(false);
    location.reload();
  }).catch(error => {
    setBusy(false);
    document.querySelector("main").inert = false;
    notify(`载入路线失败：${error.message}`, true);
    updateProgress();
  });
}

function bindRouteLines() {
  const select = $("route-menu");
  if (!select) return;
  select.replaceChildren(new Option("单场审校（不按路线）", ""));
  for (const line of routeLines()) select.append(new Option(`${line.name}（${new Set(line.nodes.map(n => n.sceneId)).size} 场）`, line.name));

  if (review.initialRoute && routeLines().some(l => l.name === review.initialRoute)) {
    state.routeLine = review.initialRoute;
    state.routeContinuous = true;
    state.full = true;
    state.activeBlock = null;
  }
  if (state.routeLine && !routeLines().some(l => l.name === state.routeLine)) state.routeLine = "";
  select.value = state.routeLine || "";
  select.onchange = event => {
    const next = event.target.value;
    if (next) {
      const targetLine = routeLines().find(l => l.name === next);
      if (targetLine && routeMissingScenes(targetLine).length) {
        if (offline) {
          notify(`离线页未导出「${next}」的全部场景；请运行 ./tools/build/review.sh --route ${next} 在线连读整条路线。`, true);
        } else {
          requestRouteRefresh(next);
        }
        select.value = state.routeLine || "";
        return;
      }
    }
    state.routeLine = next;
    if (next) {
      state.full = true;
      $("workspace-mode").value = "full";
      state.category = "all";
      state.stage = "all";
      state.activeBlock = null;
      state.diffOnly = false;
      state.query = $("search").value = "";
      state.constraintFilter = "all";
      $("constraint-filter").value = "all";
      $("diff-only").checked = false;
      state.routeContinuous = true;
      state.activeScene = "";
      if (["game", "delivery"].includes(state.reviewMode)) {
        state.reviewMode = review.pr ? "proposal" : "compare";
      }
    } else {
      state.routeContinuous = true;
    }
    closeInspector();
    applyFilters();
    if (next && chainContinuousActive()) {
      const firstSection = entriesNode.querySelector(".route-chapter");
      if (firstSection) firstSection.scrollIntoView({ block: "start" });
    }
    saveState();
  };
  $("exit-route").onclick = exitRouteMode;
}

let chainScrollTick = false;

function bindChainScroll() {
  window.addEventListener("scroll", () => {
    if (!routeModeActive() || !chainContinuousActive() || busy) return;
    if (chainScrollTick) return;
    chainScrollTick = true;
    requestAnimationFrame(() => {
      chainScrollTick = false;
      syncChainActiveFromViewport(false);
    });
  }, { passive: true });
}

export {
  bindChainScroll,
  bindRouteLines,
  chainBatchVisible,
  chainBuildModel,
  chainContinuousActive,
  chainGoToScene,
  chainNodeContainsKey,
  chainPendingItems,
  chainSceneOrder,
  currentRouteLine,
  exitRouteMode,
  refreshChainBatchBar,
  refreshChainHeader,
  renderChainScene,
  routeModeActive,
  setRouteContinuous,
  syncRouteChrome,
  updateChainActiveScene,
  updateRouteSummaryText,
};
