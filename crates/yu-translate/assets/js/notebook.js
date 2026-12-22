import { chainContinuousActive, chainNodeContainsKey, currentRouteLine, exitRouteMode, renderChainScene, routeModeActive, setRouteContinuous, updateChainActiveScene } from './chains.js';
import { diffText } from './delivery.js';
import { closeInspector, contextFor, inspect } from './inspector.js';
import { allNotes, memoryAllowed, memoryFilters, noteCard, notePending } from './proof.js';
import { addVariants } from './quality.js';
import { $, applyFilters, button, change, element, entryNodes, finalText, library, offline, patch, review, saveState, selectScene, setChoices, showPanel, state, updateProgress } from './review.js';
import { VirtualList } from './vlist.js';
import { prefs, remember, selectKey, selectedKey } from './workbench.js';

const bookGroups = ["notes", "approved", "accepted"];

let savingBook = Promise.resolve();

let bookWrites = 0;

let conflicts = [];

let conflictByText = new Map();

let desk = "";

let pageSize = 20;

function persistBook(action) {
  if (offline || !action.changes.some(([group]) => bookGroups.indexOf(group) >= 0)) return;
  const snapshot = { reviewId: review.reviewId };
  for (const group of bookGroups) snapshot[group] = Object.assign({}, state[group]);
  bookWrites++;
  $("book-status").textContent = "校勘簿保存中";
  savingBook = savingBook.then(() => {
    snapshot.revision = state.revision;
    return fetch("/api/notebook", {
      method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(snapshot)
    }).then(response => response.json().then(data => {
      if (!response.ok) throw new Error(data.error);
      state.revision = data.revision;
      state.bookError = "";
      $("book-status").textContent = "校勘簿已存本机";
    }));
  }).catch(error => {
    state.bookError = `校勘簿仅保存在浏览器：${error.message}`;
    $("book-status").textContent = state.bookError;
  }).then(() => {
    bookWrites--;
    saveState();
    updateProgress();
  });
}

function locate(key, annotate = false) {
  const ref = library.entries.get(key);
  if (!ref) return;
  remember();
  if (routeModeActive() && !currentRouteLine().nodes.some(n => n.sceneId === ref.scene.id)) {
    exitRouteMode();
  }
  if (chainContinuousActive() && currentRouteLine().nodes.some(n => n.sceneId === ref.scene.id)) {
    openDesk("");
    closeInspector();
    const line = currentRouteLine();
    if (!chainNodeContainsKey(line, key)) { setRouteContinuous(false); selectScene(ref.scene.id); selectKey(key, true); inspect(key, annotate ? 'note' : 'source'); return; }
    updateChainActiveScene(ref.scene.id);
    if (VirtualList.isActive()) {
      VirtualList.ensureKeyMounted(key, 'center');
      selectKey(key, false);
      inspect(key, annotate ? 'note' : 'source');
      return;
    }
    let node = entryNodes.get(key);
    if (!node) { renderChainScene(); node = entryNodes.get(key); }
    if (node) {
      node.scrollIntoView({ block: 'center' });
      selectKey(key, false);
      inspect(key, annotate ? 'note' : 'source');
    }
    return;
  }
  state.category = state.stage = state.constraintFilter = "all";
  if (!ref.scene.changeCount || state.finished[ref.scene.id]) {state.full=true;$('workspace-mode').value='full';}
  state.activeScene = ref.scene.id;
  state.query = $("search").value = "";
  state.activeBlock = null;
  state.diffOnly = false;
  if (!['voice','proposal'].includes(state.reviewMode)) state.reviewMode = 'compare';
  openDesk("");
  applyFilters();
  showPanel("toggle-guide", false);
  if (VirtualList.isActive()) VirtualList.ensureKeyMounted(key, 'center');
  const node = entryNodes.get(key);
  if (!node) return;
  node.focus({ preventScroll: true });
  inspect(key, annotate ? 'note' : 'source');
  requestAnimationFrame(() => {
    if (node.isConnected && selectedKey === key) node.scrollIntoView({ block: 'center' });
  });
}

function sourceLink(key) {
  return library.entries.has(key) ? button(key, () => locate(key)) : element("code", "", key);
}

function makeMemory(scene, entry) {
  const details = element("details", "memory");
  const key = entry.key;
  const current = finalText(scene, entry);
  const approved = state.approved[key];
  const isApproved = approved && approved.jp === entry.japanese && approved.cn === current;
  const count = (library.byText.get(entry.japanese) || []).filter(row => row.key !== key).length;
  const nearby = library.neighbors(entry.japanese);
  const label = ["译例", count && `同句 ${count}`, nearby.length && `近似 ${nearby.length}`, isApproved && "已审定"].filter(Boolean).join(" · ");
  details.append(element("summary", "", label));
  details.ontoggle = () => {
    if (!details.open || details.children.length > 1) return;
    const content = element("div", "memory-body");
    if (current) {
      const reason=element('input');reason.placeholder='审定理由或适用语境';reason.setAttribute('aria-label','审定理由');reason.value=approved && approved.reason || '';
      const approve = button(isApproved ? "取消审定" : "将当前译文收入审定库", () => {
        const value = isApproved ? null : { jp: entry.japanese, cn: current, reason:reason.value };
        change(`${key} · ${isApproved ? "取消审定" : "收入审定库"}`, [patch("approved", key, value)]);
      });
      content.append(element("p", "", `当前译文　${current}`), reason,approve);
    }
    memoryFilters(content,()=>{content.remove();details.ontoggle();});
    const matches = library.examples(entry.japanese, key, state);
    if (!matches.length) content.append(element("p", "", "尚无可参考的历史译例。"));
    for (const match of matches) {
      const row = element("article", "memory-row");
      const exact = match.jp === entry.japanese;
      row.append(element("small", "", `${match.kind} · ${match.origin}`), sourceLink(match.source));
      if (!exact) {
        const a=element('p','jp'),b=element('p','jp');
        diffText(a,entry.japanese,match.jp,'old');diffText(b,entry.japanese,match.jp,'new');row.append(a,b);
      }
      if (match.origin==='审定译法') row.append(element('p','',state.approved[match.source].reason || ''));
      row.append(element("blockquote", "", match.cn), element('small','', match.context), contextFor(match.source));
      if (current !== match.cn) row.append(button("采用此译法", () => {
        setChoices(scene, [key], { kind: "custom", base: "new", text: match.cn },'译例 · '+match.origin);
      }));
      content.append(row);
    }
    details.append(content);
  };
  return details;
}

function conflictCard(group) {
  const card = element("article", "desk-card");
  const accepted = state.accepted[group.id];
  card.append(element("h3", "", `${group.priority} · ${group.versions.size} 种译法 · ${accepted ? "语境差异" : "待核对"}`));
  card.append(element("p", "jp", group.jp));
  for (const [cn, keys] of group.versions) {
    const row = element("div", "variant");
    row.append(element("blockquote", "", cn || "（空译文）"), element("small", "", `${keys.length} 处`));
    const locations = element("details");
    locations.append(element("summary", "", "其余出处"));
    keys.forEach((key, i) => (i < 3 ? row : locations).append(sourceLink(key)));
    if (keys.length > 3) row.append(locations);
    card.append(row);
  }
  addVariants(card, group);
  card.append(button(accepted ? "重新核对" : "认定为语境差异", () => {
    change("异译判断", [patch("accepted", group.id, accepted ? null : { reason: card.querySelector(".reason").value || "语境差异" })]);
  }));
  return card;
}

function exportNotes() {
  const lines = ["# 译文审校批注"];
  let section = '';
  for (const [key,note] of allNotes().sort((a,b)=>a[1].kind.localeCompare(b[1].kind))) {
    const target = 'docs/translate/contracts/' + ({ '术语建议': 'glossary.md', '规范建议': 'checks.md' }[note.kind] || 'decisions.md');
    if (section !== target) { section = target; lines.push(`\n# ${target} · 待整理`); }
    lines.push(`\n## ${note.kind} · ${key} · ${notePending(key,note) ? "待处理" : "已处理"}`, `\n原文：${note.jp}`, `\n译文：${note.cn || ""}`, `\n片段：${note.quote || "全文"} · ${note.updated || ""}\n\n${note.body}\n\n处理：${note.reason || ""}`);
  }
  const link = element("a");
  link.href = URL.createObjectURL(new Blob([lines.join("\n")], { type: "text/markdown;charset=utf-8" }));
  link.download = "translation-notes.md";
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 1000);
}

function refreshDesk() {
  conflicts = library.conflicts();
  conflictByText = new Map(conflicts.map(group => [group.jp, group]));
  $("conflict-count").textContent = conflicts.filter(c => !state.accepted[c.id]).length;
  $("note-count").textContent = allNotes().filter(([key,note])=>notePending(key,note)).length;
  $("memory-count").textContent = Object.keys(state.approved).length;
  if (desk) renderDesk();
}

function openDesk(kind) {
  desk = kind;
  pageSize = 20;
  $("desk").hidden = !kind;
  for (const b of document.querySelectorAll("[data-desk]")) b.setAttribute("aria-pressed", String(b.dataset.desk === kind));
  if (!kind) return;
  $("desk-search").value = "";
  $("desk-filter").replaceChildren();
  const options = {
    notes: ["待处理", "已处理", "全部", "修改理由", "疑问", "待讨论", "术语建议", "规范建议"],
    conflicts: ["待核对", "优先核对", "一般", "短句", "语境差异", "全部"],
    memory: ["全部来源", "审定译法", "定稿正例", "Git", "旧人工稿"]
  };
  for (const value of options[kind]) $("desk-filter").append(new Option(value, value));
  $('memory-filters').replaceChildren();
  if (kind==='memory') memoryFilters($('memory-filters'),renderDesk);
  $("export-notes").hidden = kind !== "notes";
  $("desk-title").textContent = { notes: "逐句批注", conflicts: "同句异译", memory: "翻译记忆库" }[kind];
  $("desk-intro").textContent = {
    notes: "按类别汇总修改理由与待讨论事项。导出全部批注，可用于修订术语表和翻译规范。",
    conflicts: "按完全相同的日文分组，比较当前选稿与其他场景工作稿。译法或出处变化后重新核对。",
    memory: "按原文、译文或坐标查找译例。在文中展开「译例」，可查看相似句、采用译法或收入审定库。"
  }[kind];
  renderDesk();
  $("desk").scrollIntoView({ block: "start" });
}

function renderDesk() {
  const list = $("desk-list");
  const filter = $("desk-filter").value;
  const q = $("desk-search").value.trim().toLowerCase();
  const matches = values => !q || values.some(v => v && v.toLowerCase().includes(q));
  let count = 0;
  list.replaceChildren();
  if (desk === "notes") {
    for (const [key,note] of allNotes()) {
      if (["全部", note.kind, notePending(key,note) ? "待处理" : "已处理"].indexOf(filter) < 0 || !matches([key, note.body, note.jp, note.cn,note.quote,note.reason])) continue;
      if (++count <= pageSize) list.append(noteCard(key, note));
    }
  } else if (desk === "conflicts") {
    for (const group of conflicts) {
      if (filter !== '全部' && Boolean(state.accepted[group.id]) !== (filter === '语境差异')) continue;
      if (['短句','一般','优先核对'].indexOf(filter) >= 0 && filter !== group.priority) continue;
      if (!matches([group.jp, ...group.versions.keys(), ...[...group.versions.values()].map(keys => keys.join(" "))])) continue;
      if (++count <= pageSize) list.append(conflictCard(group));
    }
  } else if (desk === "memory") {
    const add = (key, jp, cn, origin) => {
      if (!memoryAllowed(key) || prefs.memoryOrigin==='仅审定' && origin!=='审定译法' || prefs.memoryOrigin==='排除旧人工稿' && origin==='旧人工稿') return;
      if (filter !== "全部来源" && !origin.startsWith(filter)) return;
      if (!matches([key, jp, cn])) return;
      if (++count > pageSize) return;
      const card = element("article", "desk-card");
      card.append(element("small", "", origin), sourceLink(key), element("p", "jp", jp), element("blockquote", "", cn));
      if (origin === "审定译法") card.append(button("取消审定", () => change("取消审定", [patch("approved", key, null)])));
      list.append(card);
    };
    for (const key of Object.keys(state.approved)) add(key, state.approved[key].jp, state.approved[key].cn, "审定译法");
    for (const [key, jp, , history] of review.corpus) {
      for (const [origin, cn] of history) add(key, jp, cn, origin);
    }
  }
  $("desk-total").textContent = `${count} 项`;
  $("more").hidden = count <= pageSize;
  if (!count) list.append(element("p", "", "此范围内暂无记录，可切换筛选条件。"));
}

function bindNotebook() {
  for (const b of document.querySelectorAll("[data-desk]")) b.onclick = () => openDesk(desk === b.dataset.desk ? "" : b.dataset.desk);
  $("desk-close").onclick = () => openDesk("");
  $("desk-search").oninput = $("desk-filter").onchange = () => { pageSize = 20; renderDesk(); };
  $("more").onclick = () => { pageSize += 20; renderDesk(); };
  $("export-notes").onclick = exportNotes;
  $("book-status").textContent = state.bookError || (offline ? "校勘簿仅存浏览器" : "");
  refreshDesk();
}

export {
  bindNotebook,
  bookGroups,
  bookWrites,
  conflictByText,
  conflictCard,
  conflicts,
  desk,
  locate,
  makeMemory,
  openDesk,
  persistBook,
  refreshDesk,
  renderDesk,
  sourceLink,
};
