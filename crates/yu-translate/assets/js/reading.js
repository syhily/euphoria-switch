let readingTargets = new Set();

function readingGroups(scene, targets) {
  readingTargets = new Set(targets.map(e=>e.key));
  const source = state.reviewMode==='delivery' && preview ? deliveryEntries(scene) : scene.entries;
  const groups = groupEntries(source);
  if (targets.length === source.length) return groups;
  const keep = new Set();
  groups.forEach((group,i)=>{
    if (!group.some(e=>readingTargets.has(e.key))) return;
    for (let n=i-1; n<=i+1; n++) keep.add(n);
  });
  return groups.filter((_,i)=>keep.has(i));
}

function queueEntries() {
  const scenes=state.activeBlock ? [sceneById.get(state.activeScene)] : filteredScenes();
  return scenes.flatMap(scene=>visibleEntries(scene).filter(e=>{
    if (state.finished[scene.id]) return false;
    if (state.constraintFilter==='deferred') return true;
    if (state.deferred[e.key] || state.locks[e.key]) return false;
    if (['risk','notes','flagged','unresolved','conflicts','layout'].includes(state.constraintFilter) || state.constraintFilter.startsWith('issue:')) return true;
    return e.changed && !choicesFor(scene.id)[e.key];
  }));
}

function pending(step=1) {
  const queue=queueEntries();
  const cursor=library.entries.get(selectedKey);
  const current=sceneById.get(state.activeScene);
  const position=cursor?.scene===current?cursor.order:current.entries.length?library.entries.get(current.entries[step>0?0:current.entries.length-1].key).order-step:0;
  const ordered=step>0?queue:queue.reverse();
  const next=ordered.find(e=>(library.entries.get(e.key).order-position)*step>0) || ordered.find(e=>e.key!==selectedKey);
  if (!next) {notify(queue.length?'当前范围只剩本句':'当前队列已处理完毕');return;}
  const scene=library.entries.get(next.key).scene;
  const tab=pinned && inspectTab;
  remember();
  if (scene!==current) selectScene(scene.id);
  if (state.reviewMode==='game' || !entryNodes.has(next.key)) {
    selectedKey=next.key;
    refreshEntries();
  }
  selectKey(next.key,true);
  if (state.reviewMode==='focus') inspect(next.key,'source');
  else if (tab) inspect(next.key,tab);
  else closeInspector();
  notify(`队列 ${queue.length} 条 · 暂缓 ${Object.keys(state.deferred).length} 条`);
}

function deferEntry(key) {
  if (!key || state.finished[state.activeScene] || state.locks[key]) return;
  const defer=!state.deferred[key];
  change(defer?'暂缓本句':'恢复本句',[patch('deferred',key,defer?new Date().toISOString():null)]);
  if (defer) pending();
}
