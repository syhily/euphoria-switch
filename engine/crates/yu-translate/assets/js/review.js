const $ = id => document.getElementById(id);
const review = JSON.parse($("review-data").textContent);
const storageKey = `translation-review:${review.reviewId}`;
const tabs = [...document.querySelectorAll('[role="tab"]')];
const panel = $("scene-panel");
const entriesNode = $("entries");
const jump = $("scene-jump");
const message = $("commit-message");
const offline = location.protocol === "file:";
const entryNodes = new Map();
const sceneById = new Map(review.scenes.map(scene => [scene.id, scene]));
const stages = [...new Set(review.scenes.map(scene => scene.stage))];

const state = {
  full:false, right:'adopted', locks:{}, finished:{}, riskChecks:{}, reviewId: review.reviewId, choices: {}, issueStates: {}, blockReviews: {}, flags: {}, drafts: {},
  applied: {}, past: [], future: [], category: "all", stage: "all", reviewMode: "compare",
  constraintFilter: "all", activeBlock: null, diffOnly: false, query: "",
  message: review.pr ? `chore(translate): review PR #${review.pr.number}` : "chore(translate): review translations"
};
Object.assign(state, { checks: {}, syncRevision: review.sessionRevision }, review.resume, review.notebook);
const library = new TranslationLibrary(review.corpus, review.scenes);
let busy = false;

try {
  const saved = JSON.parse(localStorage.getItem(storageKey));
  if (saved && saved.reviewId === review.reviewId) Object.assign(state, saved);
} catch (error) {
  $("save-indicator").textContent = "草稿读取失败";
}

function notify(text, error = false) {
  $("status").textContent = error ? "" : text;
  $("error").textContent = error ? text : "";
}

function saveState() {
  saveProject();
  try {
    localStorage.setItem(storageKey, JSON.stringify(state));
    $("save-indicator").textContent = offline ? "静态预览 · 浏览器已保存" : "浏览器已保存";
  } catch (error) {
    $("save-indicator").textContent = "浏览器存储不足，历史仅在本页有效";
  }
}

function patch(group, key, value) {
  const old = state[group][key];
  return [group, key, old === undefined ? null : old, value];
}

function change(label, patches, redraw = true) {
  const changes = patches.filter(([, , a, b]) => JSON.stringify(a) !== JSON.stringify(b));
  if (busy || !changes.length) return;
  if (changes.some(([group,key]) => group === 'choices' && (state.locks[key] || state.finished[library.entries.get(key).scene.id]))) {
    notify('请先解除该片段的锁定'); return;
  }
  if (changes.some(([group])=>group==='choices')) {
    if (changes.some(([group,,,value])=>group==='choices' && isCustomChoice(value))) state.right='adopted';
    previewRequest++;
    if (state.reviewMode === 'delivery') state.reviewMode='compare';
    preview=null;
  }
  const action = { label, changes, scene: state.activeScene };
  applyChanges(action, true);
  state.past.push(action);
  state.future = [];
  saveState();
  notify(label);
  if (redraw) refreshEntries(action);
  else updateProgress();
}

function applyChanges(action, forward) {
  const updated = new Map();
  for (const [group, key, before, after, sceneId] of action.changes) {
    const value = forward ? after : before;
    const sid = sceneId || action.scene;
    if (group === 'choices' && !updated.has(sid)) updated.set(sid, Object.assign({}, choicesFor(sid)));
    const target = group === 'choices' ? updated.get(sid) : state[group];
    if (value === null) delete target[key];
    else target[key] = value;
  }
  for (const [sid, values] of updated) {
    if (Object.keys(values).length) state.choices[sid] = values;
    else delete state.choices[sid];
    recount(sceneById.get(sid));
  }
  persistBook(action);
  for (const [group,key] of action.changes) if (group === 'choices') checkChoice(key);
}

function travel(forward) {
  const from = forward ? state.future : state.past;
  const action = from[from.length - 1];
  if (busy || !action) return;
  const move = () => {
    if (action.finishedAt) {
      if (forward) state.finished[action.scene]=action.finishedAt;
      else delete state.finished[action.scene];
      state.activeScene=action.scene;
      applyFilters();
    }
    if (!action.disk) {
      if (state.reviewMode === 'delivery') state.reviewMode='compare';
      previewRequest++;
      applyChanges(action, forward);
    }
    (forward ? state.past : state.future).push(from.pop());
    saveState();
    notify(`${forward ? "重做" : "撤销"}：${action.label}`);
    if (!action.disk) {
      const scene = sceneById.get(state.activeScene);
      if (!panel.hidden && action.changes.some(([group]) => group === "blockReviews")) renderSceneConstraints(scene);
      refreshEntries(action);
    }
  };
  if (action.disk) send(false, forward ? action.after : action.before, move);
  else move();
}

function docFor(card) {
  return card.doc ? review.constraints.documents[card.doc] : null;
}

function constraintLabel(status) {
  return review.constraints.statusLabels[status] || status;
}

function contains(items, value) {
  return items.indexOf(value) !== -1;
}

function isResolvedIssue(card) {
  return contains(["false-positive", "intentional"], state.issueStates[card.id]);
}

function activeIssue(entry, card) {
  const ref = library.entries.get(entry.key);
  const choice = ref && choicesFor(ref.scene.id)[entry.key];
  return card.kind === "qa" && (choice === "old" ? card.before != null : card.after != null);
}

function matchesConstraint(entry, index) {
  const scene = sceneById.get(state.activeScene);
  const choice = choicesFor(scene.id)[entry.key];
  if (state.activeBlock) {
    const block = scene.blocks.find(item => item.id === state.activeBlock);
    if (!block || index < block.startIndex || index > block.endIndex) return false;
  }
  switch (state.constraintFilter) {
    case 'risk': return openRisks(entry).length>0;
    case 'locked': return Boolean(state.locks[entry.key]);
    case "notes": return Boolean(state.notes[entry.key]);
    case "conflicts": return conflictByText.has(entry.japanese);
    case "pending": return entry.changed && !choice;
    case "flagged": return Boolean(state.flags[entry.key]);
    case "chosen": return Boolean(choice);
    case "custom": return isCustomChoice(choice);
    case "unresolved": return entry.constraints.some(card => activeIssue(entry, card) &&
      (card.severity === "hard" || contains(review.constraints.contractRules, card.rule) ||
      (card.severity === "high" && !isResolvedIssue(card))));
    case "unlinked": return !entry.constraints.length;
    case "all": return true;
    default: return entry.constraints.some(card => card.status === state.constraintFilter);
  }
}

function matchesCategory(scene) {
  if (state.category === "h") return scene.hReview;
  if (state.category === "non-h") return !scene.hReview;
  if (state.category === "emotional") return scene.emotional;
  return true;
}

function matchesSearch(scene, entry) {
  const q = state.query;
  if (!q || scene.id.includes(q) || scene.speakers.includes(q) || sceneGuides(scene).search.includes(q)) return true;
  const choice = choicesFor(scene.id)[entry.key];
  return [entry.key, entry.japanese, state.reviewMode !== 'cold' && entry.human, entry.before, entry.after, choice && choice.text]
    .some(text => text && text.toLowerCase().includes(q));
}

function filteredScenes() {
  return review.scenes.filter(scene => (state.full || scene.changeCount && !state.finished[scene.id]) && matchesCategory(scene) && (state.stage === "all" || scene.stage === state.stage)
    && (!state.query || scene.entries.some(entry => matchesSearch(scene, entry))));
}

function choicesFor(sceneId) {
  return state.choices[sceneId] || {};
}

function reviewedCount(scene) {
  return Object.keys(choicesFor(scene.id)).length;
}

function updateProgress() {
  const reviewed = review.scenes.reduce((sum, scene) => sum + reviewedCount(scene), 0);
  const total = review.scenes.reduce((sum, item) => sum + item.changeCount, 0);
  $("review-progress").max = total || 1;
  const percent = total ? Math.round(reviewed / total * 100) : 0;
  $("progress-text").textContent = `已选 ${reviewed} / ${total}`;
  $("progress-percent").textContent = `${percent}%`;
  $("review-progress").value = reviewed;
  const edited = Object.keys(state.choices).reduce((sum, sid) => sum + Object.keys(state.choices[sid]).filter(key => isCustomChoice(state.choices[sid][key])).length, 0);
  $("scope-stats").textContent = `待审 ${total - reviewed}　 ·　已选 ${reviewed}　 ·　手改 ${edited}`;
  const synced = JSON.stringify(state.choices) === JSON.stringify(state.applied);
  $("apply-button").disabled = busy || offline || synced;
  $("apply-button").textContent = synced && reviewed ? "已回写" : "回写工作区";
  const hasDelta = Object.keys(state.choices).some(sid => Object.keys(state.choices[sid]).some(key => {
    const ref = library.entries.get(key);
    return ref && currentText(key) !== ref.entry.head;
  }));
  $("commit-review").disabled = busy || offline || bookWrites > 0 || Boolean(state.bookError) || !hasDelta || !message.value.trim();
  $("undo").disabled = busy || !state.past.length;
  $("redo").disabled = busy || !state.future.length;
  const visible = filteredScenes();
  $("scene-total").textContent = `${visible.length} 场`;
  const sum = visible.reduce((n, s) => n + s.changeCount, 0);
  const done = visible.reduce((n, s) => n + reviewedCount(s), 0);
  $("filter-summary").textContent = `已选 ${done} / ${sum}　·　标记 ${Object.keys(state.flags).length}`;
  for (const tab of tabs) {
    const scene = sceneById.get(tab.dataset.scene);
    const count = reviewedCount(scene);
    const text = state.finished[scene.id] ? '已结案' : scene.changeCount ? `${count}/${scene.changeCount}` : '全稿';
    const status = tab.querySelector(".tab-status");
    if (status.textContent !== text || !tab.querySelector("progress").hasAttribute("value")) {
      tab.querySelector("progress").max = scene.changeCount;
      status.textContent = text;
      tab.classList.toggle("tab-complete", Boolean(state.finished[scene.id]));
      tab.querySelector("progress").value = count;
    }
  }
  const scene = sceneById.get(state.activeScene);
  $('finished-list').hidden=!Object.keys(state.finished).length;
  $('finish').disabled=offline || !scene || panel.hidden || Boolean(review.pr) || review.baseCommit!==review.headCommit || !scene.changeCount || Boolean(state.finished[scene.id]) || !scene.entries.filter(e=>e.changed).every(e=>choicesFor(scene.id)[e.key]==='old');
  $('finish-help').textContent=scene && state.finished[scene.id] ? `结案时间 ${state.finished[scene.id]}` : '仅全部选择现有稿时可用，可撤销';
  if (!scene || panel.hidden) return;
  const count = reviewedCount(scene);
  $('scene-progress').textContent=sceneStatus(scene).label;
  const scored = scene.blocks.filter(block => {
    const saved = state.blockReviews[blockReviewKey(scene, block)];
    return saved && review.constraints.dimensions.every(d => saved.scores[d]);
  }).length;
  $("zen-progress").textContent = `${scene.id} · ${count} / ${scene.changeCount}`;
  if (!$("pass-panel").hidden) renderPasses();
  if (!$("write-panel").hidden) preflight();
  const stats = scene.constraintSummary;
  $("constraint-overview-status").textContent = `新增问题 ${stats.introduced}　修复 ${stats.fixed}　待判断 ${stats.review}　评分 ${scored}/${scene.blocks.length}`;
}

function appendDiff(node, text, opcodes, side) {
  if (text === null) {
    const missing = document.createElement("span");
    missing.className = "missing-text";
    missing.textContent = side === "old" ? "（变更前无此条目）" : "（变更稿已删除此条目）";
    node.append(missing);
    return;
  }
  if (!opcodes) {
    node.textContent = text;
    return;
  }
  const chars = Array.from(text);
  for (const [operation, i1, i2, j1, j2] of opcodes) {
    const value = side === "old" ? chars.slice(i1, i2).join("") : chars.slice(j1, j2).join("");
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

function isCustomChoice(choice) {
  return Boolean(choice) && typeof choice === "object" && choice.kind === "custom" && contains(["old", "new"], choice.base) && typeof choice.text === "string";
}

function baseLabel(base) {
  return base === "old" ? "现有稿" : "变更稿";
}

function choiceLabel(choice) {
  if (choice === "old") return "已选现有稿";
  if (choice === "new") return "已选变更稿";
  if (isCustomChoice(choice)) return `已选自定义 · 基于${baseLabel(choice.base)}`;
  return "待审";
}

function setChoices(scene, keys, choice) {
  if (state.finished[scene.id]) { notify('请先重开本场'); return; }
  if (isCustomChoice(choice)) state.right='adopted';
  const patches = keys.map(key => ["choices", key, choicesFor(scene.id)[key] || null, choice, scene.id]);
  if (keys.length === 1 && isCustomChoice(choice)) {
    const draft = `${keys[0]}:${choice.base}`;
    if (state.drafts[draft] !== undefined) patches.push(patch('drafts',draft,null));
  }
  change(`${scene.id} · ${choice ? choiceLabel(choice) : '清除选择'} ${keys.length} 条`, withRechecks(patches));
  if (keys.length === 1 && choice && prefs.auto && !desk) pending();
}

function finalText(scene, entry) {
  const choice = choicesFor(scene.id)[entry.key];
  if (isCustomChoice(choice)) return choice.text;
  return choice === "old" ? entry.before : entry.after;
}

function makeCitation(doc) {
  if (!doc) return null;
  return element("span", "doc-citation", `${doc.path}:${doc.line} · ${doc.title}`);
}

function makeSourceDetails(scene, index) {
  const details = element("details", "source-details");
  const summary = element("summary", "", "相邻上下文");
  details.append(summary);
  const start = Math.max(0, index - 2);
  const end = Math.min(scene.entries.length, index + 3);
  for (let position = start; position < end; position += 1) {
    const item = scene.entries[position];
    const context = element("div", `context-entry${position === index ? " current" : ""}`);
    context.append(element("code", "", lineAddress(item)));
    if (state.reviewMode !== "cold") {
      const jp = element("span", "", item.japanese || "（无日文参考）");
      jp.lang = "ja";
      context.append(jp);
      if (item.human) context.append(element('span', '', `真人参考：${item.human}`));
    }
    context.append(element("span", "", finalText(scene, item) || "—"));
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
  const summaryText = Object.keys(counts).map(status => `${constraintLabel(status)} ${counts[status]}`).join(" · ");
  details.append(element("summary", "", `约束 ${entry.constraints.length} · ${summaryText}`));
  const list = element("div", "constraint-card-list");
  for (const card of entry.constraints) {
    const node = element("article", `constraint-card ${card.status}`);
    const head = element("div", "constraint-card-head");
    head.append(element("strong", "", card.title));
    const label = {focus:'本场要点',sequence:'前后场连读',voice:'角色转折',decision:'既有判例',example:'声线例句'}[card.kind];
    if (label) node.dataset.guide = card.kind;
    head.append(element("span", "constraint-status", label || constraintLabel(card.status)));
    if (card.kind === "qa") head.append(element("span", "severity-label", card.severity));
    node.append(head);
    if (card.source || card.expected) {
      node.append(element("p", "", [card.source && `${card.before != null || card.after != null ? "译文用词" : "原文命中"}：${card.source}`, card.expected && `建议译法：${card.expected}`].filter(Boolean).join("\n")));
    }
    if (card.trend) {
      node.append(element("p", "", card.trend === "fixed" ? "变更稿开始采用表内译法，仍需确认当前语境。" : "变更稿不再出现表内译法，需确认是否为有意变通。"));
    }
    if (card.before !== null && card.before !== undefined || card.after !== null && card.after !== undefined) {
      const values = element("div", "constraint-values");
      const before = element("div");
      before.append(element("code", "", "现有稿命中文本"));
      before.append(element("span", "", card.before == null ? "（未命中）" : card.before));
      const after = element("div");
      after.append(element("code", "", "变更稿命中文本"));
      after.append(element("span", "", card.after == null ? "（未命中）" : card.after));
      values.append(before, after);
      node.append(values);
    }
    const doc = docFor(card);
    if (doc) {
      if (doc.habit) node.append(element('p','guide-habit',doc.habit));
      node.append(element("p", "doc-excerpt", label ? guideText(doc) : doc.excerpt));
      node.append(makeCitation(doc));
    }
    const canDispose = activeIssue(entry, card) && card.severity === "high" && !contains(review.constraints.contractRules, card.rule);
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
        change(`处置 ${card.title}`, [patch("issueStates", card.id, select.value === "pending" ? null : select.value)]);
      });
      label.append(select);
      node.append(label);
    } else if (activeIssue(entry, card) && (card.severity === "hard" || contains(review.constraints.contractRules, card.rule))) {
      node.append(element("p", "issue-disposition", "提交前必须修复，不能用处置状态跳过。"));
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
  const scoreCount = Object.keys(saved.scores).filter(k => saved.scores[k]).length;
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
    select.value = saved.scores[dimension] || "";
    select.addEventListener("change", () => {
      const current = state.blockReviews[key] || saved;
      const next = Object.assign({}, current.scores, { [dimension]: select.value });
      change(`${scene.id} · ${labels[dimension]}评分`, [patch("blockReviews", key, { scores: next, note: current.note })], false);
      const count = Object.keys(next).filter(k => next[k]).length;
      details.querySelector("summary").textContent = `块 ${block.number} · ${block.startKey} → ${block.endKey} · 变更 ${block.changedCount} · 评分 ${count}/5`;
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
    const current = state.blockReviews[key] || saved;
    change(`${scene.id} · 评分理由`, [patch("blockReviews", key, { scores: current.scores, note: note.value })], false);
  });
  noteLabel.append(note);
  content.append(noteLabel);
  const jumpButton = element("button", "button compact block-jump", "只看这个连续块");
  jumpButton.type = "button";
  jumpButton.addEventListener("click", () => {
    state.activeBlock = block.id;
    state.constraintFilter = "all";
    state.diffOnly = false;
    saveState();
    renderScene(scene);
    entriesNode.scrollIntoView({ block: "start" });
  });
  content.append(jumpButton);
  details.append(content);
  return details;
}

function renderSceneConstraints(scene) {
  const container = $("scene-constraint-content");
  const opened = [...container.querySelectorAll("details")].map(d => d.open);
  container.replaceChildren();
  renderBrief(scene);
  appendSceneGuides(container,scene);
  if (scene.decisionGuides.length && state.reviewMode !== 'cold') {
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
          item.append(element('span', '', example.reason));
          for (const key of example.keys) if (corpusIndex.has(key)) item.append(sourceLink(key));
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
  [...container.querySelectorAll("details")].forEach((d, i) => { d.open = Boolean(opened[i]); });
}

function button(label, run, icon) {
  const node = element("button", "", label);
  node.type = "button";
  if (icon) node.prepend(iconNode(icon));
  node.addEventListener("click", run);
  return node;
}

function iconNode(id) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  const use = document.createElementNS(svg.namespaceURI, "use");
  use.setAttribute("href", `#${id}`);
  svg.setAttribute("aria-hidden", "true");
  svg.append(use);
  return svg;
}

function visibleEntries(scene) {
  if (state.reviewMode==='delivery' && preview) return deliveryEntries(scene).filter(e=>!state.diffOnly || e.head!==e.commitText);
  return scene.entries.filter((entry, index) => (!state.diffOnly || entry.changed) && matchesSearch(scene, entry) && matchesConstraint(entry, index));
}

function refreshEntries() {
  const scene = sceneById.get(state.activeScene);
  refreshDesk();
  if (panel.hidden || !scene) { updateProgress(); return; }
  const active = document.activeElement.closest('.entry');
  drawHeadings();
  const visible = visibleEntries(scene);
  entryNodes.clear();
  const fragment = document.createDocumentFragment();
  const groups = groupEntries(visible);
  if (state.reviewMode === 'game' && groups.length) {
    const at = Math.max(0, groups.findIndex(group => group.some(e => e.key === selectedKey)));
    fragment.append(gameReader(scene, groups, at));
  } else {
    for (const group of groups) fragment.append(paragraph(scene,group));
  }
  entriesNode.replaceChildren(fragment);
  const selected = entryNodes.get(selectedKey);
  if (selected) {
    selected.classList.add('current');
    if (active) selected.focus({ preventScroll: true });
    if (inspectTab) inspect(selectedKey, inspectTab);
  } else closeInspector();
  $('empty-filter').hidden = visible.length > 0;
  const count = visible.filter(entry => entry.changed).length;
  const eligible=visible.filter(e=>e.initialChange && canBatch(scene,e,$('override').checked)).length;
  $('scope').textContent = `${count} 条变更 · 可批选 ${eligible}`;
  $('scene-old').disabled=$('scene-new').disabled=!eligible || state.reviewMode==='delivery';
  $('scene-clear').disabled=!$('override').checked || !count || state.reviewMode==='delivery';
  $('scene-old').textContent=$('override').checked ? '覆盖为现有稿':'剩余选现有稿';
  $('scene-new').textContent=$('override').checked ? '覆盖为变更稿':'剩余选变更稿';
  updateProgress();
}

function renderScene(scene) {
  $('override').checked=false;
  $("scene-title").textContent = scene.id;
  $("scene-kicker").textContent = scene.stage;
  $("scene-meta").textContent = [scene.path, scene.speakers].filter(Boolean).join("　");
  $("scene-sample").textContent = `${scene.sample}　共 ${scene.entries.length} 句，${scene.changeCount} 处变更`;
  document.body.dataset.reviewMode = state.reviewMode;
  for (const b of document.querySelectorAll("[data-mode]")) b.setAttribute("aria-pressed", String(b.dataset.mode === state.reviewMode));
  $("mode-description").textContent = review.constraints.modes.find(mode => mode.id === state.reviewMode).description;
  $("constraint-filter").value = state.constraintFilter;
  $("toggle-filters").textContent = state.constraintFilter === "all" ? "筛选与批量" : $("constraint-filter").selectedOptions[0].textContent;
  $("clear-block").hidden = !state.activeBlock;
  $("diff-only").checked = state.diffOnly;
  renderSceneConstraints(scene);
  refreshEntries();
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
  $("stage-filter").value = state.stage;
  const visibleScenes = filteredScenes();
  const visibleIds = new Set(visibleScenes.map(scene => scene.id));
  for (const tab of tabs) tab.hidden = !visibleIds.has(tab.dataset.scene);
  buildJump(visibleScenes);
  $("no-scenes").hidden = visibleScenes.length > 0;
  panel.hidden = visibleScenes.length === 0;
  $("next-pending").disabled = visibleScenes.length === 0 || state.reviewMode === 'delivery';
  if (!visibleScenes.length) {
    closeInspector();
    updateProgress();
    return;
  }
  const activeId = visibleIds.has(state.activeScene) ? state.activeScene : visibleScenes[0].id;
  selectScene(activeId, false, revealTab);
}

function selectScene(sceneId, focusTab = false, revealTab = true) {
  const scene = sceneById.get(sceneId);
  if (!scene) return;
  if (state.activeScene !== sceneId) {
    state.activeBlock = null;
    $('override').checked=false;
    $("scene-constraint-content").replaceChildren();
    showPanel("toggle-guide", state.reviewMode === "voice");
  }
  state.activeScene = sceneId;
  saveState();
  for (const tab of tabs) {
    const selected = tab.dataset.scene === sceneId;
    tab.setAttribute("aria-selected", String(selected));
    tab.tabIndex = selected ? 0 : -1;
    if (selected) {
      panel.setAttribute("aria-labelledby", tab.id);
      if (revealTab) {
        const rail = $("scene-tabs");
        rail.scrollTop = tab.offsetTop - rail.clientHeight / 2;
        rail.scrollLeft = tab.offsetLeft - rail.clientWidth / 2;
      }
      if (focusTab) tab.focus();
    }
  }
  jump.value = sceneId;
  renderScene(scene);
}

function rerender() {
  saveState();
  renderScene(sceneById.get(state.activeScene));
}

function showPanel(id, expanded) {
  const control = $(id);
  $(control.getAttribute("aria-controls")).hidden = !expanded;
  control.setAttribute("aria-expanded", String(expanded));
}

for (const id of ["toggle-nav", "toggle-guide", "toggle-filters", "toggle-write"]) {
  const control = $(id);
  control.onclick = () => {
    setZen(false);
    if (id === 'toggle-nav' && inspectTab && matchMedia('(max-width:82rem)').matches) {
      closeInspector();
      showPanel(id,true);
      if (narrow.matches) window.scrollTo(0,0);
      return;
    }
    const expanded = control.getAttribute("aria-expanded") !== "true";
    showPanel(id, expanded);
    if (id === "toggle-write" && expanded) preflight();
    if (expanded && (id === "toggle-write" || id === "toggle-nav" && narrow.matches)) window.scrollTo(0, 0);
  };
}
const narrow = window.matchMedia("(max-width: 60rem)");
showPanel("toggle-nav", !narrow.matches);
narrow.addEventListener("change", () => showPanel("toggle-nav", !narrow.matches));

function goToScene(id) {
  remember();
  selectScene(id);
  if (narrow.matches) showPanel("toggle-nav", false);
  $("scene-title").scrollIntoView({ block: "start" });
}
for (const tab of tabs) {
  const scene = sceneById.get(tab.dataset.scene);
  const progress = element("progress");
  progress.max = scene.changeCount;
  progress.setAttribute("aria-label", `${scene.id} 进度`);
  const {lead} = sceneGuides(scene);
  const keyScene = lead && ['key','emotion'].includes(lead.kind);
  tab.append(element("span", "sample", keyScene ? lead.title : scene.sample || scene.stage), progress);
  if (keyScene) tab.title = `${lead.title} · ${lead.excerpt}`;
  tab.addEventListener("click", () => goToScene(scene.id));
  tab.addEventListener("keydown", event => {
    const visible = tabs.filter(t => !t.hidden);
    const idx = visible.indexOf(tab);
    const to = { ArrowDown: idx + 1, ArrowRight: idx + 1, ArrowLeft: idx - 1, ArrowUp: idx - 1, Home: 0, End: visible.length - 1 }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    selectScene(visible[(to + visible.length) % visible.length].dataset.scene, true);
  });
}
for (const stage of stages) $("stage-filter").append(new Option(stage, stage));
$("category-count-all").textContent = review.scenes.length;
$("category-count-h").textContent = review.scenes.filter(s => s.hReview).length;
$("category-count-non-h").textContent = review.scenes.filter(s => !s.hReview).length;
$("category-count-emotional").textContent = review.scenes.filter(s => s.emotional).length;
for (const b of document.querySelectorAll("[data-category]")) b.onclick = () => { state.category = b.dataset.category; applyFilters(); };
$("stage-filter").onchange = event => { state.stage = event.target.value; applyFilters(); };
jump.onchange = () => goToScene(jump.value);
$("search").value = state.query;
$("search").oninput = event => {
  state.query = event.target.value.trim().toLowerCase();
  state.activeBlock = null;
  applyFilters();
};
function clearFilters() {
  state.query = $("search").value = "";
  state.constraintFilter = "all";
  state.activeBlock = null;
  state.diffOnly = false;
  applyFilters();
}
$("reset-search").onclick = () => { state.category = state.stage = "all"; clearFilters(); };
$("clear-filter").onclick = clearFilters;
for (const kind of ["old", "new", "clear"]) $("scene-" + kind).onclick = () => {
  const scene = sceneById.get(state.activeScene);
  const visible=visibleEntries(scene);
  if (kind==='clear') {
    if ($('override').checked) setChoices(scene,visible.filter(e=>!state.locks[e.key]).map(e=>e.key),null);
  } else batch(scene,visible,kind,$('override').checked);
  $('override').checked=false;
  refreshEntries();
};
$("diff-only").onchange = e => { state.diffOnly = e.target.checked; rerender(); };
$("constraint-filter").onchange = e => { state.constraintFilter = e.target.value; rerender(); };
$("clear-block").onclick = () => { state.activeBlock = null; rerender(); };
$("next-pending").onclick = () => pending();
$("undo").onclick = () => travel(false);
$("redo").onclick = () => travel(true);
document.addEventListener("keydown", keys);

function send(commit, choices, done) {
  if (busy || offline || (commit && (bookWrites || state.bookError))) return;
  clearTimeout(syncTimer);
  busy = true;
  document.querySelector("main").inert = true;
  notify(commit ? "正在提交并更新页面…" : "正在回写…");
  const payload = { reviewId: review.reviewId, choices, previous: state.applied, message: message.value, dispositions: state.issueStates };
  syncChain.then(() => post(commit ? "commit" : "apply", Object.assign(payload, { revision: state.syncRevision }))).then(result => {
    if (result.revision) state.syncRevision = result.revision;
    if (commit) {
      try { localStorage.removeItem(storageKey); } catch (error) { notify(error.message, true); }
      if (result.regenerated) { location.reload(); return; }
      notify(`已提交 ${result.commit.slice(0, 12)}，请重新生成页面。${result.regenerationError || ""}`, true);
      return;
    }
    const before = state.applied;
    state.applied = choices;
    if (done) done();
    else {
      state.past.push({ label: "回写工作区", disk: true, before, after: choices });
      state.future = [];
      notify(`已回写 ${result.applied} 条，可撤销`);
    }
    saveState();
  }).catch(error => notify(error.message, true)).then(() => {
    busy = false;
    if (!commit) saveProject(true);
    document.querySelector("main").inert = false;
    updateProgress();
  });
}
message.value = state.message;
message.oninput = () => { state.message = message.value; saveState(); updateProgress(); };
$("apply-button").onclick = () => send(false, Object.assign({}, state.choices));
$("commit-review").onclick = () => send(true, state.choices);
if (review.pr) {
  const link = $("pr-link");
  link.hidden = false;
  link.href = review.pr.url;
  link.textContent = `PR #${review.pr.number} · ${review.pr.title}`;
  $("commit-review").textContent = "提交并推送 PR";
  $("commit-context").textContent = `推送到 ${review.pr.repository}:${review.pr.headRefName}`;
}
if (offline) $("commit-context").textContent = "通过本机服务打开即可回写和提交";
if (review.lastCommit) {
  const link = $("commit-result");
  link.hidden = false;
  link.textContent = `已提交 ${review.lastCommit.hash.slice(0, 12)}`;
  if (review.lastCommit.url) link.href = review.lastCommit.url;
}
bindDelivery();
bindWorkspace();
initializeCorpus();
bindNotebook();
if (review.scenes.length) {
  applyFilters();
  syncReady = true;
  if (state.cursor) selectKey(state.cursor);
  if (state.anchor && entryNodes.has(state.anchor.key)) {
    const anchor = entryNodes.get(state.anchor.key);
    window.scrollBy(0, anchor.getBoundingClientRect().top - state.anchor.top);
  }
  if (review.stale.length) notify(`已跳过外部变更的草稿：${review.stale.join('、')}`,true);
}
else {
  $("review-complete").hidden = false;
  panel.hidden = true;
  $("next-pending").disabled = true;
  updateProgress();
}
