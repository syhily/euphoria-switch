import { currentText, inspect } from './inspector.js';
import { locate } from './notebook.js';
import { preflight } from './quality.js';
import { $, button, offline, review } from './review.js';
import { dynamicAddresses, groupEntries, post, prefs } from './workbench.js';

let layoutReport=null;

function layoutSettings() {
  return {font:prefs.gameFont,width:prefs.gameWidth,height:prefs.gameHeight,size:prefs.gameSize,leading:Math.max(prefs.gameSize,prefs.gameLeading)};
}

function layoutItems(scene) {
  return groupEntries(scene.entries).flatMap(group=>{
    const names=group.some(e=>e.slot)&&dynamicAddresses().length?dynamicAddresses():[''];
    return names.map(name=>{
      const join=pick=>group.map(e=>(e.slot?name:'')+(pick(e)??'')).join('');
      return {key:group[0].key,name,text:join(e=>currentText(e.key)),before:join(e=>e.before)};
    });
  });
}

function resetLayout() {
  if (!layoutReport) return;
  layoutReport=null;
  $('layout-items').replaceChildren();
  $('layout-status').textContent='采用稿或排版参数已变更，请重新检查';
}

function bindLayout() {
  const scan=$('scan-layout'),status=$('layout-status'),list=$('layout-items');
  scan.disabled=offline;
  if(offline) status.textContent='请在本机服务中检查，或运行 yu-translate layout --check';
  scan.addEventListener('click',async()=>{
    const settings=layoutSettings();
    const report={settings,checked:0,issues:[]};
    layoutReport=report;
    scan.disabled=true;list.replaceChildren();
    const scenes=review.scenes.filter(s=>/^s\d+$/.test(s.id));
    try {
      for(let i=0;i<scenes.length;i+=10) {
        status.textContent=`检查中 · ${i} / ${scenes.length} 场`;
        const items=scenes.slice(i,i+10).flatMap(layoutItems);
        const result=await post('layout-check',{...settings,items});
        if(report!==layoutReport) return;
        report.checked+=result.checked;report.issues.push(...result.issues);
      }
      report.complete=true;
      if (!$('write-panel').hidden) preflight();
      status.textContent=`${settings.font} · ${report.checked} 种显示 · ${report.issues.length} 条提示 · 阻断 ${report.issues.filter(i=>i.hard).length}`;
      let offset=0;
      function more(){
        for (const issue of report.issues.slice(offset,offset+30)) {
          const b=button(`${issue.key} ${issue.name} · ${issue.messages.join('、')}`,()=>{locate(issue.key);inspect(issue.key,'preview');});
          if(issue.hard)b.className='warning';list.append(b);
        }
        offset+=30;
        if(offset<report.issues.length){const next=button('再看 30 条',()=>{next.remove();more();});list.append(next);}
      }
      more();
    } catch(e) {layoutReport=null;status.textContent=e.message;}
    finally {scan.disabled=false;}
  });
}

export {
  bindLayout,
  layoutReport,
  layoutSettings,
  resetLayout,
};
