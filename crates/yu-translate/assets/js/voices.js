import { guideText, lineLink } from './guidance.js';
import { corpusIndex, recipient } from './inspector.js';
import { sourceLink } from './notebook.js';
import { element, library, makeCitation, review, state } from './review.js';

function voicePanel(scene, entry = null) {
  const panel = element('section','voice-guide');
  const title = entry ? '本句声线' : '本场声线';
  panel.setAttribute('aria-label',title);
  panel.append(element(entry ? 'strong' : 'h3','',title));
  const docs = review.constraints.documents;
  const hits = new Set(entry?.constraints.filter(c => c.kind === 'voice').map(c => c.doc));
  const guides = scene.voiceGuides.filter(g => !entry || entry.characters.includes(g.character) || g.cases.some(id => hits.has(id)));
  for (const guide of guides) {
    const profile = docs[guide.doc];
    const notes = guide.cases.map(id => docs[id]);
    const matches = notes.filter(doc => hits.has(doc.id));
    const voice = element('details','guide-card');
    voice.dataset.character = guide.character;
    voice.open = Boolean(entry || notes.length || state.reviewMode === 'voice');
    const summary = element('summary');
    summary.append(element('strong','',guide.character));
    if (profile) summary.append(` · ${profile.role}`);
    if (notes.length) summary.append(` · ${notes.length} 条判例`);
    voice.append(summary);
    const turns = notes.filter(doc => doc.category === '转折');
    if (entry) {
      const anchors=turns.flatMap(d=>d.keys).map(k=>library.entries.get(k)).filter(ref=>ref?.scene===scene).sort((a,b)=>a.index-b.index);
      const at=library.entries.get(entry.key).index;
      const prior=anchors.filter(r=>r.index<at).at(-1),next=anchors.find(r=>r.index>at);
      const line=element('p','',[scene.route,scene.stage,recipient(entry.key)&&'称呼对象：'+recipient(entry.key)].filter(Boolean).join(' · '));
      if(prior)line.append(' 上一转折 ',sourceLink(prior.entry.key));
      if(next)line.append(' 下一转折 ',sourceLink(next.entry.key));
      voice.append(line);
    }
    const visible = matches.length ? matches : turns.length ? turns : entry ? [] : notes.slice(0,1);
    for (const doc of visible) voice.append(voiceNote(scene,doc));
    voice.append(element('p','guide-habit',guide.summary));
    const rest = notes.filter(doc => !visible.includes(doc));
    if (rest.length) {
      const more = element('details');
      more.append(element('summary','',`本场其他判例 · ${rest.length}`));
      for (const doc of rest) more.append(voiceNote(scene,doc));
      voice.append(more);
    }
    if (profile || guide.examples.length) {
      const context = element('details');
      context.append(element('summary','',guide.examples.length ? `阶段变化与例句 · ${guide.examples.length}` : '阶段变化'));
      if (profile) context.append(element('p','',profile.arc),makeCitation(profile));
      const examples = element('ul','guide-examples');
      for (const example of guide.examples) {
        const item = element('li');
        item.append(element('blockquote','',example.text),element('span','',example.reason));
        for (const key of example.keys) if (corpusIndex.has(key)) item.append(sourceLink(key));
        examples.append(item);
      }
      if (examples.childElementCount) context.append(examples);
      voice.append(context);
    }
    panel.append(voice);
  }
  return panel;
}

function voiceNote(scene,doc) {
  const note = element('div','voice-note');
  const text = element('p');
  text.append(element('strong','',doc.category),guideText(doc));
  note.append(text);
  const links = element('div','guide-links');
  for (const key of doc.keys) {
    const ref = library.entries.get(key);
    if (ref?.scene === scene) links.append(lineLink(ref.entry));
    else links.append(sourceLink(key));
  }
  note.append(links,makeCitation(doc));
  return note;
}

function appendLineVoices(body,scene,entry) {
  if (entry.characters.length || entry.constraints.some(c => c.kind === 'voice')) {
    body.append(voicePanel(scene,entry));
  }
}

export {
  appendLineVoices,
  voicePanel,
};
