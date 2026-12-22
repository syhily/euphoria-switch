import { bindRouteLines, chainBatchVisible, chainBuildModel, chainContinuousActive, chainGoToScene, chainSceneOrder, currentRouteLine, exitRouteMode, refreshChainBatchBar, refreshChainHeader, renderChainScene, routeModeActive, syncRouteChrome, updateChainActiveScene, updateRouteSummaryText } from './chains.js';
import { batch, bindDelivery, canBatch, deliveryEntries, drawHeadings, preview, previewRequest, setPreview, setPreviewRequest } from './delivery.js';
import { appendSceneGuides, guideText, lineAddress, renderBrief, sceneGuides } from './guidance.js';
import { checkChoice, closeInspector, currentText, initializeCorpus, inspect, recount } from './inspector.js';
import { bindLayout, resetLayout } from './layout.js';
import { TranslationLibrary } from './library.js';
import { bindNotebook, bookGroups, bookWrites, conflictByText, desk, persistBook, refreshDesk, sourceLink } from './notebook.js';
import { openRisks, riskGroup, riskInbox, sceneStatus, verdict } from './proof.js';
import { bindProposal, hasTargetDelta, prTarget, proposalDeltaCounts, updateProposalTarget } from './proposals.js';
import { gameReader, preflight, renderPasses, withRechecks } from './quality.js';
import { pending, readingGroups } from './reading.js';
import { bindRecovery, requireSync } from './recovery.js';
import { revisionList } from './revisions.js';
import { VirtualList } from './vlist.js';
import { voicePanel } from './voices.js';
import { bindWorkspace, inspectTab, keys, originalCards, paragraph, post, prefs, remember, saveProject, selectKey, selectedKey, setSyncReady, setZen, syncChain, syncTimer } from './workbench.js';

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
  provenance:{}, deferred:{}, ruleReview:{}, full:false, right:'adopted', locks:{}, finished:{}, riskChecks:{}, reviewId: review.reviewId, choices: {}, issueStates: {}, blockReviews: {}, flags: {}, drafts: {},
  applied: {}, past: [], future: [], category: "all", stage: "all", reviewMode: "compare",
  constraintFilter: "all", activeBlock: null, diffOnly: false, query: "", routeLine: "", routeContinuous: true,
  message: review.pr ? `chore(translate): review PR #${review.pr.number}` : "chore(translate): review translations"
};

const library = new TranslationLibrary(review.corpus, review.scenes);

let busy = false;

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

function change(label, patches, redraw = true, origin = null) {
  for (const [group,key,prior,value] of patches.slice()) {
    if(group==='choices' && JSON.stringify(prior)!==JSON.stringify(value)) {
      patches.push(patch('provenance',key,value?{origin:origin||choiceLabel(value),at:new Date().toISOString()}:null));
    }
    if (group==='choices' && value && state.deferred[key]) patches.push(patch('deferred',key,null));
  }
  const changes = patches.filter(([, , a, b]) => JSON.stringify(a) !== JSON.stringify(b));
  if (busy || !changes.length) return;
  if (changes.some(([group,key]) => group === 'choices' && (state.locks[key] || state.finished[library.entries.get(key).scene.id]))) {
    notify('请先解除该片段的锁定'); return;
  }
  if (changes.some(([group])=>group==='choices')) {
    if (changes.some(([group,,,value])=>group==='choices' && isCustomChoice(value))) state.right='adopted';
    setPreviewRequest(previewRequest + 1);
    if (state.reviewMode === 'delivery') state.reviewMode = review.pr ? 'proposal' : 'compare';
    setPreview(null);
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
  if (updated.size) resetLayout();
  persistBook(action);
  if ($('risk-inbox').open) riskInbox();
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
      if (state.reviewMode === 'delivery') state.reviewMode = review.pr ? 'proposal' : 'compare';
      setPreviewRequest(previewRequest + 1);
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
  return card.kind === "qa" && (choice === 'old' || review.pr && !choice ? card.before != null : card.after != null);
}

function matchesConstraint(entry, index, scene) {
  const choice = choicesFor(scene.id)[entry.key];
  if (state.activeBlock && !chainContinuousActive()) {
    const block = scene.blocks.find(item => item.id === state.activeBlock);
    if (!block || index < block.startIndex || index > block.endIndex) return false;
  }
  if (state.constraintFilter.startsWith('issue:')) return openRisks(entry).some(m=>riskGroup(m)===state.constraintFilter.slice(6));
  if (state.constraintFilter.startsWith('pr:')) return entry.proposal?.status===state.constraintFilter.slice(3);
  switch (state.constraintFilter) {
    case 'deferred': return !!state.deferred[entry.key];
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
  const line = currentRouteLine();
  let list = review.scenes.filter(scene => (state.constraintFilter!=='deferred' || scene.entries.some(e=>state.deferred[e.key])) && (!state.constraintFilter.startsWith('pr:') || scene.entries.some(e=>e.proposal?.status===state.constraintFilter.slice(3))) && (state.full || line || scene.changeCount && !state.finished[scene.id]) && (line || matchesCategory(scene)) && (line || state.stage === "all" || scene.stage === state.stage)
    && (!state.query || scene.entries.some(entry => matchesSearch(scene, entry))));
  if (line) {
    const order = chainSceneOrder(line);
    list = list.filter(scene => order.has(scene.id)).sort((a, b) => order.get(a.id) - order.get(b.id));
  }
  return list;
}

function choicesFor(sceneId) {
  return state.choices[sceneId] || {};
}

function reviewedCount(scene) {
  return Object.keys(choicesFor(scene.id)).length;
}

function updateProgress() {
  revisionList();
  $('deferred-list').textContent='暂缓 · '+Object.keys(state.deferred).length;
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
  const target = prTarget();
  const hasDelta = Object.keys(state.choices).some(sid => Object.keys(state.choices[sid]).some(key => {
    const ref = library.entries.get(key);
    return ref && hasTargetDelta(ref.entry, state.choices[sid][key], target);
  }));
  $("commit-review").disabled = busy || offline || bookWrites > 0 || Boolean(state.bookError) || !hasDelta || !message.value.trim();
  updateProposalTarget();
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
  const sample = $('scene-sample');
  sample.replaceChildren(`${scene.segment} · ${scene.route} · ${scene.entries.length} 句，${scene.changeCount} 处变更`);
  if (scene.sampleKey && state.reviewMode !== 'cold') sample.append('　', sourceLink(scene.sampleKey), ` ${scene.sample}`);
  if (chainContinuousActive()) {
    const cm = chainBuildModel();
    refreshChainHeader(cm);
  } else {
    $("zen-progress").textContent = `${scene.id} · ${count} / ${scene.changeCount}`;
  }
  if (!$("pass-panel").hidden) renderPasses();
  if (!$("write-panel").hidden) preflight();
  const stats = scene.constraintSummary;
  $("constraint-overview-status").textContent = `新增问题 ${stats.introduced}　修复 ${stats.fixed}　待判断 ${stats.review}`;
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
  if (review.pr) return base==='old'?`${review.pr.baseRefName} 主稿 / Discard PR`:'PR 建议 / 采用';
  return base === "old" ? "现有稿" : "变更稿";
}

function choiceLabel(choice) {
  if (choice==='old'||choice==='new') return '已选'+baseLabel(choice);
  if (isCustomChoice(choice)) return `已选自定义 · 基于${baseLabel(choice.base)}`;
  return "待审";
}

function setChoices(scene, keys, choice, origin = null) {
  if (state.finished[scene.id]) { notify('请先重开本场'); return; }
  if (review.pr && choice==='new' && keys.some(k=>{const e=library.entries.get(k).entry;return !e.proposal||e.proposal.blocked||originalCards.get(k).some(c=>c.severity==='hard'&&c.after!=null);})) {notify('PR 建议缺失或命中阻断项，请逐句核对并手改',true);return;}
  if (isCustomChoice(choice)) state.right='adopted';
  const patches = keys.map(key => ["choices", key, choicesFor(scene.id)[key] || null, choice, scene.id]);
  if (keys.length === 1 && isCustomChoice(choice)) {
    const draft = `${keys[0]}:${choice.base}`;
    if (state.drafts[draft] !== undefined) patches.push(patch('drafts',draft,null));
  }
  change(`${scene.id} · ${choice ? choiceLabel(choice) : '清除选择'} ${keys.length} 条`, withRechecks(patches),true,origin);
  if (keys.length === 1 && choice && prefs.auto && !desk) pending();
}

function finalText(scene, entry) {
  const choice = choicesFor(scene.id)[entry.key];
  if (isCustomChoice(choice)) return choice.text;
  return choice === 'old' || review.pr && !choice ? entry.before : entry.after;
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

function makeConstraintDetails(scene, entry, cards = entry.constraints) {
  const details = element("details", "constraint-details");
  const counts = cards.reduce((result, card) => {
    result[card.status] = (result[card.status] || 0) + 1;
    return result;
  }, {});
  const summaryText = Object.keys(counts).map(status => `${constraintLabel(status)} ${counts[status]}`).join(" · ");
  details.append(element("summary", "", `约束 ${cards.length} · ${summaryText}`));
  const list = element("div", "constraint-card-list");
  for (const card of cards) {
    const node = element("article", `constraint-card ${card.status}`);
    const head = element("div", "constraint-card-head");
    head.append(element("strong", "", card.title));
    const label = {link:'逐句关联',focus:'本场要点',sequence:'前后场连读',voice:'角色转折',decision:'既有判例',example:'声线例句'}[card.kind];
    if (label) node.dataset.guide = card.kind;
    head.append(element("span", "constraint-status", label || constraintLabel(card.status)));
    if (card.kind === "qa") head.append(element("span", "severity-label", card.severity));
    node.append(head);
    if (card.action) node.append(element('p','',card.action));
    if (card.level) {
      const outcome=verdict(entry,card,currentText(entry.key));
      node.append(element('p','',`基准稿：${card.beforeVerdict || '未命中'} · 采用稿：${outcome}`));
      if (card.reason && card.reason!=='—') node.append(element('p','',card.reason));
    } else if (card.source || card.expected) {
      node.append(element("p", "", [card.source && `${card.level === 'hard' ? "译文用词" : "原文命中"}：${card.source}`, card.expected && `建议译法：${card.expected}`].filter(Boolean).join("\n")));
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
  const saved = state.blockReviews[key] || { note: "" };
  const details = element("details", "block-review");
  details.append(element("summary", "", `块 ${block.number} · ${block.startKey} → ${block.endKey} · 变更 ${block.changedCount}`));
  const content = element("div", "block-review-content");
  const noteLabel = element("label", "block-note-label", "批注／待修 key");
  const note = element("textarea", "block-note");
  note.rows = 2;
  note.value = saved.note || "";
  note.addEventListener("change", () => {
    change(`${scene.id} · 分块批注`, [patch("blockReviews", key, note.value ? { note: note.value } : null)], false);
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
  const mode = state.reviewMode;
  const same = container.dataset.scene === scene.id && container.dataset.mode === mode;
  const opened = same ? [...container.querySelectorAll("details")].map(d => d.open) : [];
  container.dataset.scene = scene.id;
  container.dataset.mode = mode;
  container.replaceChildren();
  renderBrief(scene);
  if (mode !== "cold" && scene.voiceGuides.length) container.append(voicePanel(scene));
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
  const blocks = element("section", "constraint-section");
  blocks.append(element("h3", "", "分块批注（每块最多 25 个 key）"));
  const list = element("div", "block-list");
  for (const block of scene.blocks) list.append(makeBlockReview(scene, block));
  blocks.append(list);
  container.append(blocks);
  [...container.querySelectorAll("details")].forEach((d, i) => { if (i < opened.length) d.open = opened[i]; });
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
  return scene.entries.filter((entry, index) => (!state.diffOnly || entry.changed) && matchesSearch(scene, entry) && matchesConstraint(entry, index, scene));
}

let lastSingleSceneSig = "";

function groupForKeyInList(groups, key) {
  for (const g of groups) if (g.some(e => e.key === key)) return g;
  return null;
}

function refreshPatchedRows(action) {
  if (!action || !Array.isArray(action.changes) || !action.changes.length) return false;
  const allowed = new Set(["choices", "provenance", "deferred", "flags", "locks", "notes", "approved"]);
  if (!action.changes.every(([g]) => allowed.has(g))) return false;
  const touched = new Map();
  for (const [g, key] of action.changes) {
    if (g !== "provenance") {
      const ref = library.entries.get(key);
      if (ref) touched.set(ref.scene.id, ref.scene);
    }
  }
  if (!touched.size) return true;

  const renderSingle = !chainContinuousActive() && VirtualList.isActive();
  if (!chainContinuousActive() && !renderSingle && !entryNodes.size) return false;

  const singleScene = !chainContinuousActive() ? sceneById.get(state.activeScene) : null;
  const singleVisible = singleScene && !renderSingle ? visibleEntries(singleScene) : null;
  const singleGroups = singleVisible ? readingGroups(singleScene, singleVisible) : null;

  for (const [sid, scene] of touched) {
    const keys = action.changes.filter(([, k]) => library.entries.get(k)?.scene?.id === sid).map(([, k]) => k);
    for (const key of keys) {
      let node = entryNodes.get(key);
      if (!node && VirtualList.isActive()) node = null;
      if (!node || !node.isConnected) continue;
      if (chainContinuousActive() && !node.querySelector(`.part[data-key="${CSS.escape(key)}"]`)) continue;
      let group = singleGroups ? groupForKeyInList(singleGroups, key) : null;
      if (!group) {
        if (VirtualList.isActive()) {
          const items = VirtualList.items();
          for (const it of items) {
            if (it.kind === "group" && it.group.some(e => e.key === key)) { group = it.group; break; }
          }
        }
        if (!group) group = (library.entries.get(key)?.paragraph || [library.entries.get(key).entry]);
      }
      const owner = library.entries.get(key)?.scene || scene;
      const fresh = paragraph(owner, group);
      const idx = node.dataset.vi;
      if (idx !== undefined) fresh.dataset.vi = idx;
      for (const e of group) entryNodes.set(e.key, fresh);
      node.replaceWith(fresh);
    }
  }

  for (const node of entriesNode.querySelectorAll(".entry.current")) node.classList.remove("current");
  for (const lbl of entriesNode.querySelectorAll(".line-number.active-line")) lbl.classList.remove("active-line");
  const sel = entryNodes.get(selectedKey);
  if (sel) {
    sel.classList.add("current");
    for (const part of sel.querySelectorAll(".part")) part.classList.toggle("active-part", part.dataset.key === selectedKey);
    for (const label of sel.querySelectorAll(".line-number")) {
      label.classList.toggle("active-line", (label.dataset.keys || "").split(" ").includes(selectedKey));
    }
  }
  if (chainContinuousActive()) {
    const filterActive = state.diffOnly || state.constraintFilter !== "all" || Boolean(state.query);
    if (filterActive) return false;
    const m = chainBuildModel();
    refreshChainHeader(m);
    refreshChainBatchBar(m);
  }
  updateProgress();
  return true;
}

function refreshEntries(action) {
  if (refreshPatchedRows(action)) return;
  if (chainContinuousActive()) {
    refreshDesk();
    drawHeadings();
    renderChainScene({ preserveScroll: true });
    updateProgress();
    return;
  }
  if (state.reviewMode !== "game") {
    const wasSingle = VirtualList.isActive() && panel.dataset.vlistScene === state.activeScene;
    refreshDesk();
    if (panel.hidden) { updateProgress(); return; }
    drawHeadings();
    const visible = visibleEntries(sceneById.get(state.activeScene));
    entryNodes.clear();
    const groups = readingGroups(sceneById.get(state.activeScene), visible);
    const items = groups.map(group => ({
      kind: "group",
      hKey: `s:${group[0].key}:${group.length}`,
      sceneId: state.activeScene,
      group,
      render: () => paragraph(sceneById.get(state.activeScene), group),
    }));
    panel.dataset.vlistScene = state.activeScene;
    if (items.length) {
      const idx = VirtualList.isActive() && wasSingle ? items.findIndex(it => it.group.some(g => g.key === selectedKey)) : 0;
      VirtualList.mount({
        items,
        startIndex: wasSingle ? 0 : 0,
        onAfterRender: () => {
          for (const node of entriesNode.querySelectorAll(".entry")) {
            const on = Array.from(node.querySelectorAll(".part")).some(p => p.dataset.key === selectedKey);
            node.classList.toggle("current", on);
          }
        },
      });
      if (wasSingle && state.cursor) VirtualList.ensureKeyMounted(state.cursor, "top");
      if (inspectTab && entryNodes.has(selectedKey)) inspect(selectedKey, inspectTab);
    } else {
      VirtualList.unmount();
      entriesNode.replaceChildren();
      closeInspector();
    }
    $("empty-filter").hidden = visible.length > 0;
    const scene = sceneById.get(state.activeScene);
    const count = visible.filter(entry => entry.changed).length;
    const eligible = visible.filter(e => e.initialChange && canBatch(scene, e, $("override").checked)).length;
    $("scope").textContent = `${count} 条变更 · 可批选 ${eligible}`;
    $("scene-old").disabled = $("scene-new").disabled = !eligible || state.reviewMode === "delivery";
    $("scene-clear").disabled = state.reviewMode === "blind" || !$("override").checked || !count || state.reviewMode === "delivery";
    for (const base of ["old", "new"]) $("scene-" + base).textContent = ($("override").checked ? "覆盖为" : "剩余选") + baseLabel(base);
    updateProgress();
    return;
  }
  VirtualList.unmount();
  delete panel.dataset.vlistScene;

  const scene = sceneById.get(state.activeScene);
  refreshDesk();
  if (panel.hidden || !scene) { updateProgress(); return; }
  const active = document.activeElement.closest('.entry');
  const priorTop = entryNodes.get(selectedKey)?.getBoundingClientRect().top;
  drawHeadings();
  const visible = visibleEntries(scene);
  entryNodes.clear();
  const fragment = document.createDocumentFragment();
  const groups = readingGroups(scene,visible);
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
    if (priorTop>0 && priorTop<innerHeight) window.scrollBy(0,selected.getBoundingClientRect().top-priorTop);
  } else closeInspector();
  $('empty-filter').hidden = visible.length > 0;
  const count = visible.filter(entry => entry.changed).length;
  const eligible=visible.filter(e=>e.initialChange && canBatch(scene,e,$('override').checked)).length;
  $('scope').textContent = `${count} 条变更 · 可批选 ${eligible}`;
  $('scene-old').disabled=$('scene-new').disabled=!eligible || state.reviewMode==='delivery';
  $('scene-clear').disabled=state.reviewMode==='blind'||!$('override').checked || !count || state.reviewMode==='delivery';
  for (const base of ['old','new']) $('scene-'+base).textContent=($('override').checked?'覆盖为':'剩余选')+baseLabel(base);
  updateProgress();
}

function renderScene(scene) {
  $('override').checked=false;
  document.body.dataset.reviewMode = state.reviewMode;
  for (const b of document.querySelectorAll("[data-mode]")) b.setAttribute("aria-pressed", String(b.dataset.mode === state.reviewMode));
  $("mode-description").textContent = review.constraints.modes.find(mode => mode.id === state.reviewMode).description;
  const filter0=$('constraint-filter');
  if (state.constraintFilter.startsWith('issue:') && !Array.from(filter0.options).some(o=>o.value===state.constraintFilter)) filter0.append(new Option(state.constraintFilter.slice(6),state.constraintFilter));
  filter0.value = state.constraintFilter;
  $("toggle-filters").textContent = state.constraintFilter === "all" ? "筛选与批量" : filter0.selectedOptions[0].textContent;
  $("clear-block").hidden = !state.activeBlock;
  $("diff-only").checked = state.diffOnly;
  if (chainContinuousActive()) {
    if (scene) renderSceneConstraints(scene);
    updateRouteSummaryText();
    refreshEntries();
    return;
  }
  $("scene-title").textContent = scene.id;
  $("scene-kicker").textContent = scene.stage;
  $("scene-meta").textContent = [scene.path, scene.speakers].filter(Boolean).join("　");
  document.body.dataset.reviewMode = state.reviewMode;
  for (const b of document.querySelectorAll("[data-mode]")) b.setAttribute("aria-pressed", String(b.dataset.mode === state.reviewMode));
  $("mode-description").textContent = review.constraints.modes.find(mode => mode.id === state.reviewMode).description;
  const filter=$('constraint-filter');
  if (state.constraintFilter.startsWith('issue:') && !Array.from(filter.options).some(o=>o.value===state.constraintFilter)) filter.append(new Option(state.constraintFilter.slice(6),state.constraintFilter));
  filter.value = state.constraintFilter;
  $("toggle-filters").textContent = state.constraintFilter === "all" ? "筛选与批量" : $("constraint-filter").selectedOptions[0].textContent;
  $("clear-block").hidden = !state.activeBlock;
  $("diff-only").checked = state.diffOnly;
  renderSceneConstraints(scene);
  refreshEntries();
}

function buildJump(scenes) {
  jump.replaceChildren();
  if (currentRouteLine()) {
    for (const scene of scenes) jump.append(new Option(`${scene.id} · ${scene.stage}`, scene.id));
    jump.disabled = scenes.length === 0;
    return;
  }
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
  $("workspace-mode").value = state.full ? "full" : "changes";
  const visibleScenes = filteredScenes();
  for (const scene of visibleScenes) {
    const tab = tabs.find(t => t.dataset.scene === scene.id);
    if (tab) $("scene-tabs").append(tab);
  }
  const visibleIds = new Set(visibleScenes.map(scene => scene.id));
  for (const tab of tabs) tab.hidden = !visibleIds.has(tab.dataset.scene);
  syncRouteChrome(visibleScenes);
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
  if (chainContinuousActive()) {
    updateChainActiveScene(activeId);
    renderScene(sceneById.get(activeId));
    updateProgress();
  } else {
    selectScene(activeId, false, !routeModeActive() && revealTab);
  }
  updateRouteSummaryText();
}

function selectScene(sceneId, focusTab = false, revealTab = true) {
  if (chainContinuousActive() && sceneById.get(sceneId) && currentRouteLine().nodes.some(n => n.sceneId === sceneId)) {
    if (chainGoToScene(sceneId)) return;
  }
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

const narrow = window.matchMedia("(max-width: 60rem)");

function goToScene(id) {
  remember();
  if (chainContinuousActive()) {
    chainGoToScene(id);
    if (narrow.matches) showPanel("toggle-nav", false);
    return;
  }
  selectScene(id);
  if (narrow.matches) showPanel("toggle-nav", false);
  $("scene-title").scrollIntoView({ block: "start" });
}

function clearFilters() {
  state.query = $("search").value = "";
  state.constraintFilter = "all";
  state.activeBlock = null;
  state.diffOnly = false;
  applyFilters();
}

function refreshReview(reason = "") {
  if (busy || offline) return;
  clearTimeout(syncTimer);
  busy = true;
  document.querySelector("main").inert = true;
  notify(reason ? `${reason}，正在自动刷新审校页…` : "正在拉取最新状态并刷新审校页…");
  const copy = Object.assign({}, state);
  for (const k of bookGroups.concat(["revision", "reviewId", "syncRevision", "bookError"])) delete copy[k];
  post("refresh", { state: copy, preferences: prefs, revision: state.syncRevision }).then(() => {
    try { localStorage.removeItem(storageKey); } catch (error) {}
    busy = false;
    location.reload();
  }).catch(error => {
    busy = false;
    document.querySelector("main").inert = false;
    notify(`刷新失败：${error.message}`, true);
    updateProgress();
  });
}

function send(commit, choices, done) {
  if (busy || offline || (commit && (bookWrites || state.bookError))) return;
  const target=prTarget();
  if (commit && review.pr) {
    const counts = proposalDeltaCounts();
    if (target === 'source' && !confirm(`确认把保留主稿和手改稿（${counts.source} 条）推送到 ${review.pr.repository}:${review.pr.headRefName}？`)) return;
    if (target === 'sync' && counts.source > 0) {
      const lines = [`确认同步？`];
      if (counts.local > 0) lines.push(`- 本地 ${review.pr.baseRefName} 将提交 ${counts.local} 条（采纳与手改）`);
      else lines.push(`- 本地 ${review.pr.baseRefName} 无需新建提交`);
      lines.push(`- PR 分支 ${review.pr.repository}:${review.pr.headRefName} 将推送 ${counts.source} 条（手改与去掉未采纳改动）`);
      if (!confirm(lines.join('\n'))) return;
    }
  }
  saveProject(true);
  busy = true;
  document.querySelector("main").inert = true;
  notify(commit ? (target === 'sync' && review.pr ? "正在同步主分支与 PR 并刷新页面…" : "正在提交并更新页面…") : "正在回写…");
  const payload = { reviewId: review.reviewId, choices, previous: state.applied, message: message.value, dispositions: state.issueStates, target };
  let reloading = false;
  syncChain.then(requireSync).then(() => post(commit ? "commit" : "apply", Object.assign(payload, { revision: state.syncRevision }))).then(result => {
    if (result.revision) state.syncRevision = result.revision;
    if (commit) {
      try { localStorage.removeItem(storageKey); } catch (error) { notify(error.message, true); }
      if (result.regenerated) { reloading = true; busy = false; location.reload(); return; }
      reloading = true;
      busy = false;
      refreshReview(`已提交 ${result.commit.slice(0, 12)}`);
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
  }).catch(error => {
    if (error.stale) {
      reloading = true;
      busy = false;
      refreshReview(error.message);
      return;
    }
    notify(error.message, true);
  }).then(() => {
    if (reloading) return;
    busy = false;
    if (!commit) saveProject(true);
    document.querySelector("main").inert = false;
    updateProgress();
  });
}

function setBusy(value) {
  busy = value;
}

function initReviewState() {
  Object.assign(state, { checks: {}, syncRevision: review.sessionRevision }, review.resume, review.notebook);
  try {
    const saved = JSON.parse(localStorage.getItem(storageKey));
    if (saved && saved.reviewId === review.reviewId) Object.assign(state, saved);
  } catch (error) {
    $("save-indicator").textContent = "草稿读取失败";
  }
}

function bindReviewEvents() {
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
  showPanel("toggle-nav", !narrow.matches);
  narrow.addEventListener("change", () => showPanel("toggle-nav", !narrow.matches));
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
  $("reset-search").onclick = () => { state.category = state.stage = "all"; exitRouteMode(); clearFilters(); };
  $("clear-filter").onclick = clearFilters;
  for (const kind of ["old", "new", "clear"]) $("scene-" + kind).onclick = () => {
    if (chainContinuousActive()) { chainBatchVisible(kind); return; }
    const scene = sceneById.get(state.activeScene);
    const visible=visibleEntries(scene);
    if (kind==='clear') {
      if ($('override').checked) setChoices(scene,visible.filter(e=>!state.locks[e.key]).map(e=>e.key),null);
    } else batch(scene,visible,kind,$('override').checked);
    $('override').checked=false;
    refreshEntries();
  };
  $("diff-only").onchange = e => { state.diffOnly = e.target.checked; rerender(); };
  $("constraint-filter").onchange = e => { state.constraintFilter = e.target.value; applyFilters(); };
  $("clear-block").onclick = () => { state.activeBlock = null; rerender(); };
  $('deferred-list').onclick=()=>{
      if (!Object.keys(state.deferred).length) {notify('按 D 暂缓当前条目');return;}
      remember();state.full=true;$('workspace-mode').value='full';state.query=$('search').value='';
      state.category=state.stage='all'; state.diffOnly=false;state.activeBlock=null;state.constraintFilter='deferred';
      if (state.reviewMode === 'delivery') state.reviewMode = review.pr ? 'proposal' : 'compare';
      applyFilters();
    };
  $("next-pending").onclick = () => pending();
  $("undo").onclick = () => travel(false);
  $("redo").onclick = () => travel(true);
  document.addEventListener("keydown", keys);
  message.value = state.message;
  message.oninput = () => { state.message = message.value; saveState(); updateProgress(); };
  $("apply-button").onclick = () => send(false, Object.assign({}, state.choices));
  $("commit-review").onclick = () => send(true, state.choices);
  $("refresh-review").disabled = offline;
  $("refresh-review").onclick = () => refreshReview();
  review.constraints.modes.push({id:'blind',description:'按段随机交换两稿，点击片段或按 O / P 选择 A / B，选后揭示来源。'});
  review.constraints.modes.push({id:'focus',description:'连续阅读采用稿，点击一句对照各稿。'});
  bindProposal();
  if (offline) $("commit-context").textContent = "通过本机服务打开即可回写和提交";
  if (review.lastCommit) {
    const link = $("commit-result");
    link.hidden = false;
    const last = review.lastCommit;
    if (last.target === "sync" && review.pr) {
      const base = review.pr.baseRefName;
      if (last.local && last.source) link.textContent = `已同步 · ${base} ${last.local.slice(0, 7)} / PR ${last.source.slice(0, 7)}`;
      else if (last.local) link.textContent = `已同步 · ${base} ${last.local.slice(0, 7)}（PR 已一致）`;
      else if (last.source) link.textContent = `已同步 · PR ${last.source.slice(0, 7)}（${base} 已一致）`;
      else link.textContent = `已同步 ${last.hash.slice(0, 12)}`;
    } else {
      link.textContent = `已提交 ${last.hash.slice(0, 12)}`;
    }
    if (last.url) {
      link.href = last.url;
      link.target = "_blank";
      link.rel = "noopener";
    }
  }
  bindDelivery();
  bindWorkspace();
  bindRecovery();
  bindLayout();
  $('risk-inbox').addEventListener('toggle',riskInbox);
  initializeCorpus();
  bindRouteLines();
  bindNotebook();
  if (review.scenes.length) {
    applyFilters();
    setSyncReady(true);
    if (chainContinuousActive() && review.initialRoute === state.routeLine) {
      const firstSection = entriesNode.querySelector(".route-chapter");
      if (firstSection) firstSection.scrollIntoView({ block: "start" });
    } else {
      if (state.cursor && VirtualList.isActive()) VirtualList.ensureKeyMounted(state.cursor, "center");
      if (state.cursor) selectKey(state.cursor);
      if (state.anchor && entryNodes.has(state.anchor.key)) {
        const anchor = entryNodes.get(state.anchor.key);
        window.scrollBy(0, anchor.getBoundingClientRect().top - state.anchor.top);
      }
    }
    if (review.stale.length) notify(`已跳过外部变更的草稿：${review.stale.join('、')}`,true);
  }
  else {
    $("review-complete").hidden = false;
    panel.hidden = true;
    $("next-pending").disabled = true;
    updateProgress();
  }
}

export {
  $,
  activeIssue,
  appendDiff,
  applyFilters,
  baseLabel,
  bindReviewEvents,
  busy,
  button,
  change,
  choiceLabel,
  choicesFor,
  clearFilters,
  contains,
  docFor,
  element,
  entriesNode,
  entryNodes,
  filteredScenes,
  finalText,
  initReviewState,
  isCustomChoice,
  isResolvedIssue,
  jump,
  library,
  makeCitation,
  makeConstraintDetails,
  makeSourceDetails,
  matchesConstraint,
  matchesSearch,
  narrow,
  notify,
  offline,
  panel,
  patch,
  refreshEntries,
  refreshReview,
  renderScene,
  renderSceneConstraints,
  rerender,
  review,
  reviewedCount,
  saveState,
  sceneById,
  selectScene,
  setBusy,
  setChoices,
  showPanel,
  state,
  storageKey,
  tabs,
  travel,
  updateProgress,
  visibleEntries,
};
