import { blindBase } from './blind.js';
import { closeInspector } from './inspector.js';
import { openNotes } from './proof.js';
import { prTarget, targetHead } from './proposals.js';
import { requireSync } from './recovery.js';
import { $, appendDiff, applyFilters, busy, button, choicesFor, clearFilters, element, finalText, isCustomChoice, notify, offline, panel, refreshEntries, refreshReview, rerender, review, saveState, sceneById, setBusy, setChoices, showPanel, state, updateProgress } from './review.js';
import { post, prefs, saveProject, syncChain } from './workbench.js';

const viewColumns = {
  compare: ['old','new'], original: ['jp','adopted'], triple: ['jp','old','adopted'], human: ['jp','human','adopted'],
  blind:['a','b'], focus:['final'], game: ['final'], final: ['final'], cold: ['final'], read: ['final'], voice: ['jp','adopted'], delivery: ['head','commit']
};

const columnNames = { a:'译文 A', b:'译文 B', human:'真人参考', old:'现有译稿', new:'工作稿', adopted:'当前采用稿', result:'最终改动', jp:'日文原文', head:'当前 HEAD', commit:'实际提交稿' };

let preview = null, previewRequest = 0, deliverySide = 'local';

function columns() {
  let cols = state.reviewMode === 'compare' && state.right === 'adopted'
    ? ['old','adopted']
    : (viewColumns[state.reviewMode] || viewColumns.compare);
  cols = cols.slice();
  if (prefs.showJp === false && cols.length > 1) {
    const jpIndex = cols.indexOf('jp');
    if (jpIndex >= 0) cols.splice(jpIndex, 1);
  }
  if (prefs.showHuman && ['proposal','compare','triple','original','voice'].includes(state.reviewMode) && !cols.includes('human')) {
    const at = cols.indexOf('jp');
    cols.splice(at >= 0 ? at + 1 : 0, 0, 'human');
  }
  return cols;
}

const diffCache = new Map();

function diffCachePut(key, htmlFrag) {
  if (diffCache.size >= 4000) {
    const first = diffCache.keys().next().value;
    diffCache.delete(first);
  }
  diffCache.set(key, htmlFrag);
}

function buildDiffFragment(before, after, base) {
  const frag = document.createDocumentFragment();
  if (before === after || !after) { frag.append(document.createTextNode(after || '')); return frag; }
  if (!before) { frag.append(element('ins', '', after)); return frag; }
  const a = Array.from(before), b = Array.from(after);
  let p = 0;
  const lim = Math.min(a.length, b.length);
  while (p < lim && a[p] === b[p]) p++;
  if (p > 0) frag.append(document.createTextNode(a.slice(0, p).join('')));
  let ea = a.length, eb = b.length;
  while (ea > p && eb > p && a[ea - 1] === b[eb - 1]) { ea--; eb--; }
  const sa = a.slice(p, ea), sb = b.slice(p, eb);
  const target = document.createElement('span');
  const same = new Set();
  if (sa.length * sb.length < 120000) {
    const table = Array.from({length:sa.length+1}, () => new Uint32Array(sb.length+1));
    for (let i=sa.length-1;i>=0;i--) for (let j=sb.length-1;j>=0;j--) {
      table[i][j] = sa[i] === sb[j] ? table[i+1][j+1]+1 : Math.max(table[i+1][j],table[i][j+1]);
    }
    let i=0,j=0;
    while (i<sa.length && j<sb.length) {
      if (sa[i] === sb[j]) { same.add(base === 'old' ? i : j); i++; j++; }
      else if (table[i+1][j] >= table[i][j+1]) i++;
      else j++;
    }
  }
  const values = base === 'old' ? sa : sb;
  for (let i=0;i<values.length;) {
    let end=i+1;
    while (end<values.length && same.has(i) === same.has(end)) end++;
    const text = values.slice(i,end).join('');
    if (same.has(i) || i < end) {
      if (same.has(i)) target.append(document.createTextNode(text));
      else target.append(element(base === 'old' ? 'del' : 'ins', '', text));
    }
    i=end;
  }
  for (const ch of target.childNodes) frag.append(ch.cloneNode(true));
  if (ea < a.length) frag.append(document.createTextNode(a.slice(ea).join('')));
  return frag;
}

function diffText(target, before, after, base) {
  before = before || '';
  after = after || '';
  if (before === after || !before || !after) {
    if (base !== 'old' || !after) { target.textContent = after; return; }
    if (!before) { target.append(element('ins', '', after)); return; }
  }
  const key = `${base}\u0000${before}\u0000${after}`;
  let cached = diffCache.get(key);
  if (!cached) {
    cached = buildDiffFragment(before, after, base);
    diffCachePut(key, cached);
  }
  target.append(cached.cloneNode(true));
}

function columnText(part,scene,e,base) {
  if (base==='a'||base==='b') {
    const version=blindBase(e,base);
    part.textContent=(version==='old'?e.before:e.after)??'（缺失）';
    if (choicesFor(scene.id)[e.key]===version) part.classList.add('chosen');
    return;
  }
  const chosen = finalText(scene,e);
  const old = base === 'head' || base === 'commit' ? e.head : e.before;
  const next = base === 'head' || base === 'commit' ? e.commitText : columns().indexOf('adopted') >= 0 ? chosen : e.after;
  if (base === 'jp') { part.lang='ja'; part.textContent=e.japanese || '—'; return; }
  if (base === 'human') { part.replaceChildren(e.human || '—'); return; }
  if (base === 'result') {
    const choice = choicesFor(scene.id)[e.key];
    if (e.changed && !choice) {
      part.append(element('span', 'missing-text', '（待审）'));
      return;
    }
    if (isCustomChoice(choice)) part.append(element('span', 'result-tag custom-tag', '手改'));
    else if (choice === 'new') part.append(element('span', 'result-tag adopt-tag', '采用'));
    else if (choice === 'old') part.append(element('span', 'result-tag keep-tag', '保留'));
    if (chosen === null) { part.append(element('span', 'missing-text', '（删除）')); return; }
    if (chosen !== e.before) diffText(part, e.before, chosen, 'new');
    else part.append(document.createTextNode(chosen));
    return;
  }
  if (base === 'final') { part.textContent=chosen || ''; return; }
  if (base === 'adopted' && !columns().includes('old')) { part.textContent=chosen === null ? '（删除）' : chosen; return; }
  const side = base === 'old' || base === 'head' ? 'old' : 'new';
  const value = side === 'old' ? old : next;
  if (value == null) { part.append(element('span','missing-text',side === 'old' ? '（新增）' : '（删除）')); return; }
  if (old === next || (side === 'old' && value === e.before && next === e.before)) { part.textContent = value; return; }
  if (old === e.before && next === e.after && e.diff) appendDiff(part,value,e.diff,side);
  else diffText(part,old,next,side);
}

function canBatch(scene, e, force = false) {
  if (state.reviewMode==='blind') return false;
  if (state.deferred[e.key] || state.locks[e.key] || state.finished[scene.id]) return false;
  if (review.pr && (e.proposal?.status!=='PR 修改'||e.constraints.some(c=>c.severity==='hard'&&c.after!=null))) return false;
  if (force) return true;
  return !choicesFor(scene.id)[e.key] && !state.flags[e.key] && !openNotes(e.key).length &&
    state.drafts[`${e.key}:new`] === undefined && state.drafts[`${e.key}:old`] === undefined &&
    !['compare','cold','read'].some(mode=>(state.checks[e.key] || {})[mode]);
}

function batch(scene, entries, base, force = false) {
  const ids=entries.filter(e=>e.initialChange && canBatch(scene,e,force)).map(e=>e.key);
  if (ids.length) setChoices(scene,ids,base);
  else notify('本范围的译文均已处理或受保护');
}

function drawHeadings() {
  const names = columns();
  const heading = document.querySelector('.column-headings');
  heading.hidden = names.length === 1;
  heading.replaceChildren();
  for (const name of names) {
    const label = state.reviewMode === 'delivery' && preview?.sourceScenes && name === 'head'
      ? (deliverySide === 'source' ? 'PR HEAD' : `${review.pr.baseRefName} HEAD`)
      : columnNames[name];
    const col = element('div','',label);
    col.dataset.col = name;
    if (name === 'jp' && names.length > 1) {
      col.append(button('收起', () => {
        prefs.showJp = false;
        $('show-jp').checked = false;
        saveState();
        refreshEntries();
        notify('已折叠日文原文栏，可在「排版」中重新开启');
      }));
    }
    if (name === 'human' && state.reviewMode !== 'human' && names.length > 1) {
      col.append(button('收起', () => {
        prefs.showHuman = false;
        $('show-human').checked = false;
        saveState();
        refreshEntries();
        notify('已折叠真人参考栏，可在「排版」中重新开启');
      }));
    }
    if (state.reviewMode === 'compare' && (name === 'new' || name === 'adopted')) {
      col.append(button(name === 'new' ? '看采用稿' : '看工作稿', () => {
        state.right = name === 'new' ? 'adopted' : 'new';
        saveState(); refreshEntries();
      }));
    }
    if (state.reviewMode === 'delivery' && preview?.sourceScenes && name === 'commit') {
      col.append(button(deliverySide === 'source' ? `看 ${review.pr.baseRefName} 提交稿` : '看 PR 提交稿', () => {
        deliverySide = deliverySide === 'source' ? 'local' : 'source';
        refreshEntries();
      }));
    }
    heading.append(col);
  }
  const proposalOption = $('view').querySelector('option[value="proposal"]');
  if (proposalOption) {
    const count = 3 + Number(prefs.showJp !== false) + Number(Boolean(prefs.showHuman));
    proposalOption.textContent = `PR ${'零一二三四五'[count]}稿对照`;
  }
  $('view').value = state.reviewMode;
  $('next-pending').disabled = state.reviewMode === 'delivery';
  document.body.dataset.reviewMode = state.reviewMode;
  panel.dataset.cols = names.length;
  const scene = sceneById.get(state.activeScene);
  const numbering = $('numbering');
  const indexed = scene.entries.some(entry => entry.globalLine != null);
  numbering.options[0].disabled = !indexed;
  numbering.value = prefs.numbering === 'global' && !indexed ? 'local' : prefs.numbering;
  numbering.hidden = state.reviewMode === 'game';
  panel.dataset.numbering = numbering.value;
}

function deliveryEntries(scene) {
  const side = preview?.sourceScenes ? deliverySide : prTarget();
  const map = preview?.sourceScenes ? (side === 'source' ? preview.sourceScenes : preview.scenes) : preview?.scenes;
  const rows = map && map[scene.id];
  if (!rows) return scene.entries.filter(e=>targetHead(e, side) != null).map(e=>Object.assign({},e,{head:targetHead(e, side),commitText:targetHead(e, side)}));
  const source = new Map(scene.entries.map(e=>[e.key,e]));
  const out = rows.map(([key,cn,line]) => {
    const entry=Object.assign({key,head:null,constraints:[],japanese:''},source.get(key),{line,commitText:cn});
    entry.head=targetHead(entry, side);
    return entry;
  });
  const kept = new Set(rows.map(row=>row[0]));
  for (const e of scene.entries) if (targetHead(e, side) != null && !kept.has(e.key)) out.push(Object.assign({},e,{head:targetHead(e, side),commitText:null}));
  return out;
}

function showDelivery() {
  if (offline) return;
  const serial = ++previewRequest;
  notify('正在按 HEAD 计算提交稿…');
  post('preview',{choices:state.choices,previous:state.applied,target:prTarget()}).then(data => {
    if (serial !== previewRequest) return;
    preview=data;
    deliverySide = data.sourceScenes ? (Object.keys(data.scenes).length ? 'local' : 'source') : prTarget();
    state.reviewMode='delivery';
    state.diffOnly=false; state.constraintFilter='all'; state.activeBlock=null;
    state.query=$('search').value='';state.category=state.stage='all';
    const selected = Object.keys(state.choices);
    if (!selected.includes(state.activeScene) && selected.length) state.activeScene=selected[0];
    closeInspector(); applyFilters();
    $('scene-title').scrollIntoView({block:'start'});
    const label = data.sourceScenes
      ? `同步预览 · ${review.pr.baseRefName} ${data.head.slice(0,9)} / PR ${data.prHead.slice(0,9)}`
      : `提交预览 · ${data.head.slice(0,9)} · ${selected.length} 场`;
    notify(label);
  }).catch(error=>{
    $('view').value=state.reviewMode;
    if (error.stale) refreshReview(error.message);
    else notify(error.message,true);
  });
}

function setView(mode) {
  if (mode === 'delivery') {showDelivery();return;}
  previewRequest++;
  state.reviewMode=mode;
  if (mode === 'game') closeInspector();
  state.diffOnly=false;
  showPanel('toggle-guide',mode === 'voice');
  rerender();
}

function finishScene() {
  const sid=state.activeScene;
  if (busy || offline) return;
  saveProject(true);
  setBusy(true);
  document.querySelector('main').inert=true;
  const before=state.applied;
  syncChain.then(requireSync).then(()=>post('finish',{revision:state.syncRevision,previous:before,choices:state.choices,scene:sid})).then(result=>{
    state.syncRevision=result.revision;
    state.applied=result.choices;
    const at=new Date().toISOString();
    state.finished[sid]=at;
    state.past.push({disk:true,scene:sid,finishedAt:at,label:`${sid} 保留原稿结案`,before,after:result.choices});
    state.future=[];
    notify(`${sid} 已恢复现有稿并结案，可撤销`);
    applyFilters();
  }).catch(error=>notify(error.message,true)).then(()=>{
    setBusy(false);document.querySelector('main').inert=false;saveState();saveProject(true);updateProgress();
  });
}

function bindDelivery() {
  if (state.reviewMode === 'delivery') state.reviewMode = review.pr ? 'proposal' : 'compare';
  if (review.startFull || !review.scenes.some(s=>s.changeCount)) state.full=true;
  $('workspace-mode').value=state.full ? 'full' : 'changes';
  $('workspace-mode').onchange=e=>{ state.full=e.target.value==='full'; clearFilters(); };
  $('view').querySelector('[value="delivery"]').disabled=offline;
  $('view').onchange=e=>setView(e.target.value);
  $('preview-commit').onclick=showDelivery;
  $('preview-commit').disabled=offline;
  $('finish').onclick=finishScene;
  $('override').onchange=()=>refreshEntries();
  $('override').checked=false;
  $('finished-list').onclick=()=>{state.full=true;$('workspace-mode').value='full';clearFilters();};
}

function setPreview(value) {
  preview = value;
}

function setPreviewRequest(value) {
  previewRequest = value;
}

export {
  batch,
  bindDelivery,
  canBatch,
  columnNames,
  columnText,
  columns,
  deliveryEntries,
  diffText,
  drawHeadings,
  preview,
  previewRequest,
  setPreview,
  setPreviewRequest,
  setView,
  viewColumns,
};
