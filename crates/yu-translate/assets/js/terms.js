import { currentText } from './inspector.js';
import { sourceLink } from './notebook.js';
import { verdict } from './proof.js';
import { button, docFor, element, makeCitation, review } from './review.js';
import { originalCards } from './workbench.js';

function termGuide(node,entry,editor) {
  const cards=(originalCards.get(entry.key)||entry.constraints).filter(c=>c.source && c.level && c.level!=='hard' && entry.japanese.includes(c.source));
  if (!cards.length) return;
  const box=element('details','related term-guide');
  box.append(element('summary','',`术语依据 · ${[...new Set(cards.map(c=>c.source))].join('、')}`));
  const text=entry.japanese;
  const words=[...new Set(cards.map(c=>c.source))].sort((a,b)=>b.length-a.length);
  const jp=element('p','jp');jp.lang='ja';
  const targets=new Map();
  for (const card of cards) {
    const section=element('div');section.tabIndex=-1;
    targets.set(card.source,section);
    for(const rule of review.terms.filter(t=>t.source===card.source && t.doc!==card.doc)) section.append(element('small','',`默认：${rule.expected} · ${rule.doc}`));
    section.append(element('p','',`${card.title} · ${verdict(entry,card,currentText(entry.key))}`));
    if (card.reason && card.reason!=='—') section.append(element('p','',card.reason));
    const doc=docFor(card);
    if(doc) section.append(makeCitation(doc));
    const landing=review.landings?.[entry.key];
    if(landing && card.expected.startsWith('→')) section.append(sourceLink(landing),element('p','',currentText(landing)));
    if(editor && card.expected!=='-' && !card.expected.startsWith('→')) {
      for(const value of card.expected.split('／')) section.append(button(`插入「${value}」`,()=>{
        editor.setRangeText(value,editor.selectionStart,editor.selectionEnd,'end');
        editor.dispatchEvent(new Event('input'));editor.focus();
      }));
    }
    box.append(section);
  }
  for(let i=0;i<text.length;) {
    const word=words.find(w=>text.startsWith(w,i));
    if (word) {
      const b=button(word,()=>{box.open=true;targets.get(word).focus();});
      b.className='term-hit';jp.append(b);i+=word.length;
    } else {const c=String.fromCodePoint(text.codePointAt(i));jp.append(c);i+=c.length;}
  }
  if(editor) node.append(box);
  else {node.querySelector('.jp').replaceWith(jp);node.append(box);}
}

export {
  termGuide,
};
