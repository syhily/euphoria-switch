import { columnNames, previewRequest, setPreview, setPreviewRequest, viewColumns } from './delivery.js';
import { currentText } from './inspector.js';
import { allNotes, notePending } from './proof.js';
import { $, applyFilters, button, choicesFor, element, library, offline, refreshEntries, review, saveState, state } from './review.js';
import { post } from './workbench.js';

function prTarget() {
  if (!review.pr) return 'local';
  if (review.pr.target === 'feedback') return 'feedback';
  if (state.prTarget && ['sync', 'local', 'source'].includes(state.prTarget)) return state.prTarget;
  return ['sync', 'local', 'source'].includes(review.pr.target) ? review.pr.target : 'sync';
}

function targetHead(entry, target = prTarget()) {
  return target === 'source' ? entry.remoteHead : entry.head;
}

function willCommit(choice, target = prTarget()) {
  if (!choice) return false;
  if (!review.pr) return true;
  if (target === 'sync') return true;
  return !(target === 'local' && choice === 'old' || target === 'source' && choice === 'new');
}

function hasTargetDelta(entry, choice, target = prTarget()) {
  if (!choice) return false;
  if (review.pr && target === 'sync') {
    const text = currentText(entry.key);
    return (willCommit(choice, 'local') && text !== entry.head)
      || (willCommit(choice, 'source') && text !== entry.remoteHead);
  }
  return willCommit(choice, target) && currentText(entry.key) !== targetHead(entry, target);
}

function proposalDeltaCount(target) {
  let count = 0;
  for (const scene of review.scenes) for (const entry of scene.entries) {
    const choice = choicesFor(scene.id)[entry.key];
    if (hasTargetDelta(entry, choice, target)) count++;
  }
  return count;
}

function proposalDeltaCounts() {
  return { local: proposalDeltaCount('local'), source: proposalDeltaCount('source') };
}

function updateProposalTarget() {
  if (!review.pr || review.pr.target === 'feedback') return;
  const target = prTarget();
  const base = review.pr.baseRefName;
  const source = target === 'source';
  const sync = target === 'sync';
  const counts = proposalDeltaCounts();
  columnNames.head = source ? 'PR HEAD' : `${base} HEAD`;
  $('commit-review').textContent = sync ? `同步到 ${base} 与 PR` : source ? '提交更新到 PR' : `提交采用到 ${base}`;
  $('preview-commit').textContent = sync ? '预览同步提交稿' : source ? '预览 PR 提交稿' : `预览 ${base} 提交稿`;
  $('commit-context').textContent = sync
    ? `同时更新本地 ${base}（${counts.local} 条拟改：采纳与手改）并推送 ${review.pr.repository}:${review.pr.headRefName}（${counts.source} 条拟改：手改与丢弃），完成后自动刷新审校页`
    : source
      ? `仅推送到 ${review.pr.repository}:${review.pr.headRefName} · ${counts.source} 条拟改 · 保留主稿和手改稿写入 PR，完成后自动刷新审校页`
      : `仅提交到本地 ${base} 分支 · ${counts.local} 条拟改 · 采用 PR 和手改稿进入提交，完成后自动刷新审校页`;
  for (const radio of document.querySelectorAll('input[name="pr-target"]')) radio.checked = radio.value === target;
}

function proposalDetails(body, entry) {
  const change=entry.proposal;
  if (!change) return;
  const details=element('details','related');
  details.append(element('summary',change.blocked?'warning':'',`${change.status} · 查看整份 PR 修改前与两稿`));
  for (const [title,text] of [['PR 修改前（整体基准）',change.ancestor],['当前主稿',entry.before],['PR 建议',entry.after]]) {
    details.append(element('small','',title),element('p','',text??'缺失'));
  }
  if (change.blocked) {
    details.open=true;
    details.append(element('p','warning','坐标或原文有变化，请人工核对。禁止直接采用 PR。'));
    if (change.source) details.append(element('p','jp',change.source));
  }
  body.append(details);
}

function bindProposal() {
  const pr=review.pr;
  if (!pr) return;
  const source=pr.target==='source';
  const feedback=pr.target==='feedback';
  Object.assign(columnNames,{old:`${pr.baseRefName} 主稿 / Discard`,new:'PR 建议 / 采用',result:'最终改动',head:`${pr.baseRefName} HEAD`});
  viewColumns.proposal=['jp','old','new','result'];
  $('view').prepend(new Option('PR 四稿对照','proposal'));
  review.constraints.modes.push({id:'proposal',description:`日文、主稿、PR、最终改动 · O 保留主稿（同步时去掉 PR 改动），P 采用 PR，双击译文手改；「最终改动」列实时展示选定与手改结果。`});
  if (!review.resume.reviewMode) state.reviewMode='proposal';
  if (review.resume.continuousReading !== true) state.diffOnly=false;
  state.continuousReading=true;
  const link=$('pr-link');
  $('review-title').hidden=true;
  link.hidden=false;link.href=pr.url;
  link.textContent=`PR #${pr.number} · ${pr.title}`;
  link.title=pr.title;
  $('scene-old').textContent='剩余丢弃 PR 改动';
  $('scene-new').textContent='剩余采用 PR';
  $('finish').hidden=true;
  $('finish-help').hidden=true;
  $('apply-button').hidden=source||feedback;
  if (pr.target==='sync' && !state.prTargetV2) {
    state.prTarget='sync';
  } else if (!state.prTarget || !['sync','local','source'].includes(state.prTarget)) {
    state.prTarget=['sync','local','source'].includes(review.lastCommit?.target) ? review.lastCommit.target : (['sync','local','source'].includes(pr.target) ? pr.target : 'sync');
  }
  if (!feedback) {
    const destinations=element('fieldset','pr-destinations');
    destinations.append(element('legend','','提交方式'));
    for (const [value,label] of [['sync',`同步 ${pr.baseRefName} 与 PR`],['local',`仅采用到 ${pr.baseRefName}`],['source','仅更新 PR 分支']]) {
      const radio=element('input');
      radio.type='radio';radio.name='pr-target';radio.value=value;
      const text=element('label');
      text.append(radio,document.createTextNode(` ${label}`));
      radio.onchange=()=>{
        state.prTarget=value;
        state.prTargetV2=true;
        setPreviewRequest(previewRequest + 1);setPreview(null);
        if (state.reviewMode==='delivery') state.reviewMode='proposal';
        saveState();updateProposalTarget();refreshEntries();
      };
      destinations.append(text);
    }
    $('commit-review').before(destinations);
    updateProposalTarget();
  } else {
    $('commit-context').textContent='仅发表 GitHub Review';
  }
  const summary=element('details','filters');
  summary.append(element('summary','',`PR #${pr.number} · ${pr.manuscripts.length} 个译稿文件`));
  for (const [status,count] of Object.entries(pr.counts)) {
    const id='pr:'+status;
    $('constraint-filter').append(new Option(status,id));
    summary.append(button(`${status} · ${count}`,()=>{
      state.full=true;$('workspace-mode').value='full';state.constraintFilter=id;
      state.query=$('search').value='';state.activeBlock=null;state.diffOnly=false;state.category=state.stage='all';state.reviewMode='proposal';
      applyFilters();
    }));
  }
  const excluded=element('details');
  const skipped=[...pr.excluded,...pr.skipped];
  excluded.append(element('summary','',`排除的文件及条目 · ${skipped.length}`));
  for (const path of skipped) excluded.append(element('p','',path));
  summary.append(element('p','','采用本地契约 · 按整份 PR 的最新快照审校'),excluded);
  $('rule-review').before(summary);
  if (!feedback) return;
  $('commit-review').parentElement.hidden=true;
  $('preview-commit').hidden=true;
  const form=element('div','pr-feedback');
  const event=element('select');event.setAttribute('aria-label','审校结论');
  for (const [id,label] of [['COMMENT','评论'],['REQUEST_CHANGES','请求修改'],['APPROVE','批准整个 PR']]) event.append(new Option(label,id));
  const body=element('textarea');body.rows=6;body.setAttribute('aria-label','发送到 GitHub 的正文');
  const status=element('p');status.setAttribute('role','status');
  const fill=button('附上待处理批注',()=>{
    const notes=allNotes().filter(([k,n])=>library.entries.get(k)?.entry.proposal && notePending(k,n));
    body.value=[body.value,...notes.map(([k,n])=>`- \`${k}\`：${n.body}`)].filter(Boolean).join('\n');
  });
  const sendReview=button('发表到 GitHub',async()=>{
    if (!body.value.trim() || !confirm(`确认在 ${pr.url} 发表“${event.selectedOptions[0].text}”？\n\n${body.value}`)) return;
    sendReview.disabled=true;
    try {
      const result=await post('feedback',{body:body.value,event:event.value});
      status.textContent=`已发表 · ${result.url}`;
    } catch(e) {status.textContent=e.message;sendReview.disabled=false;}
  });
  sendReview.disabled=offline;
  form.append(event,fill,body,element('small','',`审校结论适用于整个 PR，包括 ${pr.excluded.length} 个范围外文件。仅发送以上正文。`),sendReview,status);
  $('preflight').before(form);
}

export {
  bindProposal,
  hasTargetDelta,
  prTarget,
  proposalDeltaCounts,
  proposalDetails,
  targetHead,
  updateProposalTarget,
  willCommit,
};
