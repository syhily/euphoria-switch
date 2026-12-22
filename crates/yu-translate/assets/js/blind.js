import { setView } from './delivery.js';
import { readingTargets } from './reading.js';
import { baseLabel, button, choiceLabel, choicesFor, element, library, setChoices } from './review.js';
import { dynamicAddress } from './workbench.js';

const blindOrder=new Map();

function blindBase(entry,side) {
  const group=library.entries.get(entry.key).paragraph;
  if (!blindOrder.has(group)) blindOrder.set(group,crypto.getRandomValues(new Uint8Array(1))[0]%2);
  return (side==='a')!==Boolean(blindOrder.get(group))?'old':'new';
}

function blindInspector(body,scene,entry,group) {
  const key=entry.key;
  const choice=choicesFor(scene.id)[key];
  const jp=element('p','jp',group.map(e=>e.japanese).join(''));
  jp.lang='ja';body.append(jp);
  for (const side of ['a','b']) {
    const base=blindBase(entry,side);
    const title=side.toUpperCase();
    const line=element('p');
    for (const part of group) {
      const value=base==='old'?part.before:part.after;
      if (part.slot) line.append(dynamicAddress());
      line.append(element(part===entry?'mark':'span','',value??'（缺失）'));
    }
    body.append(element('strong','',choice?`${title} · ${baseLabel(base)}`:title),line);
    if (entry.initialChange && readingTargets.has(key)) body.append(button(`采用 ${title}`,()=>setChoices(scene,[key],base)));
  }
  if (choice) body.append(element('p','',choiceLabel(choice)),button('清除选择',()=>setChoices(scene,[key],null)));
  body.append(button('返回焦点校对',()=>setView('focus')));
}

export {
  blindBase,
  blindInspector,
};
