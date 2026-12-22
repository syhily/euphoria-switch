function routeLines() {
  return Array.isArray(review.routeLines) ? review.routeLines : [];
}

function currentRouteLine() {
  if (!state.routeLine) return null;
  return routeLines().find(line => line.name === state.routeLine) || null;
}

function chainContinuousActive() {
  return Boolean(currentRouteLine() && state.routeContinuous && !review.pr && !["delivery", "game"].includes(state.reviewMode));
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

function chainBuildModel() {
  const line = currentRouteLine();
  if (!line) return { line: null, blocks: [], missingScenes: 0, totalItems: 0 };
  const blocks = [];
  let missingScenes = 0;
  for (const node of line.nodes) {
    const scene = sceneById.get(node.sceneId);
    if (!scene) { missingScenes++; continue; }
    const allItems = chainNodeAllItems(node);
    const matched = allItems.filter((entry, index) => (
      (!state.diffOnly || entry.changed) && matchesSearch(scene, entry) && matchesConstraint(entry, index, scene)
    ));
    blocks.push({ node, scene, allItems, matched });
  }
  const totalItems = blocks.reduce((sum, b) => sum + b.matched.length, 0);
  return { line, blocks, missingScenes, totalItems };
}

function renderChainInto(fragment, model) {
  const targetKeys = new Set();
  for (const block of model.blocks) for (const e of block.matched) targetKeys.add(e.key);
  readingTargets = targetKeys;

  let renderedBlocks = 0;
  for (const block of model.blocks) {
    const { node, scene, allItems } = block;
    const groupsAll = chainGroupEntries(allItems);
    const keep = new Set();
    groupsAll.forEach((group, i) => {
      if (!group.some(e => targetKeys.has(e.key))) return;
      for (let n = i - 1; n <= i + 1; n++) keep.add(n);
    });
    const groups = groupsAll.filter((_, i) => keep.has(i));
    if (!groups.length) continue;
    renderedBlocks++;

    const section = element("section", "route-chapter");
    section.dataset.scene = scene.id;
    section.dataset.order = String(node.order);

    const head = element("div", "route-chapter-head");
    head.append(element("strong", "route-chapter-title", `第 ${node.order} 段 · ${node.label}`));
    head.append(element("span", "route-chapter-stage", scene.stage));
    const tools = element("span", "route-chapter-tools");
    tools.append(
      button("跳到本段首句", () => {
        const firstKey = groups[0][0].key;
        const ref = library.entries.get(firstKey);
        if (ref) updateChainActiveScene(ref.scene.id);
        selectKey(firstKey, true);
      }),
      button("单场精读", () => openSingleSceneFromChain(scene.id)),
    );
    head.append(tools);
    section.append(head);

    const meta = element("p", "route-chapter-note");
    meta.textContent = `${scene.id} · ${node.note}`;
    section.append(meta);

    for (const group of groups) {
      const groupScene = routeOwnerScene(group[0]);
      if (!groupScene) continue;
      section.append(paragraph(groupScene, group));
    }
    fragment.append(section);
  }

  const empty = $("empty-filter");
  empty.hidden = renderedBlocks > 0;
}

function renderChainScene() {
  const model = chainBuildModel();
  if (!model.line) { renderScene(sceneById.get(state.activeScene)); return; }
  drawHeadings();
  const active = document.activeElement && document.activeElement.closest ? document.activeElement.closest(".entry") : null;
  const priorKey = selectedKey;
  const priorTop = priorKey && entryNodes.get(priorKey) ? entryNodes.get(priorKey).getBoundingClientRect().top : null;

  const fragment = document.createDocumentFragment();
  entryNodes.clear();
  renderChainInto(fragment, model);
  entriesNode.replaceChildren(fragment);

  const selectedNode = entryNodes.get(priorKey);
  if (selectedNode) {
    selectedNode.classList.add("current");
    for (const part of selectedNode.querySelectorAll(".part")) part.classList.toggle("active-part", part.dataset.key === priorKey);
    if (active) selectedNode.focus({ preventScroll: true });
    if (priorTop != null && priorTop > 0 && priorTop < window.innerHeight) {
      window.scrollBy(0, selectedNode.getBoundingClientRect().top - priorTop);
    }
  } else if (selectedKey) {
    closeInspector();
  }
  if (chainContinuousActive()) {
    $("scene-title").textContent = `人物线 · ${state.routeLine}`;
    $("view").value = state.reviewMode;
  }
  refreshChainHeader(model);
  refreshChainBatchBar(model);
}

function updateChainActiveScene(sceneId) {
  state.activeScene = sceneId;
  for (const tab of tabs) {
    const selected = tab.dataset.scene === sceneId;
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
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
  if (chainContinuousActive()) $("scene-title").textContent = `人物线 · ${state.routeLine}`;
  if (scene && chainContinuousActive()) {
    $("scene-kicker").textContent = `当前场 ${scene.id} · ${scene.stage}`;
    $("scene-meta").textContent = `共 ${model.line.nodes.length} 段连读节点 · ${model.missingScenes ? `未载入 ${model.missingScenes} 场` : "按本线区间连续显示"} · 视图：${(review.constraints.modes.find(m => m.id === state.reviewMode) || {}).label || state.reviewMode}`;
  }
  $("zen-progress").textContent = `${state.routeLine} · ${model.totalItems} 句`;
  const summary = $("route-line-summary");
  if (summary && model.line) {
    summary.textContent = `「${model.line.name}」共 ${model.line.nodes.length} 段${model.missingScenes ? `（未载入 ${model.missingScenes} 场）` : "全部载入"}；当前筛选显示 ${model.totalItems} 句。选稿与修改仍写回原场景。`;
  }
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

function openSingleSceneFromChain(sceneId) {
  state.routeContinuous = false;
  $("route-cont-check").checked = false;
  applyFilters();
  selectScene(sceneId);
  saveState();
}

function chainGoToScene(sceneId) {
  const model = chainBuildModel();
  if (!model.line) return false;
  const block = model.blocks.find(b => b.scene.id === sceneId);
  if (!block) { notify(`${sceneId} 不在人物线「${model.line.name}」的节点中`); return true; }
  if (!chainContinuousActive()) {
    selectScene(sceneId);
    return true;
  }
  const section = entriesNode.querySelector(`.route-chapter[data-scene="${sceneId}"]`);
  state.activeScene = sceneId;
  updateChainActiveScene(sceneId);
  let targetKey = block.matched[0]?.key || block.allItems[0]?.key;
  const firstKeyEl = section && section.querySelector(".part[data-key]");
  if (firstKeyEl) targetKey = firstKeyEl.dataset.key;
  if (targetKey && entryNodes.has(targetKey)) {
    selectKey(targetKey, false);
    const node = entryNodes.get(targetKey);
    node.focus({ preventScroll: true });
    node.scrollIntoView({ block: "start" });
  } else if (section) {
    section.scrollIntoView({ block: "start" });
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
  change(`${state.routeLine || "人物线"} · 选${baseLabel(base)} ${patches.length} 条`, withRechecks(patches), true);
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
    else notify("当前人物线范围内没有可清除的选择");
  } else {
    chainBatch(visible, kind, force);
  }
  $("override").checked = false;
}

function bindRouteLines() {
  const select = $("route-line-filter");
  if (!select) return;
  select.replaceChildren(new Option("按单场审校（不限人物线）", ""));
  for (const line of routeLines()) select.append(new Option(line.name, line.name));

  if (review.initialRoute && routeLines().some(l => l.name === review.initialRoute)) {
    state.routeLine = review.initialRoute;
    state.routeContinuous = true;
    state.full = true;
    state.activeBlock = null;
  }
  if (state.routeLine && !routeLines().some(l => l.name === state.routeLine)) state.routeLine = "";
  select.value = state.routeLine || "";
  $("route-cont-check").checked = state.routeContinuous !== false;
  $("route-cont-check").onchange = event => {
    state.routeContinuous = event.target.checked;
    applyFilters();
    saveState();
  };
  select.onchange = event => {
    state.routeLine = event.target.value;
    if (state.routeLine) {
      state.full = true;
      $("workspace-mode").value = "full";
      state.category = "all";
      state.stage = "all";
      state.activeBlock = null;
      state.diffOnly = false;
      state.query = $("search").value = "";
      $("diff-only").checked = false;
      state.routeContinuous = true;
      $("route-cont-check").checked = true;
    }
    applyFilters();
    saveState();
  };
  updateRouteSummaryText();
}

function updateRouteSummaryText() {
  const summary = $("route-line-summary");
  if (!summary) return;
  const line = currentRouteLine();
  if (!line) { summary.textContent = ""; return; }
  if (["delivery", "game"].includes(state.reviewMode)) {
    summary.textContent = `已选人物线「${line.name}」：${state.reviewMode === "game" ? "游戏预览" : "提交稿"}模式按单场显示；切回对照/焦点/冷读等视图即恢复跨场连读。`;
    return;
  }
  summary.textContent = `「${line.name}」共 ${line.nodes.length} 段节点；连读时按各段区间过滤显示，选项与台词同屏，选稿与修改仍写回原场景。`;
}
