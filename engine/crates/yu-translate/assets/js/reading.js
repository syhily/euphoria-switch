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
