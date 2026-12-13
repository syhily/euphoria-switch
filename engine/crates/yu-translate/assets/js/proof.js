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

function terminology(entry) {
  return entry.constraints.filter(c=>c.kind==='term' && c.source && c.before==null && c.after==null);
}
function termResult(term,text) {
  if (text==null) return '缺失';
  const variants=term.expected.split('／');
  return variants.some(v=>text.includes(v))?'符合':variants.length>1?'需辨义':'未见规定译法';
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
  if (cached && cached.text===text && cached.cards===entry.constraints) return cached.items;
  const jp=entry.japanese, items=[];
  for (const term of terminology(entry)) if (termResult(term,text)!=='符合') items.push(`${term.source} → ${term.expected}：${termResult(term,text)}`);
  const a=quantities(jp),b=quantities(text);
  if (a!==b && (a||b)) items.push(`数量或单位：原文 ${a || '无'}，译文 ${b || '无'}`);
  if (/ない|ません|なかった|ぬ[。！？]|禁止/.test(jp) && !/不|没|别|未|无|非|莫|休|禁止|哪|什么|怎/.test(text)) items.push('核对否定是否遗漏');
  if (/ならば|もしも|場合は/.test(jp) && !/如果|要是|的话|只要|若|一旦|假如|就/.test(text)) items.push('核对条件关系');
  if (/てもら|てくれ|てあげ|てやる/.test(jp)) items.push('核对授受方向和动作主客');
  if (/かれ|彼女|彼は/.test(jp) && /他|她/.test(text) && (/彼女/.test(jp) !== /她/.test(text))) items.push('核对人物指代');
  const names={恵輔:'惠辅',合歓:'合欢',凛音:'凛音',梨香:'梨香',菜月:'菜月',都子:'都子',叶:'叶',合成音声:'合成声'};
  const name=/^([^「」\s]{1,14})「/.exec(jp);
  if (name && names[name[1]] && !text.startsWith(names[name[1]]+'：')) items.push(`名签：应核对 ${names[name[1]]}`);
  for (const [source,target] of [['白夜さん','白夜同学'],['恵ちゃん','小惠'],['高遠くん','高远君']]) if (jp.includes(source) && !text.includes(target)) items.push(`称呼 ${source} → ${target}`);
  if (jp.length>=12 && text.length<jp.length*.33) items.push('译文明显偏短，检查漏译');
  if (text.length>=16 && text.length>jp.length*2.1) items.push('译文明显偏长，检查增译');
  if (/！{2,}|!!/.test(jp) && !/[！!]/.test(text)) items.push('感叹语气减弱');
  riskCache.set(entry,{text,cards:entry.constraints,items});
  return items;
}
function openRisks(entry) {
  const text=currentText(entry.key);
  return state.riskChecks[entry.key]===text?[]:risks(entry,text);
}
function riskDetails(entry) {
  const area=element('div','risk-details');
  const text=currentText(entry.key);
  const items=risks(entry,text);
  if (items.length) {
    const pending=openRisks(entry).length>0;
    area.append(element('strong',pending?'warning':'',pending?'建议人工核对':'已人工核对'));
    for (const message of items) area.append(element('p','',message));
    area.append(button(pending?'本句已核对':'重新核对',()=>change('核对风险',[patch('riskChecks',entry.key,pending?text:null)])));
  }
  for (const term of terminology(entry)) {
    const d=element('details');d.open=termResult(term,text)!=='符合';
    d.append(element('summary','',`${term.source} → ${term.expected}`));
    for (const [label,cn] of [['现有稿',entry.before],['工作稿',entry.after],['采用稿',text]]) d.append(element('p','',`${label} · ${termResult(term,cn)}`));
    d.append(makeCitation(docFor(term)));area.append(d);
  }
  return area;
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
  if (pending) issues.push(`待选 ${pending}`);
  if (!compared) issues.push('待对照校');
  if (!cold) issues.push('待冷读');
  if (!read) issues.push('待朗读');
  if (flags) issues.push(`疑问、批注或异译 ${flags} 条`);
  if (qa) issues.push(`机械检查 ${qa} 条`);
  const samples=scene.blocks.map(b=>state.blockReviews[blockReviewKey(scene,b)]).filter(Boolean);
  const limits={accuracy:2.8,naturalness:2.5,rhythm:2.5,voice:2.5,scene:2.5};
  const averages=[];
  for (const [d,label] of [['accuracy','准确性'],['naturalness','自然度'],['rhythm','节奏'],['voice','声线'],['scene','场景']]) {
    const scores=samples.map(s=>s.scores[d]).filter(v=>v!=='' && v!=null).map(Number);
    if (!scores.length) {issues.push(`${label}待评分`);continue;}
    const avg=scores.reduce((a,b)=>a+b,0)/scores.length;
    averages.push(`${label} ${avg.toFixed(2)}`);
    if (avg<limits[d] || scores.some(v=>v<2)) issues.push(`${label}未达标`);
  }
  const complete=samples.filter(s=>review.constraints.dimensions.every(d=>s.scores[d]!=='' && s.scores[d]!=null));
  if (samples.some(s=>!s.note.trim())) issues.push('补充评分理由');
  if (samples.some(s=>Object.keys(s.scores).some(d=>s.scores[d]!=='' && Number(s.scores[d])<2) && !/s\d+:pc\d+/.test(s.note))) issues.push('低分项须注明待修 key');
  const required=scene.emotional || scene.hReview ? scene.blocks.length : Math.min(scene.blocks.length,Math.max(2,Math.ceil(scene.blocks.length/10)));
  if (complete.length<required) issues.push(`完整评分 ${complete.length}/${required} 块`);
  if (entries.some(e=>isCustomChoice(chosen[e.key]) && !qaCache.has(JSON.stringify([e.key,chosen[e.key].text])))) issues.push('手改稿待校验');
  return {issues,averages,label:pending?`待选 ${pending}`:flags||qa?'待复核':!compared?'已选稿':!cold?'已校对':!read?'已通读':issues.length?'待复核':'本场可交付'};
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
