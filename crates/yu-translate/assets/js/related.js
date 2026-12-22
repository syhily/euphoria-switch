import { contextFor, contextWeight, corpusIndex, currentText, recipient, speakerOf, stageOf } from './inspector.js';
import { sourceLink } from './notebook.js';
import { routeOf } from './proof.js';
import { withRechecks } from './quality.js';
import { busy, button, change, choicesFor, element, library, makeCitation, offline, review, state } from './review.js';
import { post, qaCache } from './workbench.js';

const groupsByKey = new Map();

const sceneLinks = new Map();

function indexRelated() {
  for (const link of review.sceneLinks) {
    const group = `${link.exact ? '逐字' : '对读'} · ${link.title}`;
    sceneLinks.set(group,link);
    review.related[group] = link.keys;
  }
  for (const [group, keys] of Object.entries(review.related)) {
    for (const key of keys) {
      if (!groupsByKey.has(key)) groupsByKey.set(key, []);
      groupsByKey.get(key).push(group);
    }
  }
}

function relatedTranslations(body, entry, tab) {
  if (!['source','edit','lookup'].includes(tab)) return;
  if (entry.binding) {
    const info=element('details');
    info.append(element('summary','',`角色表 · ${entry.key.startsWith('word:')?'前缀':'注册值'}应为「${entry.binding}」`));
    info.append(element('p','','在 characters/characters.jsonl 核对角色表，运行 sync-names --check 检查联动。'));
    for (const k of review.nameSites[entry.binding] || []) info.append(library.entries.has(k)?sourceLink(k):element('small','',k+' '));
    body.append(info);
  }
  const groups = (groupsByKey.get(entry.key) || []).filter(g => review.related[g].length > 1);
  if (!groups.length) return;
  groups.sort((a,b) => Number(sceneLinks.has(b))-Number(sceneLinks.has(a)));
  const box = element("details","related");
  const total = new Set(groups.flatMap(g => review.related[g])).size - 1;
  box.append(element('summary','',`关联译文 · 另有 ${total} 条 · ${groups.join('、')}`));
  box.ontoggle = () => {
    if (!box.open || box.childElementCount > 1) return;
    const label = element('label','','关联组 ');
    const select = element('select');
    for (const g of groups) select.append(new Option(`${g} · ${review.related[g].length} 条`,g));
    const list = element('div');
    const render = () => relatedGroup(list, entry.key, select.value);
    select.onchange = render;
    label.append(select);
    box.append(label,list);
    render();
  };
  body.append(box);
}

function relatedGroup(list, current, group) {
  list.replaceChildren();
  const link = sceneLinks.get(group);
  const terms = review.terms.filter(t => t.group === group);
  const sources = new Set(terms.map(t => t.source));
  const rows = review.related[group].map(key => {
    const ref = library.entries.get(key);
    const jp = ref?.entry.japanese ?? corpusIndex.get(key)?.jp;
    const cn = currentText(key);
    const cards = ref?.entry.constraints.filter(c => c.level && sources.has(c.source)) || [];
    const variants = new Set((cards.length ? cards : terms).flatMap(c => c.expected.split('／')).filter(t => t !== '-'));
    const found = [...variants].filter(t => cn?.includes(t)).sort((a,b)=>b.length-a.length);
    const variant = link ? (cn === currentText(current) ? "与本句相同" : "与本句不同") : found.filter((t,i) => !found.slice(0,i).some(v => v.includes(t))).join('、') || '其他译法';
    return {key, ref, jp, cn, cards, variant, selected:false, text:cn};
  }).filter(r => r.jp && r.cn != null);
  if (!link) rows.sort((a,b) => Number(b.key===current)-Number(a.key===current) || contextWeight(current,b.key)-contextWeight(current,a.key) || a.variant.localeCompare(b.variant,'zh-CN') || a.key.localeCompare(b.key,'en',{numeric:true}));
  const filter = element('select');
  const label = element('label','','当前译法 ');
  label.append(filter);
  filter.append(new Option(`全部 · ${rows.length}`,''));
  const counts = new Map();
  for (const r of rows) counts.set(r.variant,(counts.get(r.variant)||0)+1);
  for (const [variant,n] of counts) filter.append(new Option(`${variant} · ${n}`,variant));
  const results = element('div');
  const status = element('p');
  status.setAttribute('role','status');
  const apply = button('采用所选', submit);
  const selected = () => rows.filter(r => r.selected);
  const protectedRow = r => !r.ref || state.locks[r.key] || state.finished[r.ref.scene.id] ||
    ['old','new'].some(b => state.drafts[`${r.key}:${b}`] !== undefined);
  const update = () => {
    const n = selected().length;
    apply.disabled = !n || offline;
    apply.textContent = `采用所选 ${n} 条`;
  };
  function render() {
    results.replaceChildren();
    const visible = rows.filter(r => !filter.value || r.variant===filter.value);
    let offset=0;
    function more() {
      const part = visible.slice(offset,offset+20);
      offset+=part.length;
      for (const r of part) {
        const card = element('article','desk-card');
        const blocked = protectedRow(r) || offline;
        const check = element('input');
        check.type='checkbox'; check.checked=r.selected; check.disabled=blocked;
        const pick=element('label');
        pick.append(check,` ${r.key} · ${r.variant}${r.key===current?' · 本句':''}`);
        const source=element('p','jp',r.jp); source.lang='ja';
        card.append(pick,source,element('small','',[speakerOf(r.key),recipient(r.key),routeOf(r.key),stageOf(r.key),state.approved[r.key]?.cn===r.cn && '已审定'].filter(Boolean).join(' · ')),contextFor(r.key));
        if (link) card.append(element("small","",[r.ref?.scene.route || review.routes[r.key.split(":")[1]],r.ref?.scene.stage || review.stages[r.key.split(":")[1]]].filter(Boolean).join(" · ")));
        for (const c of r.cards) card.append(element('small','',`${c.title} · ${c.doc}`));
        if (blocked) {
          card.append(element('p','',r.cn),element('small','',!r.ref?'本次范围外，使用 --full 联审':offline?'离线只读':'已锁定、已结场或有未采用的草稿'));
        } else {
          const area=element('textarea');
          area.setAttribute('aria-label',`${r.key} 采用稿`);
          area.rows=3; area.value=r.text;
          const feedback=element('p','warning');
          feedback.id=`term-error-${r.key}`;
          r.area=area; r.feedback=feedback;
          check.onchange=()=>{r.selected=check.checked;update();};
          area.oninput=()=>{
            r.text=area.value; r.selected=check.checked=true;
            area.removeAttribute('aria-invalid'); area.removeAttribute('aria-describedby');
            feedback.replaceChildren(); update();
          };
          card.append(area,feedback);
        }
        results.append(card);
      }
      if (offset<visible.length) {
        const next=button(`再看 ${Math.min(20,visible.length-offset)} 条`,()=>{next.remove();more();});
        results.append(next);
      }
    }
    more();update();
  }
  async function submit() {
    const batch=selected();
    if (busy || !batch.length || offline) return;
    if (link?.exact && new Set(rows.map(r=>r.selected ? r.text : currentText(r.key))).size > 1) {
      status.textContent="逐字回放仍有差异，请核对同组译文后再采用。";return;
    }
    const payload=batch.map(r=>({scene:r.ref.scene.id,key:r.key,text:r.text}));
    apply.disabled=true;status.textContent='正在核对所选条目…';
    try {
      const checked=await post('check-related',{rows:payload});
      if (!list.isConnected) return;
      if (busy || selected().length!==batch.length || batch.some((r,i)=>!r.selected || protectedRow(r) || currentText(r.key)!==r.cn || r.text!==payload[i].text)) {
        status.textContent='选项或译文已变化，请重新确认。';return;
      }
      const errors=batch.filter(r=>checked[r.key].cards.some(c=>c.kind==='qa' && c.after!=null && (c.severity==='hard'||review.constraints.contractRules.includes(c.rule))));
      if (errors.length) {
        filter.value='';render();
        const first=errors[0];
        status.textContent=`请修正 ${errors.length} 条后再采用。${first.key}：${checked[first.key].cards.filter(c=>c.kind==='qa'&&c.after!=null).map(c=>c.title).join('；')}`;
        for (const r of errors) if (r.area?.isConnected) {
          r.area.setAttribute('aria-invalid','true');r.area.setAttribute('aria-describedby',r.feedback.id);
          r.feedback.textContent=checked[r.key].cards.filter(c=>c.kind==='qa'&&c.after!=null).map(c=>c.title).join('；');
        }
        first.area?.focus();return;
      }
      const patches=batch.map(r=>{
        qaCache.set(JSON.stringify([r.key,r.text]),checked[r.key]);
        const scene=r.ref.scene.id;
        const choice=r.text===r.ref.entry.after && (!review.pr || r.ref.entry.proposal && !r.ref.entry.proposal.blocked)?'new':{kind:'custom',base:'new',text:r.text};
        return ['choices',r.key,choicesFor(scene)[r.key]||null,choice,scene];
      });
      change(`关联译文 · ${group} · ${batch.length} 条`,withRechecks(patches),true,'关联统一');
    } catch(e) {status.textContent=e.message;} finally {update();}
  }
  filter.onchange=render;
  if (link) {
    list.append(element("p","",link.note),makeCitation(review.constraints.documents[link.doc]));
    if (link.exact && !offline) {
      const copy = button("将本句填入同组可编辑项", () => {
        const origin = rows.find(r=>r.key===current);
        if (!origin?.text) return;
        for (const r of rows) {
          if (protectedRow(r) || (r!==origin && (r.selected || choicesFor(r.ref.scene.id)[r.key]))) continue;
          r.text=origin.text; r.selected=true;
        }
        filter.value="";render();status.textContent="已填入，核对勾选项后点击采用。";
      });
      list.append(copy);
    }
  }
  list.append(label,element('p','','逐条核对，修改会勾选该句。切换译法筛选会保留已勾选项。'),apply,status,results);
  render();
}

export {
  indexRelated,
  relatedTranslations,
  sceneLinks,
};
