import { currentText } from './inspector.js';
import { layoutReport } from './layout.js';
import { locate } from './notebook.js';
import { notesFor, openNotes, openRisks } from './proof.js';
import { hasTargetDelta, prTarget, targetHead } from './proposals.js';
import { downloadRecord } from './recovery.js';
import { button, choiceLabel, element, library, review, showPanel, state } from './review.js';

function deliveryRecord(blockers, pending) {
  const items=[];
  const target=prTarget();
  for (const [sid,choices] of Object.entries(state.choices)) {
    for (const [key,choice] of Object.entries(choices)) {
      const {entry,paragraph}=library.entries.get(key);
      const adopted=currentText(key);
      const included=review.pr?.target!=='feedback' && hasTargetDelta(entry,choice,target);
      const info=state.provenance[key];
      items.push({sid,key,paragraph:paragraph[0].key,included,source:info?.origin||choiceLabel(choice),at:info?.at,
        japanese:entry.japanese,head:targetHead(entry,target),before:entry.before,after:entry.after,adopted,
        rules:entry.constraints.map(c=>({id:c.ruleId||c.rule,doc:c.doc,title:c.title})),
        checks:state.checks[key],risks:openRisks(entry),confirmed:state.riskChecks[key],notes:notesFor(key)});
    }
  }
  const included=items.filter(i=>i.included);
  return {format:'yu-review-1',generatedAt:new Date().toISOString(),head:target==='source'?review.pr?.headRefOid:review.headCommit,base:review.baseCommit,
    pr:review.pr?.url,prHead:review.pr?.headRefOid,target,contracts:review.constraints.revisions,
    scenes:new Set(included.map(i=>i.sid)).size,paragraphs:new Set(included.map(i=>i.paragraph)).size,
    changes:included.length,blockers,pending,deferred:state.deferred,layout:layoutReport?.complete?layoutReport:null,items};
}

function recordPanel(blockers,pending) {
  const data=deliveryRecord(blockers,pending);
  const panel=element('details');
  panel.append(element('summary','',`交付摘要 · ${data.scenes} 场 / ${data.paragraphs} 段 / ${data.changes} 条拟改 · 已选 ${data.items.length} 条`));
  panel.append(button('导出审校记录 JSON',()=>downloadRecord('translation-review',deliveryRecord(blockers,pending))));
  const groups=new Map();
  function add(label,key) {
    if (!groups.has(label)) groups.set(label,new Set());
    groups.get(label).add(key);
  }
  for(const item of data.items) {
    add(item.included?item.source:'已选，未进入提交',item.key);
    if (item.risks.length) add('风险待核',item.key);
    if (openNotes(item.key).length) add('批注待办',item.key);
  }
  for(const key of Object.keys(data.deferred)) add('暂缓',key);
  if (data.layout) for(const issue of data.layout.issues) add('采用稿排版提示',issue.key);
  else panel.append(element('p','','采用稿排版尚未检查'));
  for(const [label,keys] of groups) {
    const group=element('details');
    group.append(element('summary','',`${label} · ${keys.size}`));
    group.ontoggle=()=>{
      if(!group.open || group.children.length>1) return;
      for (const key of keys) group.append(button(key,()=>{showPanel('toggle-write',false);locate(key);}));
    };
    panel.append(group);
  }
  return panel;
}

export {
  recordPanel,
};
