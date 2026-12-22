import { currentText } from './inspector.js';
import { baseLabel, button, element, library } from './review.js';
import { dynamicAddress } from './workbench.js';

function fusionEditor(body,entry,base,target) {
  if (!entry.diff || entry.before==null || entry.after==null) return;
  const box=element('details','related fusion');
  const parts=entry.diff.map(([op,a,b,c,d])=>({op,old:Array.from(entry.before).slice(a,b).join(''),new:Array.from(entry.after).slice(c,d).join('')}));
  const changes=parts.filter(p=>p.op!=='equal');
  box.append(element('summary','',`逐处融合 · ${changes.length} 处差异`));
  const preview=element('p','merged');
  const render=()=>{
    const text=parts.map(p=>p[p.check?.checked?'new':'old']).join('');
    preview.textContent=library.entries.get(entry.key).paragraph.map(e=>(e.slot?dynamicAddress():'')+(e===entry?text:currentText(e.key)??'')).join('');
    return text;
  };
  for (const [i,p] of changes.entries()) {
    const label=element('label');
    const check=p.check=element('input');check.type='checkbox';check.checked=base==='new';
    check.id=`fusion-${i}`;label.htmlFor=check.id;
    check.addEventListener('change',render);
    label.append(check,` ${i+1}. `,element('del','',p.old||'∅'),' → ',element('ins','',p.new||'∅'));
    box.append(label);
  }
  render();
  const prior=[];
  const undo=button('撤销填入',()=>{delete target.dataset.fused;target.value=prior.pop();undo.disabled=!prior.length;target.dispatchEvent(new Event('input'));});
  undo.disabled=true;
  const fill=button('填入编辑框',()=>{
    const text=render();
    if (text===target.value) return;
    prior.push(target.value);undo.disabled=false;
    target.dataset.fused='true';target.value=text;target.dispatchEvent(new Event('input'));target.focus();
  });
  box.append(element('small','',`勾选取${baseLabel('new')}，取消取${baseLabel('old')}。∅ 表示空。`),preview,fill,undo);
  body.append(box);
}

export {
  fusionEditor,
};
