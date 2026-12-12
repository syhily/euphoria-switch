function withRechecks(patches) {
  const invalidated = new Map();
  for (const [group,key,before,after] of patches) {
    if (group !== 'choices' || JSON.stringify(before) === JSON.stringify(after)) continue;
    const ref = library.entries.get(key);
    if (!ref) continue;
    for (const part of ref.paragraph) {
      if (state.checks[part.key]) invalidated.set(part.key,patch('checks',part.key,null));
    }
    for (const card of ref.entry.constraints) {
      if (state.issueStates[card.id]) invalidated.set(card.id,patch('issueStates',card.id,null));
    }
    const block = ref.scene.blocks.find(b => b.startIndex <= ref.index && ref.index <= b.endIndex);
    if (block) {
      const id = blockReviewKey(ref.scene,block);
      const review = state.blockReviews[id];
      if (review) invalidated.set(id,patch('blockReviews',id,{scores:{},note:review.note}));
    }
  }
  return patches.concat([...invalidated.values()]);
}

function passControl(group, mode, label) {
  const items = group.map(e => state.checks[e.key] || {});
  const done = items.every(item => item[mode]);
  const control = button(`${done ? '✓ ' : ''}${label}`, () => {
    const changes = group.map((e,i) => patch('checks',e.key,Object.assign({},items[i],{[mode]: !done})));
    change(`${label} · ${done ? '待复核' : '已复核'}`,changes);
  });
  control.setAttribute('aria-pressed',String(done));
  return control;
}

function renderPasses() {
  const box = $('pass-panel');
  const scene = sceneById.get(state.activeScene);
  if (!scene) return;
  const scroll = $('pass-list') ? $('pass-list').scrollTop : 0;
  const groups = groupEntries(scene.entries);
  const title = element('div','panel-title');
  title.append(element('h2','',`${scene.id} · 三审进度`),button('收起',() => showPanel('passes',false)));
  box.replaceChildren(title);
  const changed = scene.entries.filter(e => e.changed);
  const selected = choicesFor(scene.id);
  for (const [id,name,sets] of [['compare','对照校',changed.map(e=>[e])],['cold','冷读',groups],['read','朗读',groups]]) {
    const completed = sets.filter(group => group.every(e => id === 'compare' ? selected[e.key] : (state.checks[e.key] || {})[id])).length;
    const row = element('div','pass-row');
    const progress = element('progress');
    progress.max = sets.length || 1;
    progress.value = completed;
    progress.setAttribute('aria-label',name);
    row.append(element('strong','',name),progress,element('span','',`${completed} / ${sets.length} ${id === 'compare' ? '条' : '段'}`));
    if (id !== 'compare') row.append(passControl(scene.entries,id,`全场${name}`));
    box.append(row);
  }
  const list = element('div');
  list.id = 'pass-list';
  scene.blocks.forEach(block => {
    const entries = scene.entries.slice(block.startIndex,block.endIndex+1);
    const row = element('div','pass-row');
    row.append(button(`第 ${block.number} 块 · ${entries[0].key}`,() => {
      showPanel('passes',false);
      locate(entries[0].key);
    }),passControl(entries,'cold','冷读'),passControl(entries,'read','朗读'));
    list.append(row);
  });
  box.append(list);
  list.scrollTop = scroll;
}

function preflight() {
  const box = $('preflight');
  const selected = [], other = [];
  let pending = 0;
  for (const scene of review.scenes) for (const e of scene.entries) {
    const choice = choicesFor(scene.id)[e.key];
    if (isCustomChoice(choice) && !qaCache.has(JSON.stringify([e.key,choice.text]))) pending++;
    for (const c of e.constraints) {
      if (c.kind !== 'qa' || (choice === 'old' ? c.before : c.after) == null) continue;
      if (c.severity === 'hard' || contains(review.constraints.contractRules,c.rule) || (c.severity === 'high' && !isResolvedIssue(c))) {
        (choice ? selected : other).push([e.key,c.title]);
      }
    }
  }
  const summary = element('p',selected.length ? 'warning' : '',`已选阻断 ${selected.length}　其余场景问题 ${other.length}　待校验 ${pending}　未处理批注 ${$('note-count').textContent}`);
  const list = element('div');
  list.id = 'preflight-list';
  for (const group of [selected, other]) {
    const details = element('details');
    if (!group.length) continue;
    details.open = group === selected;
    details.append(element('summary','',group === selected ? '本次提交须修复' : '未选问题，仅供参考'));
    for (const [key,title] of group) details.append(button(`${key} · ${title}`,() => { showPanel('toggle-write',false); locate(key); }));
    list.append(details);
  }
  box.replaceChildren(summary,list);
}

function addVariants(card, group) {
  const reason = element('input','reason');
  reason.setAttribute('aria-label','保留异译理由');
  reason.placeholder = '保留理由，例如：人物语气不同';
  reason.value = (state.accepted[group.id] || {}).reason || '';
  const details = element('details');
  details.append(element('summary','','上下文与选择性统一'));
  details.ontoggle = () => {
    if (!details.open || details.children.length > 1) return;
    const text = element('textarea');
    text.setAttribute('aria-label','统一译法');
    const select = element('select');
    select.setAttribute('aria-label','译法来源');
    for (const cn of group.versions.keys()) select.append(new Option(cn,cn));
    text.value = select.value;
    select.onchange = () => {text.value = select.value;};
    const apply = button('统一选中位置', () => {
      const patches = [];
      for (const input of details.querySelectorAll('input:checked')) {
        const key = input.value;
        const ref = library.entries.get(key);
        if (ref && text.value.trim() && currentText(key) !== text.value) {
          patches.push(['choices',key,choicesFor(ref.scene.id)[key] || null,{kind:'custom',base:'new',text:text.value},ref.scene.id]);
        }
      }
      if (patches.length) change(`统一 ${patches.length} 处异译`,withRechecks(patches));
      else notify('请勾选需要修改的位置，并填写新的译法');
    });
    details.append(select,text,apply);
    for (const [cn,keys] of group.versions) for (const key of keys) {
      const label = element('label','variant-check');
      const input = element('input');
      input.type = 'checkbox';
      input.value = key;
      input.disabled = !library.entries.has(key);
      label.append(input,`${key} · ${cn}${input.disabled ? '（范围外）' : ''}`);
      details.append(label,contextFor(key));
    }
  };
  card.append(details,reason);
}

function gamePreview(body, group) {
  const settings = element('div','preview-settings');
  const boxes = element('div');
  const run = () => {
    boxes.replaceChildren();
    const dynamic = group.some(e => e.slot);
    const names = dynamic ? ['白夜同学','凛音'] : [''];
    for (const name of names) {
      const full = group.map(e => (e.slot ? name : '') + (currentText(e.key) || '')).join('');
      const match = /^([^：“”，。！？]{1,16})：/.exec(full);
      const text = match ? full.slice(match[0].length) : full;
      const lines = [''];
      let width = 0;
      for (const char of text) {
        const size = /[\x00-\x7f｡-ﾟ]/.test(char) ? 1 : 2;
        if (width + size > prefs.columns * 2) { lines.push(''); width = 0; }
        lines[lines.length-1] += char;
        width += size;
      }
      const box = element('div','game-box');
      box.style.setProperty('--cells',prefs.columns);
      box.style.fontFamily = offline ? 'inherit' : prefs.gameFont;
      if (match) box.append(element('strong','',match[1].split('／')[0]));
      box.append(element('p','',lines.join('\n')));
      boxes.append(element('p',lines.length > prefs.lines ? 'warning':'',`${name}　${lines.length} / ${prefs.lines} 行${lines.length > prefs.lines ? ' · 可能溢出' : ''}`),box);
    }
  };
  settings.append(setting('每行全角字','columns',[20,24,28,30,32,34,36,38,40,44,48],run),setting('行数','lines',[2,3,4,5,6,7,8],run));
  if (!offline) settings.append(setting('游戏字体','gameFont',['MiSans','OPPOSans','OPPOSerif'],run));
  body.append(settings,element('small','','按当前选稿与全半角字宽估算，称呼按已知脚本位置代入。'),boxes);
  run();
}

function showVoices() {
  const box = $('voices-panel');
  if (box.hidden) return;
  const top = element('div','panel-title');
  top.append(element('h2','','称谓与声线'),button('收起',()=> showPanel('voices',false)));
  const controls = element('div','cast-controls');
  const names = new Set(), stages = new Set();
  const all = [];
  for (const [key,ref] of library.entries) {
    const speaker = speakerOf(key);
    if (speaker) names.add(speaker);
    stages.add(ref.scene.stage);
    all.push({key,ref,speaker});
  }
  const selects = [['全部角色', names],['全部阶段',stages]].map(([label,options]) => {
    const select = element('select');
    select.setAttribute('aria-label',label);
    select.append(new Option(label,''));
    for (const value of options) select.append(new Option(value,value));
    controls.append(select);
    return select;
  });
  const query = element('input');
  query.type = 'search';
  query.setAttribute('aria-label','称谓或口头禅');
  query.placeholder = '称谓或口头禅，用空格分隔';
  query.value = '白夜同学 凛音';
  const stats = element('p');
  const list = element('div');
  list.id = 'timeline';
  function run() {
    list.replaceChildren();
    const terms = query.value.trim().split(/\s+/).filter(Boolean);
    const counts = terms.map(()=>0);
    let n = 0, length = 0, pauses = 0;
    for (const {key,ref,speaker} of all) {
      if (selects[0].value && selects[0].value !== speaker || selects[1].value && selects[1].value !== ref.scene.stage) continue;
      const text = currentText(key) || '';
      if (terms.length && !terms.some(t=>text.includes(t))) continue;
      const content = text.replace(/^[^：]{1,15}：/,'');
      n++;
      length += Array.from(content).length;
      if (content.includes('……')) pauses++;
      terms.forEach((t,i) => {counts[i] += text.split(t).length - 1;});
      const row = element('article');
      row.append(button(`${key} · ${ref.scene.stage}`,() => {showPanel('voices',false);locate(key);}),text);
      list.append(row);
    }
    const voice = review.scenes.reduce((found,s) => found || s.voiceGuides.find(g=>g.character === selects[0].value),null);
    stats.textContent = `${n} 条片段 · 平均 ${n ? (length/n).toFixed(1) : 0} 字 · 含停顿 ${pauses} 条　${terms.map((t,i)=>`${t} ${counts[i]}`).join('　')} ${voice ? voice.summary : ''}`;
  }
  for (const select of selects) select.onchange = run;
  query.onchange = run;
  controls.append(query,button('查看时间线',run));
  box.replaceChildren(top,controls,stats,list);
  run();
}
