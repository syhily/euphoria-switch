import { canBatch } from './delivery.js';
import { passGuidance } from './guidance.js';
import { contextFor, currentText, inspect, speakerOf } from './inspector.js';
import { layoutReport, layoutSettings, resetLayout } from './layout.js';
import { locate, sourceLink } from './notebook.js';
import { openNotes, openRisks, sceneStatus } from './proof.js';
import { prTarget, targetHead, willCommit } from './proposals.js';
import { recordPanel } from './record.js';
import { $, button, change, choiceLabel, choicesFor, contains, element, entryNodes, isCustomChoice, isResolvedIssue, library, notify, offline, patch, refreshEntries, review, reviewedCount, sceneById, showPanel, state } from './review.js';
import { dynamicAddresses, groupEntries, nameSeparator, post, prefs, qaCache, saveProject, selectedKey, setSelectedKey, setting } from './workbench.js';

function withRechecks(patches) {
  const invalidated = new Map();
  for (const [group,key,before,after] of patches) {
    if (group !== 'choices' || JSON.stringify(before) === JSON.stringify(after)) continue;
    const ref = library.entries.get(key);
    if (!ref) continue;
    for (const other of ref.scene.entries) {
      if (other.addresses?.some(a=>a.prev===key) && state.riskChecks[other.key]!==undefined) invalidated.set(`risk:${other.key}`,patch('riskChecks',other.key,null));
    }
    if (state.riskChecks[key] !== undefined) invalidated.set(`risk:${key}`, patch('riskChecks',key,null));
    for (const part of ref.paragraph) {
      if (state.checks[part.key]) invalidated.set(part.key,patch('checks',part.key,null));
    }
    for (const card of ref.entry.constraints) {
      if (state.issueStates[card.id]) invalidated.set(card.id,patch('issueStates',card.id,null));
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
  const status=sceneStatus(scene);
  box.append(element('p','', [status.label,...status.issues].join(' · ')));
  passGuidance(box);
  const changed = state.full ? scene.entries : scene.entries.filter(e => e.changed);
  for (const [id,name,sets] of [['compare','对照校',changed.map(e=>[e])],['cold','冷读',groups],['read','朗读',groups]]) {
    const completed = sets.filter(group => group.every(e => (state.checks[e.key] || {})[id])).length;
    const row = element('div','pass-row');
    const progress = element('progress');
    progress.max = sets.length || 1;
    progress.value = completed;
    progress.setAttribute('aria-label',name);
    row.append(element('strong','',name),progress,element('span','',`${completed} / ${sets.length} ${id === 'compare' ? '条' : '段'}`));
    row.append(passControl(scene.entries,id,`全场${name}`));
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
    }),passControl(entries,'compare','对照校'),passControl(entries,'cold','冷读'),passControl(entries,'read','朗读'));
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
    const picked = choicesFor(scene.id)[e.key];
    const choice = willCommit(picked)?picked:null;
    if (state.ruleReview[e.key]) (choice ? selected : other).push([e.key,'规范已变更，请确认复核']);
    if (isCustomChoice(choice) && !qaCache.has(JSON.stringify([e.key,choice.text]))) pending++;
    for (const c of e.constraints) {
      if (c.kind !== 'qa' || (choice === 'old' ? c.before : c.after) == null) continue;
      if (c.severity === 'hard' || contains(review.constraints.contractRules,c.rule) || (c.severity === 'high' && !isResolvedIssue(c))) {
        (choice ? selected : other).push([e.key,c.title]);
      }
    }
  }
  const activeTarget = prTarget();
  const checkTargets = review.pr && activeTarget === 'sync' ? ['local', 'source'] : [activeTarget];
  for (const link of review.sceneLinks) {
    if (!link.exact) continue;
    const keys = link.keys.filter(k=>library.entries.has(k));
    for (const t of checkTargets) {
      const chosen = k=>willCommit(choicesFor(library.entries.get(k).scene.id)[k], t);
      const first = keys.find(chosen);
      if (first && new Set(keys.map(k=>chosen(k)?currentText(k):targetHead(library.entries.get(k).entry, t))).size > 1) {
        selected.push([first,`逐字回放有差异：${link.title} · ${link.keys.join('、')}`]);
        break;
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
  const records=element('details');
  records.append(element('summary','','已选稿件与待核问题'));
  for (const sid of Object.keys(state.choices)) {
    const scene=sceneById.get(sid);
    const items=element('details');
    items.append(element('summary','',`${sid} · ${sceneStatus(scene).label} · ${reviewedCount(scene)} 条`));
    items.ontoggle=()=>{
      if (!items.open || items.children.length>1) return;
      for (const key of Object.keys(state.choices[sid])) {
        const ref=library.entries.get(key),cn=currentText(key);
        const choice = state.choices[sid][key];
        const status = review.pr && activeTarget === 'sync'
          ? [
              willCommit(choice, 'local') && cn !== ref.entry.head ? `改 ${review.pr.baseRefName}` : null,
              willCommit(choice, 'source') && cn !== ref.entry.remoteHead ? '改 PR' : null,
            ].filter(Boolean).join(' + ') || '两端已一致'
          : (() => {
              const head = targetHead(ref.entry);
              return cn===null?'删除':head==null?'新增':cn===head?'与目标 HEAD 相同':'修改';
            })();
        const desc=[choiceLabel(choice),status,...openRisks(ref.entry),...openNotes(key).map(n=>n.body)];
        items.append(sourceLink(key),element('span','',desc.join(' · ')),element('p','',cn));
      }
    };
    records.append(items);
  }
  box.replaceChildren(summary,recordPanel(selected,pending),list,records);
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
      for (const input of details.querySelectorAll('.variant-check input:checked')) {
        const key = input.value;
        const ref = library.entries.get(key);
        if (ref && canBatch(ref.scene,ref.entry,force.checked) && text.value.trim() && currentText(key) !== text.value) {
          patches.push(['choices',key,choicesFor(ref.scene.id)[key] || null,{kind:'custom',base:'new',text:text.value},ref.scene.id]);
        }
      }
      if (patches.length) change(`统一 ${patches.length} 处异译`,withRechecks(patches),true,'异译统一');
      else notify('请勾选需要修改的位置，并填写新的译法');
    });
    const advanced=element('label');
    const force=element('input');force.type='checkbox';
    advanced.append(force,' 包含已选、手改与待讨论项（锁定除外）');
    details.append(select,text,apply,advanced);
    for (const [cn,keys] of group.versions) for (const key of keys) {
      const label = element('label','variant-check');
      const input = element('input');
      input.type = 'checkbox';
      input.value = key;
      input.disabled = !library.entries.has(key) || Boolean(state.locks[key]) || Boolean(state.finished[library.entries.get(key).scene.id]);
      const ref=library.entries.get(key);
      const protectedEntry=ref && !canBatch(ref.scene,ref.entry);
      label.append(input,`${key} · ${cn}${input.disabled ? '（范围外或已锁定）' : protectedEntry ? '（默认保护）' : ''}`);
      details.append(label,contextFor(key));
    }
  };
  card.append(details,reason);
}

function gamePreview(body, group) {
  const settings=element('div','preview-settings');
  const boxes=element('div');
  const engine=review.engineLayout && !offline;
  const run=()=>{
    if (layoutReport && JSON.stringify(layoutSettings())!==JSON.stringify(layoutReport.settings)) resetLayout();
    boxes.replaceChildren();
    const dynamic=group.some(e=>e.slot);
    const names=dynamic && dynamicAddresses().length ? dynamicAddresses() : [''];
    for (const name of names) {
      const full=group.map(e=>(e.slot?name:'')+(currentText(e.key)||'')).join('');
      const match=/^([^：“”，。！]{1,16})：/.exec(full);
      const text=match ? full.slice(match[0].length) : full;
      const parts=match ? match[1].split(nameSeparator()) : [];
      const speaker=parts[prefs.revealName==='遮蔽'?0:parts.length-1] || '';
      const area=element('div');
      boxes.append(area);
      const width=prefs.gameWidth, height=prefs.gameHeight, size=prefs.gameSize, leading=Math.max(size,prefs.gameLeading);
      const render=({pages})=>{
        area.replaceChildren(element('p',pages.length>1?'warning':'',`${name}　${pages.length} 页${pages.length>1?' · 超出单页':''}`));
        for (const glyphs of pages) {
          const box=element('div','game-box');
          box.style.fontFamily=offline?'inherit':prefs.gameFont;
          if (speaker) box.append(element('strong','',speaker));
          const page=element('div','game-page');
          page.style.aspectRatio=`${width} / ${height}`;
          page.style.fontSize=`${size*100/width}cqi`;
          for (const [char,x,y] of glyphs) {
            const glyph=element('span','',char);
            glyph.style.left=`${100*x/width}%`;
            glyph.style.top=`${100*y/height}%`;
            page.append(glyph);
          }
          box.append(page);area.append(box);
        }
      };
      if (engine) post('layout',{text,width,height,size,leading}).then(render).catch(e=>{area.textContent=e.message;});
      else {
        let x=0,y=0;
        const pages=[[]];
        for (const char of text) {
          const advance=char.codePointAt(0)<128 ? size/2:size;
          if (x+advance>width) {x=0;y+=leading;}
          if (y+leading>height) {pages.push([]);y=0;}
          pages[pages.length-1].push([char,x,y]);x+=advance;
        }
        render({pages});
      }
    }
  };
  for (const spec of [['宽度 px','gameWidth',[480,600,640,680,704,720,760,800,960,1024,1120]],['高度 px','gameHeight',[80,100,120,144,160,192,240]],['字号','gameSize',[16,18,20,22,24,26,28,30,32]],['行高','gameLeading',[18,20,22,24,26,28,32,36,40]],['名签','revealName',['遮蔽','真名']]]) settings.append(setting(...spec,run));
  if (!offline) settings.append(setting('游戏字体','gameFont',['MiSans','OPPOSans','OPPOSerif'],run));
  body.append(settings,element('small','',`${engine?'yu-vm 实际字形坐标':'浏览器估算'} · ${review.slots?'脚本插值':'规范示例插值'} · 按上方尺寸分页`),boxes);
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
  query.value = dynamicAddresses().join(' ');
  const route=element('select');
  route.setAttribute('aria-label','剧情路线');
  route.append(new Option('全部路线',''));
  for (const name of new Set(review.scenes.map(s=>s.route))) route.append(new Option(name,name));
  const stats = element('p');
  const list = element('div');
  list.id = 'timeline';
  function run() {
    list.replaceChildren();
    const terms = query.value.trim().split(/\s+/).filter(Boolean);
    const counts = terms.map(()=>0);
    let n = 0, length = 0, pauses = 0;
    for (const {key,ref,speaker} of all) {
      if (route.value && ref.scene.route !== route.value) continue;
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
  route.onchange=run;
  controls.append(route,query,button('查看时间线',run));
  box.replaceChildren(top,controls,stats,list);
  run();
}

function gameReader(scene, groups, index) {
  const group = groups[index];
  const article = element('article', 'entry game-reader');
  article.tabIndex = -1;
  article.dataset.key = group[0].key;
  if (!group.some(e => e.key === selectedKey)) setSelectedKey(group[0].key);
  for (const entry of group) entryNodes.set(entry.key, article);
  const nav = element('div', 'tool-actions');
  for (const [id,label,step] of [['game-prev','上一段',-1],['game-next','下一段',1]]) {
    const target = groups[index + step];
    const move = button(label, () => {
      setSelectedKey(state.cursor = target[0].key);
      refreshEntries();
      saveProject();
    });
    move.id = id;
    move.disabled = !target;
    nav.append(move);
  }
  nav.append(element('span','',`${scene.id} · ${index + 1} / ${groups.length}`),button('修改本段',()=>inspect(selectedKey,'edit')));
  article.append(nav);
  gamePreview(article,group);
  return article;
}

export {
  addVariants,
  gamePreview,
  gameReader,
  passControl,
  preflight,
  renderPasses,
  showVoices,
  withRechecks,
};
