const viewColumns = {
  compare: ['old','new'], original: ['jp','adopted'], triple: ['jp','old','adopted'], human: ['jp','human','adopted'],
  blind:['a','b'], focus:['final'], game: ['final'], final: ['final'], cold: ['final'], read: ['final'], voice: ['jp','adopted'], delivery: ['head','commit']
};
const columnNames = { a:'译文 A', b:'译文 B', human:'真人参考', old:'现有译稿', new:'工作稿', adopted:'当前采用稿', jp:'日文原文', head:'当前 HEAD', commit:'实际提交稿' };
let preview = null, previewRequest = 0;

function columns() {
  if (state.reviewMode === 'compare' && state.right === 'adopted') return ['old','adopted'];
  return viewColumns[state.reviewMode] || viewColumns.compare;
}

function diffText(target, before, after, base) {
  const a = Array.from(before || ''), b = Array.from(after || '');
  if (before === after) { target.textContent = before; return; }
  const values = base === 'old' ? a : b;
  const same = new Set();
  if (a.length * b.length < 500000) {
    const table = Array.from({length:a.length+1}, () => new Uint32Array(b.length+1));
    for (let i=a.length-1;i>=0;i--) for (let j=b.length-1;j>=0;j--) {
      table[i][j] = a[i] === b[j] ? table[i+1][j+1]+1 : Math.max(table[i+1][j],table[i][j+1]);
    }
    let i=0,j=0;
    while (i<a.length && j<b.length) {
      if (a[i] === b[j]) { same.add(base === 'old' ? i : j); i++; j++; }
      else if (table[i+1][j] >= table[i][j+1]) i++;
      else j++;
    }
  }
  for (let i=0;i<values.length;) {
    let end=i+1;
    while (end<values.length && same.has(i) === same.has(end)) end++;
    const text = values.slice(i,end).join('');
    target.append(same.has(i) ? text : element(base === 'old' ? 'del' : 'ins','',text));
    i=end;
  }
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
  if (base === 'final') { part.textContent=chosen || ''; return; }
  if (base === 'adopted' && !columns().includes('old')) { part.textContent=chosen === null ? '（删除）' : chosen; return; }
  const side = base === 'old' || base === 'head' ? 'old' : 'new';
  const value = side === 'old' ? old : next;
  if (value == null) { part.append(element('span','missing-text',side === 'old' ? '（新增）' : '（删除）')); return; }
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
    const col = element('div','',columnNames[name]);
    if (state.reviewMode === 'compare' && name !== 'old') {
      col.append(button(name === 'new' ? '看采用稿' : '看工作稿', () => {
        state.right = name === 'new' ? 'adopted' : 'new';
        saveState(); refreshEntries();
      }));
    }
    heading.append(col);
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
  const rows = preview && preview.scenes[scene.id];
  if (!rows) return scene.entries.filter(e=>targetHead(e) != null).map(e=>Object.assign({},e,{commitText:targetHead(e)}));
  const source = new Map(scene.entries.map(e=>[e.key,e]));
  const out = rows.map(([key,cn,line]) => {
    const entry=Object.assign({key,head:null,constraints:[],japanese:''},source.get(key),{line,commitText:cn});
    entry.head=targetHead(entry);
    return entry;
  });
  const kept = new Set(rows.map(row=>row[0]));
  for (const e of scene.entries) if (targetHead(e) != null && !kept.has(e.key)) out.push(Object.assign({},e,{head:targetHead(e),commitText:null}));
  return out;
}

function showDelivery() {
  if (offline) return;
  const serial = ++previewRequest;
  notify('正在按 HEAD 计算提交稿…');
  post('preview',{choices:state.choices,previous:state.applied,target:prTarget()}).then(data => {
    if (serial !== previewRequest) return;
    preview=data;
    state.reviewMode='delivery';
    state.diffOnly=false; state.constraintFilter='all'; state.activeBlock=null;
    state.query=$('search').value='';state.category=state.stage='all';
    const selected = Object.keys(state.choices);
    if (!selected.includes(state.activeScene) && selected.length) state.activeScene=selected[0];
    closeInspector(); applyFilters();
    $('scene-title').scrollIntoView({block:'start'});
    notify(`提交预览 · ${data.head.slice(0,9)} · ${selected.length} 场`);
  }).catch(error=>{ $('view').value=state.reviewMode; notify(error.message,true); });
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
  busy=true;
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
    busy=false;document.querySelector('main').inert=false;saveState();saveProject(true);updateProgress();
  });
}

function bindDelivery() {
  if (state.reviewMode === 'delivery') state.reviewMode='compare';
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
