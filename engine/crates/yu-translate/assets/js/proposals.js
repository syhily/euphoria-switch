function willCommit(choice) {
  return Boolean(choice) && !(review.pr?.target==='local' && choice==='old' || review.pr?.target==='source' && choice==='new');
}

function proposalDetails(body, entry) {
  const change=entry.proposal;
  if (!change) return;
  const details=element('details','related');
  details.append(element('summary',change.blocked?'warning':'',`${change.status} · 查看共同祖先与两稿`));
  for (const [title,text] of [['共同祖先',change.ancestor],['当前主稿',entry.before],['PR 建议',entry.after]]) {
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
  Object.assign(columnNames,{old:'本地主稿',new:'PR 建议',head:source?'PR HEAD':'本地 HEAD'});
  viewColumns.proposal=['jp','human','old','new'];
  $('view').prepend(new Option('PR 四稿对照','proposal'));
  review.constraints.modes.push({id:'proposal',description:'日文、真人、本地、PR · O 保留主稿，P 采用 PR。双方修改的句子须逐条判断。'});
  if (!review.resume.reviewMode) state.reviewMode='proposal';
  if (review.resume.continuousReading !== true) state.diffOnly=false;
  state.continuousReading=true;
  const link=$('pr-link');
  link.hidden=false;link.href=pr.url;
  link.textContent=`PR #${pr.number} · ${pr.title}`;
  $('scene-old').textContent='剩余保留主稿';
  $('scene-new').textContent='剩余采用 PR';
  $('finish').hidden=true;
  $('apply-button').hidden=source||feedback;
  $('commit-review').textContent=source?'提交并推送 PR':'提交到本地 Git';
  $('commit-context').textContent=feedback?'仅发表 GitHub Review':source?`推送到 ${pr.repository}:${pr.headRefName}`:'仅写入本地 · 保留主稿的条目不进入提交';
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
  summary.append(element('p','',`采用本地契约 · ${pr.headRefOid.slice(0,9)}`),excluded);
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
