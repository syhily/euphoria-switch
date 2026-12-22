import { currentText, inspect, speakerOf } from './inspector.js';
import { conflictByText, desk, locate, sourceLink } from './notebook.js';
import { queueEntries } from './reading.js';
import { $, activeIssue, applyFilters, button, change, choicesFor, contains, element, finalText, isCustomChoice, isResolvedIssue, library, patch, review, saveState, selectScene, state } from './review.js';
import { prefs, qaCache, remember, selectKey } from './workbench.js';

let noteSelection = null;

function notesFor(key) {
  const saved = state.notes[key];
  return Array.isArray(saved) ? saved : saved ? [saved] : [];
}

function allNotes() {
  const result = [];
  for (const key of Object.keys(state.notes)) for (const note of notesFor(key)) result.push([key,note]);
  return result;
}

function notePending(key,note) {
  const ref=library.entries.get(key);
  return !note.done || Boolean(ref && (currentText(key)!==note.cn || ref.entry.japanese!==note.jp));
}

function openNotes(key) { return notesFor(key).filter(note=>notePending(key,note)); }

function updateNote(key,old,next) {
  const notes=notesFor(key).slice();
  if (old) {
    const index=notes.indexOf(old);
    if (index<0) return;
    notes.splice(index,1,...(next?[next]:[]));
  } else notes.push(next);
  const changes=[patch('notes',key,notes.length?notes:null)];
  if (state.drafts[`note:${key}`]) changes.push(patch('drafts',`note:${key}`,null));
  change(`${key} · 更新批注`,changes);
}

function noteCard(key,note) {
  const card=element('article','desk-card');
  const pending=notePending(key,note);
  card.append(element('h3','',`${note.kind} · ${pending ? note.done ? '译文已变，待复核':'待处理':'已处理'}`),sourceLink(key));
  if (note.quote) card.append(element('blockquote','',`「${note.quote}」`));
  card.append(element('p','jp',note.jp),element('p','',note.cn),element('p','marginalia',note.body));
  if (note.updated) card.append(element('small','',new Date(note.updated).toLocaleString('zh-CN')));
  const reason=element('input');
  reason.placeholder='处理理由'; reason.setAttribute('aria-label','处理理由');reason.value=note.reason || '';
  card.append(reason,button(pending?'标为已处理':'重新打开',()=>{
    const ref=library.entries.get(key);
    updateNote(key,note,Object.assign({},note,{done:pending,reason:reason.value,updated:new Date().toISOString(),cn:ref?currentText(key):note.cn,jp:ref?ref.entry.japanese:note.jp}));
  }));
  if (library.entries.has(key)) card.append(button('编辑',()=>{
    if (desk) locate(key,true);
    inspect(key,'note',note);
  }));
  card.append(button('删除',()=>updateNote(key,note,null)));
  return card;
}

function makeAnnotation(scene,entry,arg) {
  const key=entry.key, saved=typeof arg==='object'?arg:null;
  const draftKey=`note:${key}`;
  const draft=saved || state.drafts[draftKey] || {};
  const details=element('details','annotation');
  details.append(element('summary','',saved?'编辑批注':'新增批注'));
  const type=element('select');
  type.setAttribute('aria-label','批注类别');
  for (const label of ['修改理由','疑问','待讨论','术语建议','规范建议']) type.append(new Option(label,label));
  type.value=draft.kind || '修改理由';
  const quote=element('input'); quote.setAttribute('aria-label','关联片段');quote.placeholder='关联片段（可选）';
  quote.value=draft.quote || (noteSelection && noteSelection.key===key ? noteSelection.text:'');
  const area=element('textarea');area.rows=3;area.value=draft.body || '';area.placeholder='记录取舍、疑问或建议';area.setAttribute('aria-label','批注正文');
  const save=button(saved?'保存修改':'保存批注',()=>{
    if (!area.value.trim()) return;
    const now=new Date().toISOString();
    noteSelection=null;
    updateNote(key,saved,{body:area.value.trim(),kind:type.value,quote:quote.value,created:saved && saved.created || now,updated:now,done:false,cn:finalText(scene,entry),jp:entry.japanese});
  });
  save.className='primary';save.disabled=!area.value.trim();
  area.oninput=quote.oninput=type.onchange=()=>{
    save.disabled=!area.value.trim();state.drafts[draftKey]={body:area.value,quote:quote.value,kind:type.value};saveState();
  };
  details.append(type,quote,area,save);
  for (const note of notesFor(key)) details.append(noteCard(key,note));
  return details;
}

function verdict(entry,card,text) {
  if (text==null) return '缺失';
  const checked=qaCache.get(JSON.stringify([entry.key,text]));
  if (checked) return checked.cards.find(c=>c.id===card.id)?.afterVerdict || '未命中';
  if (text===entry.before) return card.beforeVerdict || '未命中';
  if (text===entry.after) return card.afterVerdict || '未命中';
  return '待校验';
}

function quantities(text) {
  const digit='零一二三四五六七八九';
  function number(token) {
    let total=0,current=0;
    for (const char of token.replace(/两/g,'二')) {
      const value={十:10,百:100,千:1000}[char];
      if (value) { total+=(current||1)*value;current=0; }
      else current=current*10+(digit.includes(char)?digit.indexOf(char):Number(char));
    }
    return total+current;
  }
  const result=[];
  text.normalize('NFKC').replace(/([0-9零一二三四五六七八九十百千两]+)(分钟|時間|小时|分|秒|回|次|人|年|日|天|枚|個|个|時|点|%)/g,(_,n,u)=>{
    const unit={分钟:'分',時間:'小时',回:'次',天:'日',個:'个',点:'時'}[u] || u;
    result.push(`${number(n)}${unit}`);return _;
  });
  return result.sort().join('、');
}

const riskCache=new WeakMap();

function risks(entry,text) {
  if (text==null || !entry.japanese) return [];
  const cached=riskCache.get(entry);
  const prev=entry.addresses && JSON.stringify(entry.addresses.map(a=>a.prev&&currentText(a.prev)));
  if (cached && cached.text===text && cached.cards===entry.constraints && cached.prev===prev) return cached.items;
  const jp=entry.japanese, items=[];
  for (const address of entry.addresses||[]) {
    if(!address.prev || !currentText(address.prev))continue;
    const doc=review.constraints.documents[address.doc];
    const form=s=>doc.forms.filter(t=>s.slice(s.indexOf('：')+1).includes(t)).sort((a,b)=>b.length-a.length)[0];
    const a=form(currentText(address.prev)), b=form(text);
    if (a && b && a!==b) items.push(`${doc.title}：${address.prev} ${a} → ${b}`);
  }
  if (review.exampleWarnings[entry.key]) items.push(review.exampleWarnings[entry.key]);
  for (const card of entry.constraints) {
    if (card.level && verdict(entry,card,text)==='待复核') items.push(card.title);
    if (card.kind==='qa' && card.severity==='review' && activeIssue(entry,card)) items.push(card.title);
  }
  const a=quantities(jp),b=quantities(text);
  if (a!==b && (a||b)) items.push(`数量或单位：原文 ${a || '无'}，译文 ${b || '无'}`);
  if (/ない|ません|なかった|ぬ[。！？]|禁止/.test(jp) && !/不|没|别|未|无|非|莫|休|禁止|哪|什么|怎/.test(text)) items.push('核对否定是否遗漏');
  if (/ならば|もしも|場合は/.test(jp) && !/如果|要是|的话|只要|若|一旦|假如|就/.test(text)) items.push('核对条件关系');
  if (/てもら|てくれ|てあげ|てやる/.test(jp)) items.push('核对授受方向和动作主客');
  if (/かれ|彼女|彼は/.test(jp) && /他|她/.test(text) && (/彼女/.test(jp) !== /她/.test(text))) items.push('核对人物指代');
  if (jp.length>=12 && text.length<jp.length*.33) items.push('译文明显偏短，检查漏译');
  if (text.length>=16 && text.length>jp.length*2.1) items.push('译文明显偏长，检查增译');
  if (/！{2,}|!!/.test(jp) && !/[！!]/.test(text)) items.push('感叹语气减弱');
  riskCache.set(entry,{text,prev,cards:entry.constraints,items});
  return items;
}

function riskGroup(message) {
  return message.split(/[：·]/)[0].trim() + (message.startsWith('复核：') ? ' · '+message.slice(3).split(' →')[0] : '');
}

function checkedRisk(entry,message) {
  const item=state.riskChecks[entry.key]?.[message];
  return item?.text===currentText(entry.key) && item?.jp===entry.japanese ? item : null;
}

function openRisks(entry) {
  return risks(entry,currentText(entry.key)).filter(message=>!checkedRisk(entry,message));
}

function riskDetails(entry) {
  const area=element('div','risk-details');
  const text=currentText(entry.key);
  for (const message of new Set(risks(entry,text))) {
    const saved=checkedRisk(entry,message);
    const row=element('div');
    const label=element('label','',saved?'已核对 · '+message:message);
    const reason=element('input');
    reason.id=`risk-${entry.key}-${area.childElementCount}`;label.htmlFor=reason.id;
    reason.placeholder='核对理由（可选）';reason.value=saved?.reason||'';reason.readOnly=!!saved;
    const toggle=button(saved?'重新核对':'确认此项',()=>{
      const prior=state.riskChecks[entry.key];
      const record=typeof prior==='object'?{...prior}:{};
      if (saved) delete record[message];
      else record[message]={jp:entry.japanese,text,reason:reason.value.trim(),at:new Date().toISOString()};
      change('逐项核对',[patch('riskChecks',entry.key,record)]);
    });
    row.append(label,reason,toggle);
    if (!saved) row.classList.add('warning');
    area.append(row);
  }
  return area;
}

function riskInbox() {
  const list=$('risk-groups');list.replaceChildren();
  if (!$('risk-inbox').open) return;
  const groups=new Map();
  for(const {entry} of library.entries.values()) for(const name of new Set(openRisks(entry).map(riskGroup))) {
    groups.set(name,(groups.get(name)||0)+1);
  }
  if (!groups.size) list.append('当前审校范围已核完');
  for (const [name,count] of [...groups].sort((a,b)=>b[1]-a[1])) list.append(button(`${name} · ${count}`,()=>{
    remember();
    state.full=true;$('workspace-mode').value='full';state.category=state.stage='all';state.activeBlock=null;
    state.query=$('search').value='';state.diffOnly=false;state.constraintFilter='issue:'+name;
    if (state.reviewMode === 'delivery') state.reviewMode = review.pr ? 'proposal' : 'compare';
    applyFilters();
    const first=queueEntries()[0];
    if(first){selectScene(library.entries.get(first.key).scene.id);selectKey(first.key,true);inspect(first.key,'source');}
  }));
}

function sceneStatus(scene) {
  const issues=[];
  if (state.finished[scene.id]) return {label:'已结案',issues:[state.finished[scene.id]]};
  const entries=scene.entries, chosen=choicesFor(scene.id);
  const pending=entries.filter(e=>e.changed && !chosen[e.key]).length;
  const scope=state.full?entries:entries.filter(e=>e.changed);
  const passed=mode=>scope.every(e=>(state.checks[e.key] || {})[mode]);
  const compared=passed('compare'), cold=entries.every(e=>(state.checks[e.key] || {}).cold), read=entries.every(e=>(state.checks[e.key] || {}).read);
  const flags=entries.filter(e=>state.flags[e.key] || openNotes(e.key).length || openRisks(e).length || (conflictByText.has(e.japanese) && !state.accepted[conflictByText.get(e.japanese).id])).length;
  if (entries.some(e=>state.drafts[`${e.key}:old`] !== undefined || state.drafts[`${e.key}:new`] !== undefined || state.drafts[`note:${e.key}`])) issues.push('尚有草稿');
  const qa=entries.filter(e=>e.constraints.some(c=>activeIssue(e,c) && !isResolvedIssue(c) && (c.severity==='hard' || c.severity==='high' || contains(review.constraints.contractRules,c.rule)))).length;
  const revisions=entries.filter(e=>state.ruleReview[e.key]).length;
  if (revisions) issues.push(`规范变更 ${revisions} 条`);
  const deferred=entries.filter(e=>state.deferred[e.key]).length;
  if (deferred) issues.push('暂缓 '+deferred+' 条');
  if (pending) issues.push(`待选 ${pending}`);
  if (!compared) issues.push('待对照校');
  if (!cold) issues.push('待冷读');
  if (!read) issues.push('待朗读');
  if (flags) issues.push(`疑问、批注或异译 ${flags} 条`);
  if (qa) issues.push(`机械检查 ${qa} 条`);
  if (entries.some(e=>isCustomChoice(chosen[e.key]) && !qaCache.has(JSON.stringify([e.key,chosen[e.key].text])))) issues.push('手改稿待校验');
  return {issues,label:pending?`待选 ${pending}`:flags||qa?'待复核':!compared?'已选稿':!cold?'已校对':!read?'已通读':issues.length?'待复核':'本场可交付'};
}

function routeOf(key) {
  const ref=library.entries.get(key);
  return ref ? ref.scene.route : review.routes[key.split(':')[1]] || '';
}

function memoryAllowed(key) {
  const kind=speakerOf(key)?'对白':'旁白';
  return (!prefs.memoryType || prefs.memoryType==='全部类型' || prefs.memoryType===kind) &&
    (!prefs.memoryRoute || prefs.memoryRoute==='全部路线' || prefs.memoryRoute===routeOf(key));
}

function memoryFilters(container,refresh) {
  const routes=[...new Set(Object.values(review.routes).concat(review.scenes.map(s=>s.route)).filter(Boolean))];
  const controls=element('div','memory-options');
  for (const [field,options] of [['memoryOrigin',['全部来源','仅审定','排除旧人工稿']],['memoryType',['全部类型','对白','旁白']],['memoryRoute',['全部路线',...routes]]]) {
    const select=element('select');
    select.setAttribute('aria-label',options[0]);
    for (const option of options) select.append(new Option(option,option));
    select.value=options.includes(prefs[field])?prefs[field]:options[0];
    select.onchange=()=>{prefs[field]=select.value;saveState();refresh();};
    controls.append(select);
  }
  container.append(controls);
}

function setNoteSelection(value) {
  noteSelection = value;
}

export {
  allNotes,
  makeAnnotation,
  memoryAllowed,
  memoryFilters,
  noteCard,
  notePending,
  notesFor,
  openNotes,
  openRisks,
  riskDetails,
  riskGroup,
  riskInbox,
  risks,
  routeOf,
  sceneStatus,
  setNoteSelection,
  verdict,
};
