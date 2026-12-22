import { blindBase } from './blind.js';
import { chainContinuousActive, updateChainActiveScene } from './chains.js';
import { columnNames, columnText, columns, preview } from './delivery.js';
import { lineAddress } from './guidance.js';
import { closeInspector, inspect } from './inspector.js';
import { bookGroups, desk, openDesk, renderDesk } from './notebook.js';
import { setNoteSelection } from './proof.js';
import { renderPasses, showVoices } from './quality.js';
import { deferEntry, pending, readingTargets } from './reading.js';
import { setSyncFailure, setSyncPending, syncPending } from './recovery.js';
import { $, activeIssue, applyFilters, baseLabel, busy, button, change, choicesFor, contains, element, entriesNode, entryNodes, isCustomChoice, isResolvedIssue, library, notify, offline, panel, patch, refreshEntries, rerender, review, saveState, sceneById, setChoices, showPanel, state, storageKey, travel } from './review.js';
import { gsSyncSelects } from './select.js';
import { VirtualList } from './vlist.js';

const defaults = { numbering: 'global', size: 18, leading: 1.9, spacing: 10, width: 1360, face: '系统黑体', highlight: '柔和', theme: '浅色', auto: false, showJp: true, showHuman: false, columns: 34, lines: 4, gameFont: 'MiSans', gameSize: 20, gameWidth: 704, gameHeight: 100, gameLeading: 24, address: '', revealName: '遮蔽' };

let prefs = Object.assign({}, defaults);

let syncTimer, syncChain = Promise.resolve(), syncReady = false;

let historyIndex = -1;

const locations = [];

let selectedKey = '', inspectTab = '', pinned = false;

const qaCache = new Map();

const originalCards = new Map();

function dynamicAddresses() {
  return Array.isArray(review.addresses) ? review.addresses.filter(value => typeof value === 'string' && value) : [];
}

function dynamicAddress() {
  return prefs.address || dynamicAddresses()[0] || '';
}

function nameSeparator() {
  return review.textPipeline && review.textPipeline.two_part_separator || '／';
}

function post(route, payload) {
  return fetch(`/api/${route}`, { method: 'POST', headers: { 'Content-Type': 'application/json' }, body: JSON.stringify(Object.assign({ reviewId: review.reviewId }, payload)) })
    .then(response => response.json().then(data => {
      if (!response.ok) {
        const error = new Error(data.error || '本机服务异常');
        error.stale = Boolean(data.stale);
        throw error;
      }
      return data;
    }));
}

function saveProject(now = false) {
  if (offline || !syncReady || busy) return syncChain;
  clearTimeout(syncTimer);
  const pending=setSyncPending(syncPending + 1);
  if (!now) {
    syncTimer = setTimeout(() => saveProject(true), 400);
    return syncChain;
  }
  syncChain = syncChain.then(() => {
    const copy = Object.assign({}, state);
    for (const k of bookGroups.concat(['revision', 'reviewId', 'syncRevision', 'bookError'])) delete copy[k];
    return post('session', { state: copy, preferences: prefs, revision: state.syncRevision });
  }).then(data => {
    state.syncRevision = data.revision;
    setSyncFailure('');
    if (pending===syncPending) setSyncPending(0);
    $('sync').textContent = '进度已保存';
    try { localStorage.setItem(storageKey, JSON.stringify(state)); } catch (error) { $('sync').textContent = '进度已存本机'; }
  }).catch(error => { setSyncFailure(error.message); $('sync').textContent = `同步失败，回写前请重试：${error.message}`; });
  return syncChain;
}

function setting(label, name, values, run) {
  const wrap = element('div', 'setting');
  const select = element('select');
  select.id = `pref-${name}`;
  const title = element('label', '', label);
  title.htmlFor = select.id;
  for (const value of values) select.append(new Option(value, value));
  select.value = prefs[name];
  select.onchange = () => {
    const next = typeof defaults[name] === 'number' ? Number(select.value) : select.value;
    if (name === 'theme') { setTheme(next); return; }
    prefs[name] = next;
    run();
    saveState();
  };
  wrap.append(title, select);
  return wrap;
}

function widthSetting() {
  const wrap = element('div', 'setting width-setting');
  const title = element('label', '', '栏区宽度');
  title.htmlFor = 'pref-width';
  const controls = element('div', 'width-controls');
  const slider = element('input');
  slider.id = 'pref-width';
  slider.type = 'range';
  slider.min = 480;
  slider.max = 2560;
  slider.step = 20;
  slider.value = prefs.width;
  const number = element('input');
  number.type = 'number';
  number.min = slider.min;
  number.step = slider.step;
  number.value = prefs.width;
  number.setAttribute('aria-label', '栏区宽度（像素）');
  const update = value => {
    const parsed = Number(value);
    if (!Number.isFinite(parsed)) return;
    prefs.width = Math.max(Number(slider.min), Math.round(parsed));
    slider.value = Math.min(Number(slider.max), prefs.width);
    number.value = prefs.width;
    applyTypography();
  };
  slider.oninput = () => update(slider.value);
  slider.onchange = saveState;
  number.onchange = () => { update(number.value); saveState(); };
  controls.append(slider, number, element('span', '', 'px'));
  wrap.append(title, controls);
  return wrap;
}

function applyTypography() {
  const root = document.documentElement;
  for (const name of ['size', 'spacing', 'width']) root.style.setProperty(`--${name}`, `${prefs[name]}px`);
  root.style.setProperty('--leading', prefs.leading);
  root.style.setProperty('--face', prefs.face === '宋体' ? '"Songti SC", SimSun, serif' : 'inherit');
  root.dataset.highlight = prefs.highlight;
}

function applyTheme() {
  const dark = prefs.theme === '深色' || prefs.theme === '跟随系统' && window.matchMedia('(prefers-color-scheme: dark)').matches;
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  const toggle = $('theme-toggle');
  if (toggle) {
    toggle.setAttribute('aria-pressed', String(dark));
    toggle.title = dark ? '切换浅色模式' : '切换黑夜模式';
  }
}

let themeTransition = null;

function setTheme(theme) {
  if (theme === prefs.theme) return;
  prefs.theme = theme;
  const apply = () => {
    applyTheme();
    const select = $('pref-theme');
    if (select) { select.value = prefs.theme; gsSyncSelects(); }
    saveState();
  };
  const reduced = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  if (reduced || typeof document.startViewTransition !== 'function') {
    apply();
    return;
  }
  if (themeTransition) themeTransition.skipTransition();
  document.documentElement.classList.add("vt-busy");
  themeTransition = document.startViewTransition(apply);
  themeTransition.finished.catch(() => {}).finally(() => {
    themeTransition = null;
    document.documentElement.classList.remove("vt-busy");
  });
}

function setZen(on) {
  document.body.classList.toggle('zen', on);
  $('zen').setAttribute('aria-pressed', String(on));
  if (on) closeInspector();
}

function bindWorkspace() {
  prefs = Object.assign({}, defaults, review.preferences, state.preferences);
  if (!['浅色', '深色', '跟随系统'].includes(prefs.theme)) prefs.theme = defaults.theme;
  const addresses = dynamicAddresses();
  if (!addresses.includes(prefs.address)) prefs.address = addresses[0] || '';
  state.preferences = prefs;
  applyTheme();
  applyTypography();
  $('numbering').onchange = event => {
    prefs.numbering = event.target.value;
    rerender();
    $('numbering').focus({preventScroll:true});
  };
  const measureHead = () => document.documentElement.style.setProperty('--manuscript-head', `${$('manuscript-head').offsetHeight}px`);
  new ResizeObserver(measureHead).observe($('manuscript-head'));
  const toolbarEl = document.querySelector('.toolbar');
  const measureToolbar = () => {
    const root = document.documentElement;
    root.style.removeProperty('--header');
    const declared = parseFloat(getComputedStyle(root).getPropertyValue('--header')) || 0;
    const actual = toolbarEl.offsetHeight;
    if (!document.body.classList.contains('zen') && Math.abs(actual - declared) > 1) {
      root.style.setProperty('--header', `${actual}px`);
    }
  };
  new ResizeObserver(measureToolbar).observe(toolbarEl);
  document.getElementById('zen').addEventListener('click', () => requestAnimationFrame(measureToolbar));
  for (const spec of [['字号', 'size', [16,17,18,19,20,22,24]], ['行高', 'leading', [1.55,1.75,1.9,2.1,2.3]], ['段距', 'spacing', [4,8,10,14,18,24]]]) {
    $('type-controls').append(setting(...spec, applyTypography));
  }
  $('type-controls').append(widthSetting());
  for (const spec of [['正文', 'face', ['系统黑体', '宋体'], applyTypography], ['差异', 'highlight', ['完整','柔和','关闭'], applyTypography], ['主题', 'theme', ['浅色','深色','跟随系统'], applyTheme]]) {
    $('type-controls').append(setting(...spec));
  }
  $('theme-toggle').onclick = () => {
    setTheme(document.documentElement.dataset.theme === 'dark' ? '浅色' : '深色');
    saveState();
  };
  window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
    if (prefs.theme === '跟随系统') applyTheme();
  });
  if (addresses.length) $('type-controls').append(setting('动态称呼','address',addresses,refreshEntries));
  $('auto-next').checked = prefs.auto;
  $('auto-next').onchange = e => { prefs.auto = e.target.checked; saveState(); };
  $('show-jp').checked = prefs.showJp !== false;
  $('show-jp').onchange = e => { prefs.showJp = e.target.checked; saveState(); refreshEntries(); };
  $('show-human').checked = Boolean(prefs.showHuman);
  $('show-human').onchange = e => { prefs.showHuman = e.target.checked; saveState(); refreshEntries(); };
  $('preferences').onclick = () => {
    setZen(false);
    showPanel('preferences', $('settings').hidden);
    if (!$('settings').hidden) window.scrollTo(0,0);
  };
  $('zen').onclick = () => setZen(!document.body.classList.contains('zen'));
  $('exit-zen').onclick = () => setZen(false);
  $('close-inspector').onclick = closeInspector;
  $('pin').onclick = () => { pinned = !pinned; $('pin').setAttribute('aria-pressed', String(pinned)); };
  $('back').onclick = () => navigate(-1);
  $('forward').onclick = () => navigate(1);
  $('passes').onclick = () => { showPanel('passes', $('pass-panel').hidden); renderPasses(); window.scrollTo(0,0); };
  $('voices').onclick = () => { showPanel('voices', $('voices-panel').hidden); showVoices(); window.scrollTo(0,0); };
  window.addEventListener('blur', () => document.body.classList.remove('plain'));
  document.addEventListener('keyup', e => { if (e.key.toLowerCase() === 'h') document.body.classList.remove('plain'); });
  document.addEventListener('visibilitychange', () => { if (document.hidden) saveProject(true); });
  let timer;
  window.addEventListener('scroll', () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      if (!syncReady || panel.hidden || desk) return;
      const edge = $('manuscript-head').getBoundingClientRect().bottom;
      const row = [...entriesNode.querySelectorAll('.entry')].find(el => el.getBoundingClientRect().bottom > edge);
      if (row) {
        state.anchor = { key: row.dataset.key, top: row.getBoundingClientRect().top };
        saveProject();
      }
    }, 200);
  }, { passive: true });
  document.addEventListener('mouseup', event => {
    if (event.detail > 1 || !event.target.closest('#entries, .source-line, .jp')) return;
    const selected = String(window.getSelection()).trim();
    if (!selected || selected.length > 100) return;
    const token = event.target.closest('[data-key]');
    if (state.reviewMode==='delivery') return;
    const key=token ? token.dataset.key : selectedKey;
    setNoteSelection({key,text:selected});
    inspect(key,'lookup',selected);
  });
}

function position() {
  const value = { key: selectedKey, y: window.scrollY, tab: inspectTab, desk, q: $('desk-search').value, filter: $('desk-filter').value, offset: $('desk-list').scrollTop };
  for (const name of ['full','right','category','stage','activeScene','query','diffOnly','activeBlock','reviewMode','constraintFilter','routeLine','routeContinuous']) value[name] = state[name];
  return value;
}

function remember() {
  if (historyIndex < 0) historyIndex = 0;
  locations.splice(historyIndex, locations.length, position());
  historyIndex++;
  $('back').disabled = false;
  $('forward').disabled = true;
}

function navigate(direction) {
  const to = locations[historyIndex + direction];
  if (!to || historyIndex < 0) return;
  locations[historyIndex] = position();
  historyIndex += direction;
  for (const name of ['full','right','category','stage','activeScene','query','diffOnly','activeBlock','reviewMode','constraintFilter','routeLine','routeContinuous']) state[name] = to[name];
  if (state.reviewMode === 'delivery' && !preview) state.reviewMode = review.pr ? 'proposal' : 'compare';
  $('workspace-mode').value=state.full?'full':'changes';
  $('search').value = state.query;
  closeInspector();
  openDesk('');
  applyFilters();
  if (state.reviewMode !== 'delivery') {
    if (VirtualList.isActive() && !entryNodes.has(to.key)) VirtualList.ensureKeyMounted(to.key, "center");
    if (entryNodes.has(to.key)) {
      selectKey(to.key);
      if (to.tab) inspect(to.key, to.tab);
    }
  }
  if (to.desk) {
    openDesk(to.desk);
    $('desk-search').value = to.q;
    $('desk-filter').value = to.filter;
    renderDesk();
    $('desk-list').scrollTop = to.offset;
  }
  window.scrollTo(0, to.y);
  $('back').disabled = historyIndex === 0;
  $('forward').disabled = historyIndex === locations.length - 1;
}

function selectKey(key, scroll = false) {
  const prevKey = selectedKey;
  if (VirtualList.isActive() && (scroll || state.reviewMode === 'focus')) {
    const mounted = entryNodes.get(key);
    const mh = $('manuscript-head');
    const topEdge = mh ? mh.getBoundingClientRect().bottom + 6 : 70;
    if (!mounted || mounted.getBoundingClientRect().top < topEdge || mounted.getBoundingClientRect().bottom > window.innerHeight - 60) {
      VirtualList.ensureKeyMounted(key, 'nearest');
    }
  }
  selectedKey = state.cursor = key;
  const node = entryNodes.get(key);
  if (!node) { saveProject(); return; }
  const previous = prevKey ? entryNodes.get(prevKey) : null;
  if (previous) previous.classList.remove('current');
  if (chainContinuousActive()) {
    const owner = library.entries.get(key)?.scene;
    if (owner && owner.id !== state.activeScene) updateChainActiveScene(owner.id);
  }
  node.classList.add('current');
  for (const label of node.querySelectorAll('.line-number')) {
    label.classList.toggle('active-line',label.dataset.keys.split(' ').includes(key));
  }
  for (const part of node.querySelectorAll('.part')) part.classList.toggle('active-part',part.dataset.key===key);
  if (scroll) {
    node.focus({ preventScroll: true });
    node.scrollIntoView({ block: 'nearest' });
  }
  saveProject();
}

function keys(event) {
  if (event.isComposing || event.keyCode === 229 || busy) return;
  const k = event.key.toLowerCase();
  if (k === 'escape') {
    if (desk) openDesk('');
    else if (inspectTab) closeInspector();
    else setZen(false);
    return;
  }
  if (contains(['INPUT','TEXTAREA','SELECT'],event.target.tagName)) return;
  if (event.altKey) {
    if (k === 'arrowleft' || k === 'arrowright') { event.preventDefault(); navigate(k === 'arrowleft' ? -1 : 1); }
    return;
  }
  if (event.ctrlKey || event.metaKey) {
    if (k === 'z' || k === 'y') { event.preventDefault(); travel(event.shiftKey || k === 'y'); }
    return;
  }
  if (panel.hidden || desk || state.reviewMode==='delivery' || k.length !== 1 || !'hznjkofpectrd'.includes(k)) return;
  event.preventDefault();
  if (k === 'h') { document.body.classList.add('plain'); return; }
  if (k === 'z') { $('zen').click(); return; }
  if (state.reviewMode === 'game' && (k === 'j' || k === 'k')) {
    const step = $(k === 'j' ? 'game-next' : 'game-prev');
    if (step) step.click();
    return;
  }
  if (k === 'n') { pending(event.shiftKey ? -1 : 1); return; }
  const all = VirtualList.isActive() ? VirtualList.keyOrder() : [...entryNodes.keys()].filter(k=>readingTargets.has(k));
  const ownerOf = key => library.entries.get(key)?.scene || sceneById.get(state.activeScene);
  if (k === 'j' || k === 'k') {
    const at = all.indexOf(selectedKey);
    const next = all[at === -1 ? 0 : at + (k === 'j' ? 1 : -1)];
    if (next) {
      selectKey(next, true);
      if (state.reviewMode==='focus') inspect(next,'source');
      else if (pinned && inspectTab) inspect(next, inspectTab);
      else closeInspector();
    }
    return;
  }
  const key = all.indexOf(selectedKey) >= 0 ? selectedKey : all.find(id => library.entries.get(id).entry.changed && !choicesFor(ownerOf(id).id)[id]) || all[0];
  if (!key) return;
  selectKey(key);
  const scene = ownerOf(key);
  if (k==='d') {deferEntry(key);return;}
  if (k === 'f') change(`${key} · 标记`, [patch('flags',key,state.flags[key] ? null : true)]);
  else if (k === 'o' || k === 'p') {
    const entry=library.entries.get(key).entry;
    if (entry.initialChange) setChoices(scene,[key],state.reviewMode==='blind'?blindBase(entry,k==='o'?'a':'b'):k === 'o' ? 'old' : 'new');
    else notify('该句两稿一致，可按 E 补改');
  }
  else if (k === 'r' && inspectTab === 'source') closeInspector();
  else inspect(key, { c:'note', t:'lookup', r:'source', e:'edit' }[k]);
}

function groupEntries(entries) {
  const result = [];
  for (const entry of entries) {
    const last = result[result.length - 1];
    if (entry.line != null && last && last[0].line === entry.line) last.push(entry);
    else result.push([entry]);
  }
  return result;
}

function lineGutter(group) {
  const gutter = element('div','line-gutter');
  const mode = panel.dataset.numbering;
  const values = group.map(entry => {
    if (mode === 'pc' && entry.pc != null) return `pc${entry.pc}`;
    if (mode === 'global' && entry.globalLine != null) return String(entry.globalLine);
    if (mode === 'local' && entry.line != null) return String(entry.line);
    return entry.pc != null ? `pc${entry.pc}` : '—';
  });
  for (const value of new Set(values)) {
    const entries = group.filter((_,index) => values[index] === value);
    const label = element('span','line-number',value);
    if (review.pr && !['cold','blind'].includes(state.reviewMode)) {
      const tags=[...new Set(entries.map(e=>e.proposal?.status).filter(Boolean))];
      if (tags.length) label.append(element('small','pr-status',tags.join('、')));
    }
    label.title = entries.map(lineAddress).join('\n');
    label.dataset.keys = entries.map(entry => entry.key).join(' ');
    label.classList.toggle('active-line',entries.some(entry => entry.key === selectedKey));
    if (entries.some(entry => entry.constraints.some(card => card.kind === 'focus' || (state.reviewMode === 'voice' && card.kind === 'voice')))) label.classList.add('focus-line');
    gutter.append(label);
  }
  return gutter;
}

function paragraph(scene, group) {
  const row = element('article','entry');
  row.tabIndex = -1;
  row.dataset.key = group[0].key;
  if (panel.dataset.numbering !== 'off') row.append(lineGutter(group));
  const reading = columns().length===1;
  const pair = element('div','pair');
  const selected = choicesFor(scene.id);
  const scoped=group.filter(e=>readingTargets.has(e.key));
  const hasPending = group.some(e => e.changed && !selected[e.key]);
  const hasChosen = group.some(e => Boolean(selected[e.key]));
  if (state.reviewMode !== 'delivery') {
    if (hasPending) row.dataset.reviewState = 'pending';
    else if (hasChosen) row.dataset.reviewState = 'done';
  }
  const target = () => scoped.find(e => e.key === selectedKey) || scoped.find(e => e.changed && !selected[e.key]) || scoped[0] || group[0];
  for (const base of columns()) {
    const side = element('div',reading ? 'reading' : `side ${base===columns()[0]?'old':'new'} col-${base}`);
    const text = element('p','translation');
    for (const entry of group) {
      const part = element('span','part');
      part.dataset.key = entry.key;
      if (!readingTargets.has(entry.key)) part.classList.add('context-only');
      if (state.reviewMode !== 'delivery' && group.length > 1 && hasPending && hasChosen) {
        if (entry.changed && !selected[entry.key]) part.dataset.partState = 'pending';
        else if (selected[entry.key]) part.dataset.partState = 'done';
      }
      if (entry.slot) text.append(element('span','slot', dynamicAddress()));
      columnText(part,scene,entry,base);
      if (selected[entry.key] === base || (base==='adopted' || base==='result') && selected[entry.key]) part.classList.add('chosen');
      if (entry.key === selectedKey) part.classList.add('active-part');
      if (state.reviewMode==='delivery') { text.append(part); entryNodes.set(entry.key,row); continue; }
      let clickTimer;
      part.ondblclick = event => {
        clearTimeout(clickTimer);
        event.preventDefault();
        window.getSelection().removeAllRanges();
        inspect(entry.key,'edit',base);
      };
      part.onclick = event => {
        if (event.detail > 1 || !window.getSelection().isCollapsed) return;
        selectKey(entry.key);
        const open = () => {
          if (part.isConnected && selectedKey === entry.key) inspect(entry.key, pinned && inspectTab ? inspectTab : 'source');
        };
        if (event.detail && !inspectTab) clickTimer = setTimeout(open,220);
        else open();
      };
      text.append(part);
      entryNodes.set(entry.key,row);
    }
    if (!reading) side.append(element('span', 'version-label', columnNames[base]));
    side.append(text);
    if ((state.reviewMode==='compare' && ['old','new','adopted'].includes(base) || state.reviewMode==='proposal' && ['old','new'].includes(base)) && scoped.some(e=>e.initialChange)) {
      const choice=base==='old'?'old':'new';
      const keys=group.filter(e=>e.initialChange).map(e=>e.key);
      const pick=button('',()=>{
        const entry=target();
        selectKey(entry.key);
        setChoices(scene,keys,choice);
      },'check');
      pick.className='pick-button';
      pick.setAttribute('aria-label',`采用${baseLabel(choice)} · ${group[0].key}${keys.length>1?` 等 ${keys.length} 条`:''}`);
      pick.setAttribute('aria-pressed',String(group.every(e=>!e.initialChange || selected[e.key]===choice)));
      if (!(base==='adopted' && group.some(e=>selected[e.key] && selected[e.key]!=='new'))) side.append(pick);
    }
    pair.append(side);
  }
  if (state.reviewMode==='delivery' || !scoped.length) { row.append(pair); return row; }
  const more = button('',() => inspect(target().key, 'source'),'more-icon');
  more.className = 'line-toggle';
  more.setAttribute('aria-label',`审校 ${row.dataset.key}`);
  const flagged = group.find(e => state.flags[e.key] || state.notes[e.key] || isCustomChoice(selected[e.key]) || e.constraints.some(c => activeIssue(e,c) && !isResolvedIssue(c)));
  if (flagged) {
    more.classList.add('marked');
    more.append(element('span','marker',state.flags[flagged.key] ? '旗' : state.notes[flagged.key] ? '注' : isCustomChoice(selected[flagged.key]) ? '改' : '!'));
  }
  pair.append(more);
  row.append(pair);
  return row;
}

function setInspectTab(value) {
  inspectTab = value;
}

function setSelectedKey(value) {
  selectedKey = value;
}

function setSyncReady(value) {
  syncReady = value;
}

export {
  bindWorkspace,
  dynamicAddress,
  dynamicAddresses,
  groupEntries,
  inspectTab,
  keys,
  nameSeparator,
  originalCards,
  paragraph,
  pinned,
  post,
  prefs,
  qaCache,
  remember,
  saveProject,
  selectKey,
  selectedKey,
  setInspectTab,
  setSelectedKey,
  setSyncReady,
  setZen,
  setting,
  syncChain,
  syncTimer,
};
