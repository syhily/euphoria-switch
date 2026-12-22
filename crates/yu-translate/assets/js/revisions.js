import { currentText } from './inspector.js';
import { locate, sourceLink } from './notebook.js';
import { $, button, change, element, makeCitation, patch, review, state } from './review.js';
import { dynamicAddresses } from './workbench.js';

function revisionList() {
  const panel=$('rule-review');
  const rows=Object.entries(state.ruleReview);
  panel.hidden=!rows.length;
  if (!rows.length) return;
  const scenes=new Set(rows.map(([,delta])=>delta.scene));
  panel.querySelector('summary').textContent=`规范变更 · ${scenes.size} 组 ${rows.length} 条`;
  const filter=$('revision-filter');
  function draw() {
    const list=$('revision-items');
    list.replaceChildren();
    if (!panel.open) return;
    const matches=rows.filter(([,d])=>!filter.value || filter.value===d.status);
    if (!matches.length) list.append(element('p','','此类已核完'));
    let index=0;
    function more() {
      for (const [key,d] of matches.slice(index,index+30)) list.append(button(`${d.status} · ${key}`,()=>locate(key)));
      index+=30;
      if (index<matches.length) {
        const next=button(`再显示 ${Math.min(30,matches.length-index)} 条`,()=>{next.remove();more();});
        list.append(next);
      }
    }
    more();
  }
  panel.ontoggle=filter.onchange=draw;
  draw();
}

function revisionDetails(body,entry,paragraph) {
  const key=entry.key;
  const delta=state.ruleReview[key];
  if (delta) {
    const details=element('details','related');
    details.append(element('summary','warning',`规范变更 · 重开时${delta.status}`));
    for (const [label,lines] of [['原规则',delta.before],['新规则',delta.after]]) {
      details.append(element('strong','',label));
      for (const line of lines.length?lines:['无']) details.append(element('p','',line));
    }
    details.append(button('确认已复核',()=>change('复核规范变更',[patch('ruleReview',key,null)])));
    body.append(details);
  }
  if (review.exampleWarnings[key]) body.append(element('p','warning',review.exampleWarnings[key]));
  const landing=review.landings?.[key];
  if (landing) body.append(element('span','','跨条落点 '),sourceLink(landing),element('p','',currentText(landing)));
  for (const address of entry.addresses||[]) {
    if (!address.prev) continue;
    const doc=review.constraints.documents[address.doc];
    const details=element('details','related');
    details.append(element('summary','',`称呼对读 · ${doc.title}`),sourceLink(address.prev),element('p','',currentText(address.prev)),makeCitation(doc));
    body.append(details);
  }
  if (paragraph.some(e=>e.slot)) {
    const details=element('details','related');
    details.append(element('summary','',`动态称呼 · ${dynamicAddresses().length} 种拼接预览`));
    for (const name of dynamicAddresses()) details.append(element('p','',paragraph.map(e=>(e.slot?name:'')+(currentText(e.key)??'')).join('')));
    body.append(details);
  }
}

export {
  revisionDetails,
  revisionList,
};
