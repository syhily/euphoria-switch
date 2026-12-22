import { currentText } from './inspector.js';
import { bookWrites } from './notebook.js';
import { $, busy, change, choicesFor, element, library, notify, offline, patch, review, state } from './review.js';
import { saveProject } from './workbench.js';

let syncFailure='';

function downloadRecord(name,data) {
  const link=element('a');
  link.download=name+'.json';
  link.href=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:'application/json'}));
  link.click();
  setTimeout(()=>URL.revokeObjectURL(link.href),1000);
}

function draftRecord() {
  const drafts=[];
  for (const [id,value] of Object.entries(state.drafts)) {
    const key=id.startsWith('note:')?id.slice(5):id.slice(0,id.lastIndexOf(':'));
    drafts.push({id,value,key,jp:library.entries.get(key)?.entry.japanese});
  }
  for (const ref of library.entries.values()) {
    const {scene,entry}=ref,choice=choicesFor(scene.id)[entry.key];
    if (!choice) continue;
    drafts.push({id:`${entry.key}:${choice.base||choice}`,key:entry.key,jp:entry.japanese,value:currentText(entry.key)});
  }
  return {format:'yu-drafts-1',head:review.headCommit,pr:review.pr?.url,drafts,notes:state.notes};
}

function importDrafts(record) {
  if (record?.format!=='yu-drafts-1'||!Array.isArray(record.drafts)||record.pr!==review.pr?.url) throw Error('恢复文件格式或 PR 不匹配');
  const patches=[],seen=new Set();
  for(const row of record.drafts) {
    const {key,jp,id,value}=row,ref=library.entries.get(key);
    if (!ref || ref.entry.japanese!==jp || !jp || state.locks[key] || state.finished[ref.scene.id] || seen.has(id) || state.drafts[id]!==undefined || choicesFor(ref.scene.id)[key]) continue;
    if (id===`note:${key}`) {
      if(typeof value?.body!=='string'||typeof value.kind!=='string'||typeof value.quote!=='string')continue;
    } else if (![`${key}:old`,`${key}:new`].includes(id)||typeof value!=='string') continue;
    seen.add(id);patches.push(patch('drafts',id,value));
  }
  if (patches.length) change('恢复草稿',patches);
  notify(`恢复 ${patches.length} 条草稿，跳过 ${record.drafts.length-patches.length} 条。请核对后采用。`);
  return patches.length;
}

function bindRecovery() {
  $('export-drafts').addEventListener('click',()=>downloadRecord('translation-drafts',draftRecord()));
  $('import-drafts').addEventListener('change',async event=>{
    const input=event.target,file=input.files[0];
    if (!file) return;
    try {importDrafts(JSON.parse(await file.text()));} catch(e) {notify(e.message,true);} finally {input.value='';}
  });
  $('retry-sync').addEventListener('click',()=>saveProject(true));
  window.addEventListener('beforeunload',event=>{
    if (!offline && (busy || syncFailure || state.bookError || bookWrites || syncPending)) {event.preventDefault();event.returnValue=true;}
  });
}

let syncPending=0;

function requireSync() {
  if(syncFailure || state.bookError) throw Error('保存失败，请在回写面板重试或导出草稿');
}

function setSyncFailure(value) {
  syncFailure = value;
}

function setSyncPending(value) {
  syncPending = value;
}

export {
  bindRecovery,
  downloadRecord,
  requireSync,
  setSyncFailure,
  setSyncPending,
  syncPending,
};
