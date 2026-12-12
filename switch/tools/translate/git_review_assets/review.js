(() => {
  "use strict";

  const review = JSON.parse(document.getElementById("review-data").textContent);
  const storageKey = `translation-review:${review.reviewId}`;
  const tabs = [...document.querySelectorAll('[role="tab"]')];
  const panel = document.getElementById("scene-panel");
  const entriesNode = document.getElementById("entries");
  const jump = document.getElementById("scene-jump");
  const applyButton = document.getElementById("apply-button");
  const commitButton = document.getElementById("commit-review");
  const dialog = document.getElementById("apply-dialog");
  const commitDialog = document.getElementById("commit-dialog");
  const entryNodes = new Map();
  let toastTimer;
  let storageAvailable = true;
  let commitInFlight = false;
  let state = { version: 1, reviewId: review.reviewId, choices: {}, activeScene: review.scenes[0]?.id, diffOnly: false, category: "all", stage: "all", reviewMode: "compare", constraintFilter: "all", activeBlock: null, issueStates: {}, blockReviews: {} };

  try {
    const saved = JSON.parse(localStorage.getItem(storageKey));
    if (saved?.version === 1 && saved.reviewId === review.reviewId) {
      state = { ...state, ...saved };
    }
  } catch (error) {
    storageAvailable = false;
  }

  const sceneById = new Map(review.scenes.map(scene => [scene.id, scene]));
  if (!sceneById.has(state.activeScene)) state.activeScene = review.scenes[0]?.id;
  if (!["all", "h", "non-h", "emotional"].includes(state.category)) state.category = "all";
  const stages = [...new Set(review.scenes.map(scene => scene.stage))];
  if (state.stage !== "all" && !stages.includes(state.stage)) state.stage = "all";
  if (!review.constraints.modes.some(mode => mode.id === state.reviewMode)) state.reviewMode = "compare";
  if (!["all", "introduced", "fixed", "review", "unresolved", "unlinked"].includes(state.constraintFilter)) state.constraintFilter = "all";

  function docFor(card) {
    return card.doc ? review.constraints.documents[card.doc] : null;
  }

  function constraintLabel(status) {
    return review.constraints.statusLabels[status] || status;
  }

  function isResolvedIssue(card) {
    return ["false-positive", "intentional"].includes(state.issueStates[card.id]);
  }

  function hasUnresolvedIssue(entry) {
    return entry.constraints.some(card => card.kind === "qa" && card.status !== "fixed" && ["hard", "high"].includes(card.severity) && !isResolvedIssue(card));
  }

  function matchesConstraint(entry) {
    if (state.activeBlock) {
      const block = sceneById.get(state.activeScene).blocks.find(item => item.id === state.activeBlock);
      const index = sceneById.get(state.activeScene).entries.indexOf(entry);
      if (!block || index < block.startIndex || index > block.endIndex) return false;
    }
    if (state.constraintFilter === "introduced") return entry.constraints.some(card => card.status === "introduced");
    if (state.constraintFilter === "fixed") return entry.constraints.some(card => card.status === "fixed");
    if (state.constraintFilter === "review") return entry.constraints.some(card => card.status === "review");
    if (state.constraintFilter === "unresolved") return hasUnresolvedIssue(entry);
    if (state.constraintFilter === "unlinked") return entry.constraints.length === 0;
    return true;
  }

  function matchesCategory(scene) {
    if (state.category === "h") return scene.hLines > 0;
    if (state.category === "non-h") return scene.hLines === 0;
    if (state.category === "emotional") return scene.emotional;
    return true;
  }

  function filteredScenes() {
    return review.scenes.filter(scene => matchesCategory(scene) && (state.stage === "all" || scene.stage === state.stage));
  }

  function categoryName() {
    return { all: "全部场景", h: "H 场景", "non-h": "非 H 场景", emotional: "关键情感" }[state.category];
  }

  function saveState() {
    try {
      localStorage.setItem(storageKey, JSON.stringify(state));
      storageAvailable = true;
      document.getElementById("save-indicator").innerHTML = '<span class="status-dot"></span>选择已保存在本页';
    } catch (error) {
      storageAvailable = false;
      document.getElementById("save-indicator").textContent = "本地存储不可用，选择仅保留到关闭前";
    }
  }

  function choicesFor(sceneId) {
    return state.choices[sceneId] || {};
  }

  function reviewedCount(scene) {
    return scene.entries.reduce((count, entry) => count + (entry.changed && choicesFor(scene.id)[entry.key] ? 1 : 0), 0);
  }

  function totalReviewed() {
    return review.scenes.reduce((sum, scene) => sum + reviewedCount(scene), 0);
  }

  function showToast(message, isError = false) {
    const toast = document.getElementById("toast");
    clearTimeout(toastTimer);
    toast.textContent = message;
    toast.classList.toggle("error", isError);
    toast.classList.add("visible");
    toastTimer = setTimeout(() => toast.classList.remove("visible"), isError ? 7000 : 3500);
    if (isError) document.getElementById("assertive-status").textContent = message;
  }

  function updateProgress() {
    const reviewed = totalReviewed();
    const total = review.scenes.reduce((sum, scene) => sum + scene.changeCount, 0);
    const percent = total ? Math.round(reviewed / total * 100) : 0;
    document.getElementById("progress-text").textContent = `已审 ${reviewed} / ${total}`;
    document.getElementById("progress-percent").textContent = `${percent}%`;
    const progress = document.getElementById("review-progress");
    progress.max = total;
    progress.value = reviewed;
    progress.textContent = `${percent}%`;
    applyButton.disabled = reviewed === 0 || location.protocol === "file:";
    applyButton.textContent = reviewed ? `应用 ${reviewed} 项选择` : "应用选择";
    commitButton.disabled = commitInFlight || reviewed === 0 || location.protocol === "file:";

    for (const scene of review.scenes) {
      const count = reviewedCount(scene);
      const tab = document.getElementById(`tab-${scene.id}`);
      tab.querySelector(".tab-status").textContent = `${count}/${scene.changeCount}`;
      tab.classList.toggle("tab-complete", count === scene.changeCount);
      tab.setAttribute("aria-label", `${scene.id}${scene.hLines ? `，H 文本 ${scene.hLines} 行` : ""}，已审 ${count} 条，共 ${scene.changeCount} 条`);
      const option = jump.querySelector(`option[value="${scene.id}"]`);
      if (option) option.textContent = `${scene.id}${scene.hLines ? ` · H ${scene.hLines}` : ""} · ${count}/${scene.changeCount}${count === scene.changeCount ? " ✓" : ""}`;
    }
    const visibleScenes = filteredScenes();
    const visibleReviewed = visibleScenes.reduce((sum, scene) => sum + reviewedCount(scene), 0);
    const visibleChanges = visibleScenes.reduce((sum, scene) => sum + scene.changeCount, 0);
    const stageName = state.stage === "all" ? "全部阶段" : state.stage;
    document.getElementById("filter-summary").textContent = `${categoryName()} · ${stageName}：${visibleScenes.length} 场，已审 ${visibleReviewed}/${visibleChanges}`;
    const scene = sceneById.get(state.activeScene);
    if (scene) {
      const count = reviewedCount(scene);
      const badge = document.getElementById("scene-progress");
      badge.textContent = count === scene.changeCount ? `✓ 本场景已审完 · ${count}/${scene.changeCount}` : `待审 ${scene.changeCount - count} · 已选 ${count}/${scene.changeCount}`;
      badge.classList.toggle("complete", count === scene.changeCount);
      const constraints = scene.constraintSummary;
      const scored = scene.blocks.filter(block => state.blockReviews[`${scene.id}:${block.id}`]?.scores && Object.values(state.blockReviews[`${scene.id}:${block.id}`].scores).every(value => value !== "")).length;
      document.getElementById("constraint-overview-status").textContent = `新增 ${constraints.introduced} · 修复 ${constraints.fixed} · 待判断 ${constraints.review} · 块评分 ${scored}/${scene.blocks.length}`;
    }
  }

  function appendDiff(node, text, opcodes, side) {
    if (text === null) {
      const missing = document.createElement("span");
      missing.className = "missing-text";
      missing.textContent = side === "old" ? "（变更前无此条目）" : "（润色版已删除此条目）";
      node.append(missing);
      return;
    }
    if (!opcodes) {
      node.textContent = text;
      return;
    }
    for (const [operation, i1, i2, j1, j2] of opcodes) {
      const value = side === "old" ? text.slice(i1, i2) : text.slice(j1, j2);
      if (!value || (side === "old" && operation === "insert") || (side === "new" && operation === "delete")) continue;
      if (operation === "equal") {
        node.append(document.createTextNode(value));
      } else {
        const mark = document.createElement(side === "old" ? "del" : "ins");
        mark.textContent = value;
        node.append(mark);
      }
    }
  }

  function element(tag, className, text) {
    const node = document.createElement(tag);
    if (className) node.className = className;
    if (text !== undefined) node.textContent = text;
    return node;
  }

  function updateEntry(scene, entry) {
    const node = entryNodes.get(entry.key);
    if (!node) return;
    const choice = choicesFor(scene.id)[entry.key];
    node.classList.toggle("reviewed", Boolean(choice));
    node.querySelector(".entry-state").textContent = choice === "old" ? "已选原版" : choice === "new" ? "已选润色版" : "待审";
    for (const button of node.querySelectorAll(".pick-button")) {
      button.setAttribute("aria-pressed", String(button.dataset.choice === choice));
    }
    node.querySelector(".clear-choice").hidden = !choice;
  }

  function setChoice(scene, key, choice) {
    if (!state.choices[scene.id]) state.choices[scene.id] = {};
    state.choices[scene.id][key] = choice;
    saveState();
    const entry = scene.entries.find(item => item.key === key);
    updateEntry(scene, entry);
    updateProgress();
  }

  function clearChoice(scene, key) {
    if (state.choices[scene.id]) delete state.choices[scene.id][key];
    saveState();
    const entry = scene.entries.find(item => item.key === key);
    updateEntry(scene, entry);
    updateProgress();
  }

  function makeCitation(doc) {
    if (!doc) return null;
    return element("span", "doc-citation", `${doc.path}:${doc.line} · ${doc.title}`);
  }

  function makeSourceDetails(scene, index) {
    const details = element("details", "source-details");
    const summary = element("summary", "", "日文原文与相邻上下文");
    details.append(summary);
    const start = Math.max(0, index - 2);
    const end = Math.min(scene.entries.length, index + 3);
    for (let position = start; position < end; position += 1) {
      const item = scene.entries[position];
      const context = element("div", `context-entry${position === index ? " current" : ""}`);
      context.append(element("code", "", item.key));
      context.append(element("span", "", item.japanese || "（无日文参考）"));
      context.lang = "ja";
      details.append(context);
    }
    return details;
  }

  function makeConstraintDetails(scene, entry) {
    const details = element("details", "constraint-details");
    const counts = entry.constraints.reduce((result, card) => {
      result[card.status] = (result[card.status] || 0) + 1;
      return result;
    }, {});
    const summaryText = Object.entries(counts).map(([status, count]) => `${constraintLabel(status)} ${count}`).join(" · ");
    details.append(element("summary", "", `约束 ${entry.constraints.length} · ${summaryText}`));
    const list = element("div", "constraint-card-list");
    for (const card of entry.constraints) {
      const node = element("article", `constraint-card ${card.status}`);
      const head = element("div", "constraint-card-head");
      head.append(element("strong", "", card.title));
      head.append(element("span", "constraint-status", constraintLabel(card.status)));
      head.append(element("span", "severity-label", card.severity));
      node.append(head);
      if (card.source || card.expected) {
        node.append(element("p", "", [card.source && `命中：${card.source}`, card.expected && `规定／建议：${card.expected}`].filter(Boolean).join("\n")));
      }
      if (card.trend) {
        node.append(element("p", "", card.trend === "fixed" ? "润色版开始采用表内译法，仍需确认当前语境。" : "润色版不再出现表内译法，需确认是否为有意变通。"));
      }
      if (card.before !== null && card.before !== undefined || card.after !== null && card.after !== undefined) {
        const values = element("div", "constraint-values");
        const before = element("div");
        before.append(element("code", "", "原版命中文本"));
        before.append(element("span", "", card.before ?? "（未命中）"));
        const after = element("div");
        after.append(element("code", "", "润色版命中文本"));
        after.append(element("span", "", card.after ?? "（未命中）"));
        values.append(before, after);
        node.append(values);
      }
      const doc = docFor(card);
      if (doc) {
        node.append(element("p", "doc-excerpt", doc.excerpt));
        node.append(makeCitation(doc));
      }
      const canDispose = card.kind === "qa" && card.status !== "fixed" && card.severity === "high" && !review.constraints.contractRules.includes(card.rule);
      if (canDispose) {
        const label = element("label", "issue-disposition", "处置");
        const select = document.createElement("select");
        select.setAttribute("aria-label", `${card.title}的处置状态`);
        for (const [value, text] of [["pending", "待处理"], ["false-positive", "误报"], ["intentional", "有意保留"]]) {
          const option = element("option", "", text);
          option.value = value;
          select.append(option);
        }
        select.value = state.issueStates[card.id] || "pending";
        select.addEventListener("change", () => {
          if (select.value === "pending") delete state.issueStates[card.id];
          else state.issueStates[card.id] = select.value;
          saveState();
          updateProgress();
        });
        label.append(select);
        node.append(label);
      } else if (card.kind === "qa" && card.status !== "fixed" && (card.severity === "hard" || review.constraints.contractRules.includes(card.rule))) {
        node.append(element("p", "issue-disposition", "提交 PR 前必须修复，不能用处置状态跳过。"));
      }
      list.append(node);
    }
    details.append(list);
    return details;
  }

  function blockReviewKey(scene, block) {
    return `${scene.id}:${block.id}`;
  }

  function makeBlockReview(scene, block) {
    const key = blockReviewKey(scene, block);
    const saved = state.blockReviews[key] || { scores: {}, note: "" };
    const details = element("details", "block-review");
    const scoreCount = Object.values(saved.scores || {}).filter(value => value !== "").length;
    details.classList.toggle("scored", scoreCount === 5);
    details.append(element("summary", "", `块 ${block.number} · ${block.startKey} → ${block.endKey} · 变更 ${block.changedCount} · 评分 ${scoreCount}/5`));
    const content = element("div", "block-review-content");
    const scores = element("div", "score-grid");
    const labels = { accuracy: "准确性", naturalness: "自然度", voice: "角色声线", rhythm: "节奏", scene: "场景贴合" };
    for (const dimension of review.constraints.dimensions) {
      const label = element("label", "", labels[dimension]);
      const select = document.createElement("select");
      select.setAttribute("aria-label", `块 ${block.number} ${labels[dimension]}评分`);
      for (const [value, text] of [["", "未评分"], ["0", "0"], ["1", "1"], ["2", "2"], ["3", "3"]]) {
        const option = element("option", "", text);
        option.value = value;
        select.append(option);
      }
      select.value = saved.scores?.[dimension] || "";
      select.addEventListener("change", () => {
        const current = state.blockReviews[key] || { scores: {}, note: "" };
        current.scores[dimension] = select.value;
        state.blockReviews[key] = current;
        saveState();
        renderSceneConstraints(scene);
        updateProgress();
      });
      label.append(select);
      scores.append(label);
    }
    content.append(scores);
    const noteLabel = element("label", "block-note-label", "评分理由／待修 key");
    const note = element("textarea", "block-note");
    note.rows = 2;
    note.value = saved.note || "";
    note.addEventListener("change", () => {
      const current = state.blockReviews[key] || { scores: {}, note: "" };
      current.note = note.value;
      state.blockReviews[key] = current;
      saveState();
    });
    noteLabel.append(note);
    content.append(noteLabel);
    const jumpButton = element("button", "button compact block-jump", "只看这个连续块");
    jumpButton.type = "button";
    jumpButton.addEventListener("click", () => {
      state.activeBlock = block.id;
      saveState();
      renderScene(scene);
      entriesNode.scrollIntoView({ block: "start" });
    });
    content.append(jumpButton);
    details.append(content);
    return details;
  }

  function renderSceneConstraints(scene) {
    const container = document.getElementById("scene-constraint-content");
    container.replaceChildren();
    if (scene.decisionGuides.length) {
      const section = element("section", "constraint-section");
      section.append(element("h3", "", "本场景规范与既有决策"));
      const grid = element("div", "guide-grid");
      for (const id of scene.decisionGuides) {
        const doc = review.constraints.documents[id];
        if (!doc) continue;
        const card = element("article", "guide-card");
        card.append(element("h4", "", doc.title));
        card.append(element("p", "", doc.excerpt));
        card.append(makeCitation(doc));
        grid.append(card);
      }
      section.append(grid);
      container.append(section);
    }
    if (scene.voiceGuides.length) {
      const section = element("section", "constraint-section");
      section.append(element("h3", "", "角色声线校准"));
      const grid = element("div", "guide-grid");
      for (const guide of scene.voiceGuides) {
        const card = element("article", "guide-card");
        card.append(element("h4", "", guide.character));
        card.append(element("p", "", guide.summary));
        if (guide.examples.length) {
          const examples = element("ul", "guide-examples");
          for (const example of guide.examples) {
            const item = element("li");
            item.append(element("blockquote", "", example.text));
            item.append(element("span", "", `${example.reason}（${example.key}）`));
            examples.append(item);
          }
          card.append(examples);
        }
        const doc = review.constraints.documents[guide.doc];
        if (doc) card.append(makeCitation(doc));
        grid.append(card);
      }
      section.append(grid);
      container.append(section);
    }
    const blocks = element("section", "constraint-section");
    blocks.append(element("h3", "", "连续块评分（每块最多 25 个 key）"));
    const list = element("div", "block-list");
    for (const block of scene.blocks) list.append(makeBlockReview(scene, block));
    blocks.append(list);
    container.append(blocks);
  }

  function makeEntry(scene, entry, index) {
    const article = element("article", `entry${entry.changed ? " changed" : ""}`);
    article.dataset.key = entry.key;
    const choice = choicesFor(scene.id)[entry.key];
    article.classList.toggle("reviewed", Boolean(choice));

    const meta = element("div", "entry-meta");
    const location = entry.pc !== null && entry.pc !== undefined ? `PC ${entry.pc}` : `行 ${entry.line ?? "—"}`;
    meta.append(element("span", "entry-location", location));
    meta.append(element("code", "entry-key", entry.key));
    if (entry.constraints.length) {
      const badges = element("span", "constraint-badges");
      const statuses = [...new Set(entry.constraints.map(card => card.status))];
      for (const status of statuses) badges.append(element("span", `constraint-badge ${status}`, constraintLabel(status)));
      meta.append(badges);
    }
    meta.append(element("span", `entry-state${entry.changed ? "" : " unchanged-label"}`, entry.changed ? (choice === "old" ? "已选原版" : choice === "new" ? "已选润色版" : "待审") : "未变更"));
    article.append(meta);

    const oldText = element("div", "translation old");
    const newText = element("div", "translation new");
    oldText.lang = "zh-CN";
    newText.lang = "zh-CN";
    appendDiff(oldText, entry.before, entry.diff, "old");
    appendDiff(newText, entry.after, entry.diff, "new");
    article.append(oldText, newText);
    article.append(makeSourceDetails(scene, index));
    if (entry.constraints.length) article.append(makeConstraintDetails(scene, entry));

    if (entry.changed) {
      const controls = element("div", "entry-controls");
      const clear = element("button", "clear-choice", "清除");
      clear.type = "button";
      clear.hidden = !choice;
      clear.setAttribute("aria-label", `清除 ${entry.key} 的选择`);
      clear.addEventListener("click", () => clearChoice(scene, entry.key));
      const oldButton = element("button", "pick-button");
      oldButton.type = "button";
      oldButton.dataset.choice = "old";
      oldButton.setAttribute("aria-pressed", String(choice === "old"));
      oldButton.setAttribute("aria-label", `${entry.key}：选择原版`);
      oldButton.append(document.createTextNode("选原版 "));
      const oldKey = element("kbd", "", "O");
      oldKey.setAttribute("aria-hidden", "true");
      oldButton.append(oldKey);
      oldButton.addEventListener("click", () => setChoice(scene, entry.key, "old"));
      const newButton = element("button", "pick-button");
      newButton.type = "button";
      newButton.dataset.choice = "new";
      newButton.setAttribute("aria-pressed", String(choice === "new"));
      newButton.setAttribute("aria-label", `${entry.key}：选择润色版`);
      newButton.append(document.createTextNode("选润色版 "));
      const newKey = element("kbd", "", "P");
      newKey.setAttribute("aria-hidden", "true");
      newButton.append(newKey);
      newButton.addEventListener("click", () => setChoice(scene, entry.key, "new"));
      controls.append(clear, oldButton, newButton);
      article.append(controls);
    }
    return article;
  }

  function renderScene(scene) {
    const contentLabel = scene.hLines ? `H ${scene.hLines} 行` : scene.emotional ? "关键情感" : "非 H";
    document.getElementById("scene-kicker").textContent = `${scene.stage} · ${contentLabel} · ${scene.changeCount} CHANGES`;
    document.getElementById("scene-title").textContent = scene.id;
    document.getElementById("scene-meta").textContent = [scene.path, scene.speakers && `主要角色：${scene.speakers}`].filter(Boolean).join("　");
    document.getElementById("scene-sample").textContent = scene.sample || "";
    document.getElementById("review-mode").value = state.reviewMode;
    document.body.dataset.reviewMode = state.reviewMode;
    document.getElementById("mode-description").textContent = review.constraints.modes.find(mode => mode.id === state.reviewMode).description;
    document.getElementById("constraint-filter").value = state.constraintFilter;
    document.getElementById("clear-block").hidden = !state.activeBlock;
    if (["voice", "read"].includes(state.reviewMode)) document.getElementById("scene-constraints").open = true;
    renderSceneConstraints(scene);
    document.getElementById("diff-only").checked = Boolean(state.diffOnly);
    entriesNode.replaceChildren();
    entryNodes.clear();
    const fragment = document.createDocumentFragment();
    let visible = 0;
    for (const [index, entry] of scene.entries.entries()) {
      if (state.diffOnly && !entry.changed) continue;
      if (!matchesConstraint(entry)) continue;
      const node = makeEntry(scene, entry, index);
      entryNodes.set(entry.key, node);
      fragment.append(node);
      visible += 1;
    }
    entriesNode.append(fragment);
    document.getElementById("empty-filter").hidden = visible > 0;
    updateProgress();
  }

  function buildJump(scenes) {
    jump.replaceChildren();
    const groups = new Map();
    for (const scene of scenes) {
      if (!groups.has(scene.stage)) {
        const group = document.createElement("optgroup");
        group.label = scene.stage;
        groups.set(scene.stage, group);
        jump.append(group);
      }
      const option = element("option", "", scene.id);
      option.value = scene.id;
      groups.get(scene.stage).append(option);
    }
    jump.disabled = scenes.length === 0;
  }

  function applyFilters(revealTab = true) {
    saveState();
    for (const button of document.querySelectorAll("[data-category]")) {
      button.setAttribute("aria-pressed", String(button.dataset.category === state.category));
    }
    document.getElementById("stage-filter").value = state.stage;
    const visibleScenes = filteredScenes();
    const visibleIds = new Set(visibleScenes.map(scene => scene.id));
    for (const tab of tabs) tab.hidden = !visibleIds.has(tab.dataset.scene);
    buildJump(visibleScenes);
    document.getElementById("no-scenes").hidden = visibleScenes.length > 0;
    panel.hidden = visibleScenes.length === 0;
    document.getElementById("next-pending").disabled = visibleScenes.length === 0;
    if (!visibleScenes.length) {
      updateProgress();
      return;
    }
    const activeId = visibleIds.has(state.activeScene) ? state.activeScene : visibleScenes[0].id;
    selectScene(activeId, false, revealTab);
  }

  function selectScene(sceneId, focusTab = false, revealTab = true) {
    const scene = sceneById.get(sceneId);
    if (!scene) return;
    if (state.activeScene !== sceneId) state.activeBlock = null;
    state.activeScene = sceneId;
    saveState();
    for (const tab of tabs) {
      const selected = tab.dataset.scene === sceneId;
      tab.setAttribute("aria-selected", String(selected));
      tab.tabIndex = selected ? 0 : -1;
      if (selected) {
        panel.setAttribute("aria-labelledby", tab.id);
        if (revealTab) tab.scrollIntoView({ block: "nearest", inline: "nearest", container: "nearest" });
        if (focusTab) tab.focus();
      }
    }
    jump.value = sceneId;
    renderScene(scene);
  }

  function focusPending(scene, entry) {
    const node = entryNodes.get(entry.key);
    if (!node) return;
    node.scrollIntoView({ block: "center", behavior: "smooth" });
    node.querySelector(".pick-button")?.focus({ preventScroll: true });
  }

  function nextPending() {
    const scenes = filteredScenes();
    if (!scenes.length) {
      showToast("当前分类没有场景。");
      return;
    }
    const current = sceneById.get(state.activeScene);
    const pending = current.entries.find(entry => entry.changed && !choicesFor(current.id)[entry.key] && entryNodes.has(entry.key));
    if (pending) {
      focusPending(current, pending);
      return;
    }
    const hiddenPending = current.entries.find(entry => entry.changed && !choicesFor(current.id)[entry.key]);
    if (hiddenPending) {
      state.constraintFilter = "all";
      state.activeBlock = null;
      state.diffOnly = false;
      saveState();
      renderScene(current);
      focusPending(current, hiddenPending);
      return;
    }
    const start = scenes.indexOf(current);
    for (let offset = 1; offset <= scenes.length; offset += 1) {
      const scene = scenes[(start + offset) % scenes.length];
      const entry = scene.entries.find(item => item.changed && !choicesFor(scene.id)[item.key]);
      if (entry) {
        state.constraintFilter = "all";
        state.activeBlock = null;
        state.diffOnly = false;
        selectScene(scene.id);
        focusPending(scene, entry);
        return;
      }
    }
    showToast("所有变更均已审完，可以应用选择。");
  }

  function bulkChoice(choice) {
    const scene = sceneById.get(state.activeScene);
    state.choices[scene.id] = {};
    for (const entry of scene.entries) {
      if (entry.changed) state.choices[scene.id][entry.key] = choice;
    }
    saveState();
    renderScene(scene);
    showToast(`已为 ${scene.id} 的 ${scene.changeCount} 处变更选择${choice === "old" ? "原版" : "润色版"}。`);
  }

  function activeEntry() {
    const focused = document.activeElement.closest?.(".entry");
    if (focused) return focused;
    const pending = [...entryNodes.values()].find(node => node.classList.contains("changed") && !node.classList.contains("reviewed"));
    return pending || null;
  }

  tabs.forEach(tab => {
    tab.addEventListener("click", () => selectScene(tab.dataset.scene));
    tab.addEventListener("keydown", event => {
      const visibleTabs = tabs.filter(item => !item.hidden);
      const index = visibleTabs.indexOf(tab);
      let target;
      if (event.key === "ArrowRight") target = (index + 1) % visibleTabs.length;
      if (event.key === "ArrowLeft") target = (index - 1 + visibleTabs.length) % visibleTabs.length;
      if (event.key === "Home") target = 0;
      if (event.key === "End") target = visibleTabs.length - 1;
      if (target !== undefined && visibleTabs[target]) {
        event.preventDefault();
        selectScene(visibleTabs[target].dataset.scene, true);
      }
    });
  });

  for (const stage of stages) {
    const option = element("option", "", stage);
    option.value = stage;
    document.getElementById("stage-filter").append(option);
  }
  document.getElementById("category-count-all").textContent = review.scenes.length;
  document.getElementById("category-count-h").textContent = review.scenes.filter(scene => scene.hLines > 0).length;
  document.getElementById("category-count-non-h").textContent = review.scenes.filter(scene => scene.hLines === 0).length;
  document.getElementById("category-count-emotional").textContent = review.scenes.filter(scene => scene.emotional).length;
  for (const button of document.querySelectorAll("[data-category]")) {
    button.addEventListener("click", () => {
      state.category = button.dataset.category;
      applyFilters();
    });
  }
  document.getElementById("stage-filter").addEventListener("change", event => {
    state.stage = event.target.value;
    applyFilters();
  });
  jump.addEventListener("change", () => selectScene(jump.value));
  document.getElementById("scene-old").addEventListener("click", () => bulkChoice("old"));
  document.getElementById("scene-new").addEventListener("click", () => bulkChoice("new"));
  document.getElementById("scene-clear").addEventListener("click", () => {
    const scene = sceneById.get(state.activeScene);
    delete state.choices[scene.id];
    saveState();
    renderScene(scene);
  });
  document.getElementById("diff-only").addEventListener("change", event => {
    state.diffOnly = event.target.checked;
    saveState();
    renderScene(sceneById.get(state.activeScene));
  });
  document.getElementById("constraint-filter").addEventListener("change", event => {
    state.constraintFilter = event.target.value;
    saveState();
    renderScene(sceneById.get(state.activeScene));
  });
  document.getElementById("review-mode").addEventListener("change", event => {
    state.reviewMode = event.target.value;
    if (["voice", "read"].includes(state.reviewMode)) document.getElementById("scene-constraints").open = true;
    saveState();
    renderScene(sceneById.get(state.activeScene));
  });
  document.getElementById("clear-block").addEventListener("click", () => {
    state.activeBlock = null;
    saveState();
    renderScene(sceneById.get(state.activeScene));
  });
  document.getElementById("next-pending").addEventListener("click", nextPending);

  document.addEventListener("keydown", event => {
    if (event.altKey || event.ctrlKey || event.metaKey || dialog.open || commitDialog.open || ["INPUT", "SELECT", "TEXTAREA"].includes(event.target.tagName)) return;
    if (event.key.toLowerCase() === "n") {
      event.preventDefault();
      nextPending();
      return;
    }
    const key = event.key.toLowerCase() === "o" ? "old" : event.key.toLowerCase() === "p" ? "new" : null;
    if (!key) return;
    const node = activeEntry();
    if (!node?.classList.contains("changed")) return;
    event.preventDefault();
    setChoice(sceneById.get(state.activeScene), node.dataset.key, key);
  });

  applyButton.addEventListener("click", () => {
    const reviewed = totalReviewed();
    document.getElementById("apply-summary").textContent = `将把 ${reviewed} 项人工选择写回 ${review.scenes.filter(scene => reviewedCount(scene) > 0).length} 个场景文件。`;
    dialog.showModal();
  });

  document.getElementById("confirm-apply").addEventListener("click", async event => {
    event.preventDefault();
    dialog.close();
    applyButton.disabled = true;
    applyButton.textContent = "正在回写…";
    try {
      const response = await fetch("/api/apply", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ reviewId: review.reviewId, choices: state.choices })
      });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error || `回写失败（${response.status}）`);
      state.lastAppliedAt = new Date().toISOString();
      state.lastAppliedCount = result.applied;
      state.appliedChoices = JSON.stringify(state.choices);
      saveState();
      showToast(`已应用 ${result.applied} 项选择，写回 ${result.scenes} 个场景文件。`);
    } catch (error) {
      showToast(error.message, true);
    } finally {
      updateProgress();
    }
  });

  function showCommitResult(commit) {
    if (!commit?.hash) return;
    const result = document.getElementById("commit-result");
    result.hidden = false;
    if (commit.url) result.href = commit.url;
    else result.removeAttribute("href");
    result.textContent = `${commit.url ? "已推送" : "已提交"} ${commit.hash.slice(0, 12)}`;
  }

  const messageInput = document.getElementById("commit-message");
  messageInput.value = review.pr
    ? `chore(translate): apply review for PR #${review.pr.number}`
    : "chore(translate): checkpoint translation review";
  showCommitResult(review.lastCommit || state.lastCommit);

  if (review.pr) {
    document.getElementById("commit-eyebrow").textContent = "PULL REQUEST REVIEW";
    document.getElementById("commit-heading").hidden = true;
    const link = document.getElementById("pr-link");
    link.hidden = false;
    link.href = review.pr.url;
    link.textContent = `PR #${review.pr.number} · ${review.pr.title}`;
    document.getElementById("commit-context").textContent = `${review.pr.baseRefName} ← ${review.pr.repository}:${review.pr.headRefName} · ${review.pr.headRefOid.slice(0, 12)}`;
    document.getElementById("commit-help").textContent = "应用当前选择，创建并推送 commit，然后重新生成待审页面";
    document.getElementById("commit-title").textContent = "提交并推送到 PR";
    document.getElementById("commit-detail").textContent = "将先应用当前选择，只提交本次审校涉及的译文文件，普通推送到 PR 来源分支，然后重新生成审核页面。hard/contract 必须清零，其他 high 必须修复或标记误报／有意保留。";
    document.getElementById("confirm-commit").textContent = "创建提交、推送并更新页面";
    commitButton.textContent = "提交并推送 PR";
  }

  commitButton.addEventListener("click", () => {
    const reviewed = totalReviewed();
    if (!reviewed) {
      showToast("请先完成至少一项审校选择。", true);
      return;
    }
    const sceneCount = review.scenes.filter(scene => reviewedCount(scene) > 0).length;
    const target = review.pr
      ? `随后推送到 ${review.pr.repository} 的 ${review.pr.headRefName} 分支。`
      : "随后创建本地 commit，其他工作区改动不会包含在本次提交中。";
    document.getElementById("commit-summary").textContent = `将应用 ${reviewed} 项选择，涉及 ${sceneCount} 个场景。${target}`;
    commitDialog.showModal();
  });

  document.getElementById("commit-form").addEventListener("submit", async event => {
    event.preventDefault();
    if (!messageInput.reportValidity()) return;
    commitInFlight = true;
    updateProgress();
    commitButton.textContent = review.pr ? "正在提交、推送并更新…" : "正在提交并更新…";
    commitDialog.close();
    let shouldReload = false;
    try {
      const response = await fetch("/api/commit", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          reviewId: review.reviewId,
          message: messageInput.value,
          choices: state.choices,
          dispositions: state.issueStates
        })
      });
      const result = await response.json();
      if (!response.ok) throw new Error(result.error || `提交失败（${response.status}）`);
      if (result.regenerated) {
        shouldReload = true;
        window.location.reload();
        return;
      }
      state.lastCommit = { hash: result.commit, url: result.commitUrl, message: result.message };
      saveState();
      showCommitResult(state.lastCommit);
      if (result.regenerationError) {
        showToast(`提交 ${result.commit.slice(0, 12)} 已创建，但页面重建失败：${result.regenerationError}`, true);
      } else {
        showToast(`已创建提交 ${result.commit.slice(0, 12)}。`);
      }
    } catch (error) {
      showToast(error.message, true);
    } finally {
      if (!shouldReload) {
        commitInFlight = false;
        updateProgress();
        commitButton.textContent = review.pr ? "提交并推送 PR" : "提交审核并更新页面";
      }
    }
  });

  if (location.protocol === "file:") {
    applyButton.title = "直接打开文件时不能回写；请运行生成器并使用它启动的本机地址";
    document.getElementById("connection-note").textContent = "当前为静态预览；通过生成器启动的本机地址打开即可回写。";
    commitButton.disabled = true;
    commitButton.title = "静态预览不能提交；请通过生成器启动的本机地址打开";
  }
  if (!storageAvailable) document.getElementById("save-indicator").textContent = "本地存储不可用，选择仅保留到关闭前";
  if (review.scenes.length) {
    applyFilters(false);
  } else {
    document.getElementById("review-complete").hidden = false;
    document.querySelector(".review-toolbar").hidden = true;
    document.querySelector(".scene-navigation").hidden = true;
    panel.hidden = true;
    commitButton.disabled = true;
    if (review.lastCommit) {
      document.getElementById("review-complete-detail").textContent = `提交 ${review.lastCommit.hash.slice(0, 12)} 已创建，当前没有新的待审变更。继续编辑译文后可重新生成审核。`;
    }
  }
})();
