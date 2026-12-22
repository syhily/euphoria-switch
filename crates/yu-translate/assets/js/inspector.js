import { blindInspector } from './blind.js';
import { batch, columnText } from './delivery.js';
import { fusionEditor } from './fusion.js';
import { guideLabels, guideText, lineAddress, sceneGuides } from './guidance.js';
import { conflictByText, conflictCard, makeMemory, sourceLink } from './notebook.js';
import { makeAnnotation, openNotes, riskDetails, risks, routeOf, sceneStatus } from './proof.js';
import { proposalDetails } from './proposals.js';
import { gamePreview, passControl, preflight, renderPasses } from './quality.js';
import { deferEntry, readingTargets } from './reading.js';
import { indexRelated, relatedTranslations } from './related.js';
import { $, baseLabel, button, change, choiceLabel, choicesFor, contains, element, entryNodes, finalText, isCustomChoice, library, makeCitation, makeConstraintDetails, makeSourceDetails, narrow, notify, offline, patch, review, saveState, setChoices, state } from './review.js';
import { revisionDetails } from './revisions.js';
import { termGuide } from './terms.js';
import { appendLineVoices } from './voices.js';
import { dynamicAddress, groupEntries, inspectTab, nameSeparator, originalCards, post, qaCache, selectKey, selectedKey, setInspectTab, setZen } from './workbench.js';

const corpusIndex = new Map();

const strictTerms = [];

function initializeCorpus() {
  indexRelated();
  const slots = review.slots || {};
  let previous, order=0;
  for (const [key, jp, cn] of review.corpus) {
    if (cn == null) continue;
    const sid = key.split(':')[1];
    const item = { key, sid, jp, cn };
    if (previous && previous.sid === sid) {
      item.prev = previous.key;
      previous.next = key;
    }
    corpusIndex.set(key,item);
    previous = item;
  }
  for (const term of review.terms) {
    if (review.constraints.documents[term.doc].title === '游戏机制与播报') strictTerms.push(term.source);
  }
  for (const scene of review.scenes) {
    for (const group of groupEntries(scene.entries)) {
      for (const entry of group) {
        originalCards.set(entry.key, entry.constraints);
        entry.slot = contains(slots[scene.id] || [], entry.pc);
        entry.initialChange = entry.changed;
        const ref = library.entries.get(entry.key);
        ref.order=order++;
        ref.paragraph = group;
        ref.index = scene.entries.indexOf(entry);
        if (isCustomChoice(choicesFor(scene.id)[entry.key])) checkChoice(entry.key);
      }
    }
    recount(scene);
  }
}

function recount(scene) {
  if (!scene) return;
  const choices = choicesFor(scene.id);
  for (const e of scene.entries) e.changed = e.initialChange || Boolean(choices[e.key]);
  scene.changeCount = scene.entries.filter(e => e.changed).length;
  if (scene.sampleKey) {
    scene.sample = Array.from(currentText(scene.sampleKey) || '').slice(0,52).join('');
    const {lead} = sceneGuides(scene);
    if (!lead || !['key','emotion'].includes(lead.kind)) {
      $(`tab-${scene.id}`).querySelector('.sample').replaceChildren(scene.sample || scene.stage);
    }
  }
}

function currentText(key) {
  const ref = library.entries.get(key);
  return ref ? finalText(ref.scene, ref.entry) : (corpusIndex.get(key) || {}).cn;
}

function speakerOf(key) {
  const item = corpusIndex.get(key);
  const ref = library.entries.get(key);
  const first = ref && ref.paragraph ? ref.paragraph[0].key : key;
  const name = /^([^：“”，。！]{1,16})：/.exec(currentText(first) || '');
  if (name) return name[1].split(nameSeparator()).pop();
  const jp = /^([^「」。，、]{1,10})「/.exec(item ? item.jp : '');
  return jp ? jp[1] : '';
}

function stageOf(key) {
  return review.stages[key.split(':')[1]] || '';
}

function sourceBody(jp) {
  return jp.replace(/^[^「『（]{1,22}[「『（]/u,'').replace(/≪([^／≫]+)／[^≫]*≫/gu,'$1').replace(/[」』）]$/u,'').trim();
}

function recipient(key) {
  const entry=library.entries.get(key)?.entry;
  return (entry?.addresses||[]).map(a=>review.constraints.documents[a.doc]?.recipient).filter(Boolean).join('、');
}

function sameRecipient(a,b){return !!recipient(a) && recipient(a)===recipient(b);}

function contextWeight(a,b) {
  const sameSpeaker=speakerOf(a)&&speakerOf(a)===speakerOf(b);
  const nearby=corpusIndex.get(a),other=corpusIndex.get(b);
  const adjacent=['prev','next'].every(k=>nearby?.[k] && corpusIndex.get(nearby[k])?.jp===corpusIndex.get(other?.[k])?.jp);
  return (sameSpeaker?5:0)+(sameRecipient(a,b)?4:0)+(stageOf(a)===stageOf(b)?2:0)+(routeOf(a)===routeOf(b)?1:0)+(adjacent?8:0);
}

function contextFor(key) {
  const box=element('details','context');
  const ref=library.entries.get(key),item=corpusIndex.get(key);
  box.append(element('summary','','完整上下文'));
  if (ref) {
    const first=library.entries.get(ref.paragraph[0].key).index;
    for (const i of [first-1,first,first+ref.paragraph.length]) {
      const e=ref.scene.entries[i];if (!e) continue;
      const group=library.entries.get(e.key).paragraph;
      box.append(element('p',i===first?'focus-line':'',group.map(x=>(x.slot?dynamicAddress():'')+(currentText(x.key)??'')).join('')));
    }
  } else if (item) for (const id of [item.prev,key,item.next]) if (id) box.append(element('p',id===key?'focus-line':'',currentText(id)));
  return box;
}

function closeInspector() {
  $('inspector').hidden = true;
  setInspectTab('');
  document.body.classList.remove('inspecting');
}

function inspect(key, tab = 'source', arg = '') {
  const ref = library.entries.get(key);
  if (!ref) return;
  if (document.body.classList.contains('zen')) setZen(false);
  const { scene, entry, paragraph } = ref;
  const anchor = entryNodes.get(key);
  const before = anchor && anchor.getBoundingClientRect().top;
  selectKey(key);
  setInspectTab(tab);
  $('inspector').hidden = false;
  document.body.classList.add('inspecting');
  $('cursor').textContent = `${scene.id} · ${lineAddress(entry)}`;
  const body = $('inspect-body');
  body.replaceChildren();
  if (paragraph.length > 1) {
    const fragments = element('div','fragments');
    paragraph.forEach((item, i) => {
      const b = button(`片段 ${i + 1}`, () => inspect(item.key, tab));
      b.setAttribute('aria-pressed', String(item.key === key));
      fragments.append(b);
    });
    body.append(fragments);
  }
  if (state.reviewMode==='blind') {
    blindInspector(body,scene,entry,paragraph);$('inspector').scrollTop=0;return;
  }
  const nav = element('div','inspect-tabs');
  const cold = state.reviewMode === 'cold';
  for (const [id,label] of [['source','审校'],['edit','修改'],['lookup','查词'],['note','批注'],['preview','预览'],['history','版本']]) {
    const b = button(label, () => inspect(key,id));
    b.setAttribute('aria-pressed',String(id === tab));
    nav.append(b);
  }
  body.append(nav);
  if (state.reviewMode==='focus' && tab==='source') {
    const lines=element('div','line-brief');
    for (const base of ['old','new']) {
      const line=element('p');
      line.append(element('strong','',baseLabel(base)+' '));
      for (const part of paragraph) {
        if(part.slot) line.append(dynamicAddress());
        const span=element('span');columnText(span,scene,part,base);line.append(span);
      }
      lines.append(line);
    }
    body.append(lines);
  }
  if (!cold && tab !== 'history') {
    const source = element('div','source-line');
    const jp = element('p','jp',entry.japanese || '无日文参考');
    jp.lang = 'ja';
    source.append(jp);
    if (entry.human) source.append(element('small','','真人参考'),element('p','',entry.human));
    if (tab==='source') termGuide(source,entry);
    body.append(source);
  }
  if (!cold && ['source','edit'].includes(tab)) appendLineVoices(body,scene,entry);
  if (!cold && ['source','edit'].includes(tab)) proposalDetails(body,entry);
  if (!cold && tab==='source') revisionDetails(body,entry,paragraph);
  if (!cold) relatedTranslations(body, entry, tab);
  const choice = choicesFor(scene.id)[key];
  const cn = finalText(scene,entry);
  body.append(element('small','',`${entry.initialChange ? '' : '原未变更 · '}${choiceLabel(choice)}`),element('p','current-cn',cn === null ? '（删除）' : cn));
  if (tab === 'source') {
    const actions = element('div','tool-actions');
    if (entry.initialChange) for (const base of ['old','new']) actions.append(button(`采用${baseLabel(base)}`,() => setChoices(scene,[key],base)));
    actions.append(button(state.flags[key] ? '取消标记' : '标记', () => change(`${key} · 标记`,[patch('flags',key,state.flags[key] ? null : true)]),'flag-icon'));
    actions.append(button(state.deferred[key]?'取消暂缓':'暂缓 D',()=>deferEntry(key)));
    if (choice) actions.append(button('清除选择', () => setChoices(scene,[key],null)));
    actions.append(button(state.locks[key]?'解除锁定':'锁定片段',()=>change('切换锁定',[patch('locks',key,state.locks[key]?null:true)])));
    if (state.finished[scene.id]) actions.append(button('重开本场',()=>{change('重开本场',[patch('finished',scene.id,null)]);}));
    if (paragraph.length>1) {
      for (const base of ['old','new']) actions.append(button(`本段命中项采用${baseLabel(base)}`,()=>batch(scene,paragraph.filter(e=>readingTargets.has(e.key)),base)));
      body.append(element('p','merged',paragraph.map(e=>currentText(e.key)).join('')));
    }
    body.append(actions,passControl(paragraph,'compare','本段已校'),passControl(paragraph,'cold','本段冷读'),passControl(paragraph,'read','本段朗读'));
    for (const item of openNotes(key)) body.append(element('p','marginalia',item.body));
    if (!cold) {
      const guide = sceneGuides(scene).lead;
      if (guide && !entry.constraints.some(card => card.doc === guide.id)) {
        const focus = element('details','line-brief');
        focus.append(element('summary','',`${guideLabels[guide.kind]} · ${guide.title}`),
          element('p','',guideText(guide)),makeCitation(guide));
        body.append(focus);
      }
      body.append(riskDetails(entry));
    }
    const conflict = conflictByText.get(entry.japanese);
    if (conflict && !cold) body.append(conflictCard(conflict));
    const area = element('div','qa-current');
    body.append(area);
    showCards(area,scene,entry);
    body.append(makeSourceDetails(scene, scene.entries.indexOf(entry)));
    if (!cold && entry.japanese) body.append(makeMemory(scene,entry));
  } else if (tab === 'edit') {
    const base = contains(['old','new'],arg) ? arg : isCustomChoice(choice) ? choice.base : choice === 'old' ? 'old' : 'new';
    editor(body,scene,entry,base);
  } else if (tab === 'note') {
    const note = makeAnnotation(scene,entry,arg);
    note.open = true;
    body.append(note);
    note.querySelector('textarea').focus({ preventScroll:true });
  } else if (tab === 'lookup') lookup(body,scene,entry,arg);
  else if (tab === 'history') versions(body,scene,entry);
  else gamePreview(body,paragraph);
  $('inspector').scrollTop = 0;
  if (anchor && !narrow.matches && before > 0 && before < window.innerHeight) window.scrollBy(0,anchor.getBoundingClientRect().top - before);
  if (anchor && narrow.matches) anchor.scrollIntoView({block:'nearest'});
}

function showCards(area,scene,entry) {
  area.replaceChildren();
  const choice=choicesFor(scene.id)[entry.key];
  if (isCustomChoice(choice) && !qaCache.has(JSON.stringify([entry.key,choice.text]))) area.append(element('p','warning','手改稿待校验'));
  const cards = entry.constraints.filter(c => c.kind !== 'voice');
  if (!cards.length || state.reviewMode === 'cold') return;
  const details = makeConstraintDetails(scene,entry,cards);
  details.open = true;
  area.append(details);
}

function checkChoice(key) {
  const ref = library.entries.get(key);
  if (!ref) return;
  const {scene,entry} = ref;
  const choice = choicesFor(scene.id)[key];
  entry.constraints = originalCards.get(key);
  if (!isCustomChoice(choice)) return;
  entry.constraints=originalCards.get(key).filter(c=>c.kind!=='qa' && c.kind!=='term');
  if (offline) return;
  const text = choice.text;
  const id = JSON.stringify([key,text]);
  const apply = data => {
    const selected = choicesFor(scene.id)[key];
    if (!isCustomChoice(selected) || selected.text !== text) return;
    entry.constraints = data.cards.concat(originalCards.get(key).filter(c => c.kind !== 'qa' && c.kind !== 'term'));
    if (selectedKey === key && inspectTab === 'source') {
      const area=$('inspect-body').querySelector('.qa-current');
      if (area) showCards(area,scene,entry);
      $('inspect-body').querySelector('.risk-details')?.replaceWith(riskDetails(entry));
    }
    if (scene.id===state.activeScene) $('scene-progress').textContent=sceneStatus(scene).label;
    if (!$('pass-panel').hidden) renderPasses();
    if (!$('write-panel').hidden) preflight();
  };
  if (qaCache.has(id)) apply(qaCache.get(id));
  else post('check',{scene:scene.id,key,text}).then(data => { qaCache.set(id,data); apply(data); }).catch(e => notify(e.message,true));
}

function editor(body,scene,entry,base) {
  const key = entry.key;
  const draft = `${key}:${base}`;
  const choice = choicesFor(scene.id)[key];
  const target = element('textarea');
  target.id = 'current-editor';
  target.rows = 5;
  const label = element('label','',`基于${baseLabel(base)}修改`);
  label.htmlFor = target.id;
  const original = base === 'old' ? entry.before : entry.after;
  target.value = state.drafts[draft] !== undefined ? state.drafts[draft] : isCustomChoice(choice) && choice.base === base ? choice.text : original || '';
  const qa = element('div','draft-issues');
  qa.setAttribute('role','status');
  const accept = button('采用修改', () => {
    if (!target.value.trim() || state.locks[key] || state.finished[scene.id]) { notify('请先解除锁定或重开本场'); return; }
    setInspectTab('source');
    setChoices(scene,[key],{kind:'custom',base,text:target.value},target.dataset.fused?'逐处融合':null);
  });
  accept.className = 'primary';
  const other = base === 'old' ? 'new' : 'old';
  body.append(label,target,accept,button(`切至${baseLabel(other)}`,() => inspect(key,'edit',other)),qa);
  termGuide(body,entry,target);
  fusionEditor(body,entry,base,target);
  let timer;
  function validate() {
    const text = target.value;
    accept.disabled = !text.trim();
    if (offline) { qa.textContent = '静态稿 · 使用本机服务运行实时检查'; return; }
    post('check',{scene:scene.id,key,text}).then(data => {
      if (text !== target.value || !target.isConnected) return;
      const issues = data.cards.filter(c => c.kind === 'qa' && c.after != null);
      qa.replaceChildren(element('strong',issues.length ? 'warning' : '',issues.length ? issues.map(c=>c.title).join('、') : '机械检查通过'));
      qaCache.set(JSON.stringify([key,text]),data);
      for (const risk of risks({...entry,constraints:data.cards},text)) qa.append(element('p','warning',risk));
      for (const term of data.cards.filter(c => c.kind === 'term')) qa.append(element('p','',`${term.afterVerdict} · ${term.title}`));
    }).catch(e => { qa.textContent = e.message; });
  }
  target.oninput = () => {
    state.drafts[draft] = target.value;
    saveState();
    accept.disabled = !target.value.trim();
    clearTimeout(timer);
    timer = setTimeout(validate,280);
  };
  target.onkeydown = event => {
    if (event.key === 'Enter' && !event.isComposing && event.keyCode !== 229 && (event.metaKey || event.ctrlKey)) {
      event.preventDefault();
      accept.click();
    }
  };
  target.focus({preventScroll:true});
  validate();
}

function lookup(body,scene,entry,query) {
  const input = element('input');
  input.type = 'search';
  input.placeholder = '查日文、译法、决策或上下文';
  input.setAttribute('aria-label','查词');
  input.value = query || '';
  const results = element('div','lookup-results');
  function search() {
    results.replaceChildren();
    const q = input.value.trim();
    const terms = review.terms.filter(t => q ? t.source.includes(q) || t.expected.includes(q) : entry.japanese.includes(t.source));
    for (const term of terms.slice(0,12)) {
      const doc = review.constraints.documents[term.doc];
      results.append(element('strong','',`${term.source} → ${term.expected}`),element('p','',doc.excerpt),makeCitation(doc));
    }
    if (!q) return;
    for (const [path, source] of Object.entries(review.constraints.sources)) {
      const lines = source.split('\n');
      const matches = [];
      lines.forEach((line, i) => { if (line.includes(q)) matches.push(i); });
      if (!matches.length) continue;
      const group = element('details');
      group.append(element('summary','',`${path.split('/').pop()} · ${matches.length} 行`));
      group.ontoggle = () => {
        if (!group.open || group.childElementCount > 1) return;
        for (const i of matches) {
          group.append(element('p','',`${i + 1} · ${lines[i]}`));
          for (const key of lines[i].match(/word:s\d+:pc\d+/g) || []) group.append(sourceLink(key));
        }
      };
      results.append(group);
    }
    for (const item of corpusIndex.values()) {
      if (!item.jp.includes(q) && !(currentText(item.key) || '').includes(q)) continue;
      results.append(sourceLink(item.key),element('p','',currentText(item.key)),contextFor(item.key));
      if (results.childElementCount > 50) break;
    }
    if (!results.childElementCount) results.textContent = '没有匹配结果';
  }
  input.oninput = search;
  body.append(input,results);
  search();
  const memory = makeMemory(scene,entry);
  memory.open = true;
  body.append(memory);
}

function versions(body,scene,entry) {
  const options = [[baseLabel('old'),'old',entry.before],[baseLabel('new'),'new',entry.after]];
  for (const action of state.past) for (const [group,key,,choice] of action.changes || []) {
    if (group === 'choices' && key === entry.key && isCustomChoice(choice)) options.push([`修改 ${options.length - 1}`,choice,choice.text]);
  }
  const view = element('div','versions-list');
  const selectors = ['比较版本','目标版本'].map((name,i) => {
    const select = element('select');
    select.setAttribute('aria-label',name);
    options.forEach(([label],n) => select.append(new Option(label,n)));
    select.selectedIndex = i ? options.length-1 : 0;
    select.onchange = draw;
    body.append(select);
    return select;
  });
  function draw() {
    const [a,b] = selectors.map(s => options[s.selectedIndex]);
    const left = Array.from(a[2] || ''), right = Array.from(b[2] || '');
    let start = 0, end = 0;
    while (start < Math.min(left.length,right.length) && left[start] === right[start]) start++;
    while (end + start < Math.min(left.length,right.length) && left[left.length-end-1] === right[right.length-end-1]) end++;
    view.replaceChildren();
    for (const [option,text,tag] of [[a,left,'del'],[b,right,'ins']]) {
      const line = element('p');
      line.append(text.slice(0,start).join(''),element(tag,'',text.slice(start,text.length-end).join('')),text.slice(text.length-end).join(''));
      view.append(line,button(`恢复${option[0]}`,() => setChoices(scene,[entry.key],option[1])));
    }
  }
  draw();
  body.append(view);
}

export {
  checkChoice,
  closeInspector,
  contextFor,
  contextWeight,
  corpusIndex,
  currentText,
  initializeCorpus,
  inspect,
  recipient,
  recount,
  sameRecipient,
  sourceBody,
  speakerOf,
  stageOf,
  strictTerms,
};
