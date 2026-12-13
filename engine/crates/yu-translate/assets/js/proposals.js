function prTarget() {
  return review.pr && state.prTarget ? state.prTarget : review.pr?.target === 'source' ? 'source' : 'local';
}

function targetHead(entry, target = prTarget()) {
  return target === 'source' ? entry.remoteHead : entry.head;
}

function willCommit(choice, target = prTarget()) {
  return Boolean(choice) && !(target === 'local' && choice === 'old' || target === 'source' && choice === 'new');
}

function proposalDeltaCount(target) {
  let count = 0;
  for (const scene of review.scenes) for (const entry of scene.entries) {
    const choice = choicesFor(scene.id)[entry.key];
    if (willCommit(choice, target) && currentText(entry.key) !== targetHead(entry, target)) count++;
  }
  return count;
}

function updateProposalTarget() {
  if (!review.pr || review.pr.target === 'feedback') return;
  const target = prTarget();
  const base = review.pr.baseRefName;
  const source = target === 'source';
  columnNames.head = source ? 'PR HEAD' : `${base} HEAD`;
  $('commit-review').textContent = source ? '提交 Discard 到 PR' : `提交采用到 ${base}`;
  $('preview-commit').textContent = source ? '预览 PR Discard 提交' : `预览 ${base} 提交稿`;
  const count = proposalDeltaCount(target);
  $('commit-context').textContent = source
    ? `推送到 ${review.pr.repository}:${review.pr.headRefName} · ${count} 条拟改 · 保留主稿会 Discard 对应 PR 改动`
    : `提交到本地 ${base} 分支 · ${count} 条拟改 · 采用 PR 和手改稿进入提交`;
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
  Object.assign(columnNames,{old:`${pr.baseRefName} 主稿 / Discard`,new:'PR 建议 / 采用',head:`${pr.baseRefName} HEAD`});
  viewColumns.proposal=['jp','human','old','new'];
  $('view').prepend(new Option('PR 四稿对照','proposal'));
  review.constraints.modes.push({id:'proposal',description:`日文、真人、本地、PR · O 保留主稿（可 Discard 到 PR），P 采用 PR（可提交到 ${pr.baseRefName}）。双方修改的句子须逐条判断。`});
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
  $('apply-button').hidden=source||feedback;
  if (!state.prTarget || !['local','source'].includes(state.prTarget)) {
    state.prTarget=review.lastCommit?.target || (source ? 'source' : 'local');
  }
  if (!feedback) {
    const destinations=element('fieldset','pr-destinations');
    destinations.append(element('legend','','提交目的地'));
    for (const [value,label] of [['local',`采用到 ${pr.baseRefName}`],['source','Discard 到 PR']]) {
      const radio=element('input');
      radio.type='radio';radio.name='pr-target';radio.value=value;
      const text=element('label');
      text.append(radio,document.createTextNode(` ${label}`));
      radio.onchange=()=>{
        state.prTarget=value;
        previewRequest++;preview=null;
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
