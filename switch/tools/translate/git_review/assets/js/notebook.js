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
  state.category = state.stage = state.constraintFilter = "all";
  state.activeScene = ref.scene.id;
  state.query = $("search").value = "";
  state.activeBlock = null;
  state.diffOnly = false;
  state.reviewMode = "compare";
  openDesk("");
  applyFilters();
  showPanel("toggle-guide", false);
  const node = entryNodes.get(key);
  node.focus({ preventScroll: true });
  node.scrollIntoView({ block: "center" });
  inspect(key, annotate ? 'note' : 'source');
}

function sourceLink(key) {
  return library.entries.has(key) ? button(key, () => locate(key)) : element("code", "", key);
}

function makeAnnotation(scene, entry) {
  const key = entry.key;
  const saved = state.notes[key];
  const draftKey = `note:${key}`;
  const draft = state.drafts[draftKey] || saved || {};
  const details = element("details", "annotation");
  details.append(element("summary", "", saved ? `${saved.done ? "已处理" : "批注"} · ${saved.kind}` : "写批注"));
  const form = element("div", "annotation-form");
  const type = element("select");
  type.setAttribute("aria-label", "批注类别");
  for (const kind of ["修改理由", "疑问", "待讨论", "术语建议", "规范建议"]) type.append(new Option(kind, kind));
  type.value = draft.kind || "修改理由";
  const area = element("textarea");
  area.rows = 3;
  area.placeholder = "记录取舍依据、疑问或建议补入的规范…";
  area.setAttribute("aria-label", `${key} 的审校批注`);
  area.value = draft.body || "";
  const save = button("保存批注", () => {
    const note = { kind: type.value, body: area.value.trim(), jp: entry.japanese, cn: finalText(scene, entry), done: false };
    delete state.drafts[draftKey];
    change(`${key} · 保存批注`, [patch("notes", key, note)]);
  });
  save.className = "primary";
  save.disabled = !area.value.trim();
  area.oninput = type.onchange = () => {
    state.drafts[draftKey] = { kind: type.value, body: area.value };
    save.disabled = !area.value.trim();
    saveState();
  };
  form.append(type, area, save);
  if (saved) {
    form.append(noteToggle(key, saved), button("删除批注", () => {
      delete state.drafts[draftKey];
      change(`${key} · 删除批注`, [patch("notes", key, null)]);
    }));
  }
  details.append(form);
  return details;
}

function noteToggle(key, note) {
  return button(note.done ? "重新打开" : "标为已处理", () => {
    change(`${key} · 更新批注`, [patch("notes", key, Object.assign({}, note, { done: !note.done }))]);
  });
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
      const approve = button(isApproved ? "取消审定" : "将当前译文收入审定库", () => {
        const value = isApproved ? null : { jp: entry.japanese, cn: current };
        change(`${key} · ${isApproved ? "取消审定" : "收入审定库"}`, [patch("approved", key, value)]);
      });
      content.append(element("p", "", `当前译文　${current}`), approve);
    }
    const matches = library.examples(entry.japanese, key, state);
    if (!matches.length) content.append(element("p", "", "尚无可参考的历史译例。"));
    for (const match of matches) {
      const row = element("article", "memory-row");
      const exact = match.jp === entry.japanese;
      row.append(element("small", "", `${exact ? "同句" : `字面相似 ${match.score}%`} · ${match.origin}`), sourceLink(match.source));
      if (!exact) row.append(element("p", "jp", match.jp));
      row.append(element("blockquote", "", match.cn), element('small','', match.context), contextFor(match.source));
      if (current !== match.cn) row.append(button("采用此译法", () => {
        setChoices(scene, [key], { kind: "custom", base: "new", text: match.cn });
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

function noteCard(key, note) {
  const card = element("article", "desk-card");
  card.append(element("h3", "", `${note.kind} · ${note.done ? "已处理" : "待处理"}`), sourceLink(key));
  card.append(element("p", "jp", note.jp), element("blockquote", "", note.cn), element("p", "marginalia", note.body));
  card.append(noteToggle(key, note));
  if (library.entries.has(key)) card.append(button("回到批注", () => locate(key, true)));
  return card;
}

function exportNotes() {
  const lines = ["# 译文审校批注"];
  let section = '';
  for (const key of Object.keys(state.notes).sort((a,b) => state.notes[a].kind.localeCompare(state.notes[b].kind))) {
    const note = state.notes[key];
    const target = { '术语建议': 'glossary.md', '规范建议': 'style-guide.md' }[note.kind] || 'decisions.md';
    if (section !== target) { section = target; lines.push(`\n# ${target} · 待整理`); }
    lines.push(`\n## ${note.kind} · ${key} · ${note.done ? "已处理" : "待处理"}`, `\n原文：${note.jp}`, `\n译文：${note.cn || ""}`, `\n${note.body}`);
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
  $("note-count").textContent = Object.keys(state.notes).filter(k => !state.notes[k].done).length;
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
    for (const key of Object.keys(state.notes)) {
      const note = state.notes[key];
      if (["全部", note.kind, note.done ? "已处理" : "待处理"].indexOf(filter) < 0 || !matches([key, note.body, note.jp, note.cn])) continue;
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
