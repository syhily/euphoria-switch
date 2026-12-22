import { locate, sourceLink } from './notebook.js';
import { sceneLinks } from './related.js';
import { $, button, element, makeCitation, review, sceneById, showPanel, state } from './review.js';
import { prefs } from './workbench.js';

const guideLabels = { key:'本场要点', emotion:'本场要点', stage:'阶段声线', sequence:'前后场连读', voice:'角色转折' };

const briefCache = new WeakMap();

function sceneGuides(scene) {
  if (!briefCache.has(scene)) {
    const docs = scene.guides.map(id => review.constraints.documents[id]);
    briefCache.set(scene, {
      docs,
      lead: docs[0],
      search: [...docs.map(doc => `${doc.title} ${doc.excerpt}`),
        ...scene.voiceGuides.flatMap(g => [g.character, ...g.cases.map(id => review.constraints.documents[id].excerpt)])
      ].join('\n').toLowerCase()
    });
  }
  return briefCache.get(scene);
}

function guideText(doc) {
  return doc.excerpt.replace(/^[-*] /gm,'').replace(/`([^`]+)`/g,'$1').replace(/\*\*([^*]+)\*\*/g,'$1');
}

function lineAddress(entry) {
  const labels = [];
  if (entry.globalLine != null) labels.push(`全稿 ${entry.globalLine}`);
  if (entry.line != null) labels.push(`场内 ${entry.line}`);
  labels.push(entry.pc == null ? entry.key : `pc${entry.pc}`);
  return labels.join(' · ');
}

function lineLabel(entry) {
  if (prefs.numbering === 'pc') return entry.pc == null ? entry.key : `pc${entry.pc}`;
  if (prefs.numbering !== 'local' && entry.globalLine != null) return `${entry.globalLine} 行`;
  if (entry.line != null) return `场内 ${entry.line} 行`;
  return entry.pc == null ? entry.key : `pc${entry.pc}`;
}

function lineLink(entry) {
  const line = lineLabel(entry);
  const pc = entry.pc == null ? entry.key : `pc${entry.pc}`;
  const link = button(line === pc ? pc : `${line} · ${pc}`, () => locate(entry.key));
  link.title = lineAddress(entry);
  return link;
}

function guideLinks(scene, doc) {
  const links = element('div','guide-links');
  if (doc.kind === 'sequence') {
    for (const sid of doc.scope.match(/s\d+/g) || []) {
      const target = sceneById.get(sid);
      if (target && target !== scene && target.entries.length) {
        links.append(button(`连读 ${sid}`, () => locate(target.entries[0].key)));
      }
    }
  }
  const matches = scene.entries.filter(entry => entry.constraints.some(card => card.doc === doc.id));
  for (const entry of matches) links.append(lineLink(entry));
  return links;
}

function renderBrief(scene) {
  const box = $('scene-brief');
  const {lead, docs} = sceneGuides(scene);
  const cold = state.reviewMode === 'cold';
  const show = !['cold','read','game','delivery'].includes(state.reviewMode);
  const keep = box.dataset.scene === scene.id && box.firstElementChild;
  const open = keep ? box.firstElementChild.open : true;
  box.replaceChildren();
  box.dataset.scene = scene.id;
  $('toggle-guide').textContent = docs.length && !cold ? `场景资料 · ${docs.length}` : '场景资料';
  const title = element('span','brief-title',lead && show ? lead.title : scene.stage);
  title.title = title.textContent;
  const number = element('strong','',scene.id);
  if (!lead || !show) {
    box.append(number,title);
    return;
  }
  const details = element('details','brief-focus');
  details.open = open;
  const summary = element('summary');
  summary.append(number,element('span','brief-label',guideLabels[lead.kind]),title);
  const content = element('div','brief-body');
  const links = guideLinks(scene,lead);
  links.append(element('small','',`${lead.path.split('/').pop()} · 第 ${lead.line} 行`));
  content.append(element('p','',guideText(lead)),links);
  const featured = scene.voiceGuides.filter(g => g.cases.length);
  if (featured.length && state.reviewMode !== 'voice') {
    const voices = element('div','guide-links');
    voices.append('本场声线');
    for (const guide of featured) {
      voices.append(button(guide.character, () => {
        showPanel('toggle-guide',true);
        const card = [...$('scene-constraint-content').querySelectorAll('.voice-guide > details')]
          .find(node => node.dataset.character === guide.character);
        if (card) {
          card.open = true;
          card.firstElementChild.focus();
          card.scrollIntoView({block:'center'});
        }
      }));
    }
    content.prepend(voices);
  }
  details.append(summary,content);
  box.append(details);
}

function appendSceneGuides(container,scene) {
  const {docs,lead} = sceneGuides(scene);
  const groups = new Map();
  for (const doc of docs) {
    if (doc === lead && $('scene-brief').querySelector('details[open]')) continue;
    const label = guideLabels[doc.kind];
    if (!groups.has(label)) groups.set(label,[]);
    groups.get(label).push(doc);
  }
  for (const [label,items] of groups) {
    const group = element('section','constraint-section');
    group.append(element('h3','',label));
    const grid = element('div','guide-grid');
    for (const doc of items) {
      const article = element('article','guide-card');
      article.append(element('h4','',`${doc.title} · ${doc.scope}`));
      article.append(element('p','',guideText(doc)),guideLinks(scene,doc),makeCitation(doc));
      grid.append(article);
    }
    group.append(grid);
    container.append(group);
  }
  if (state.reviewMode === 'cold') return;
  const refs = new Map();
  for (const entry of scene.entries) {
    for (const card of entry.constraints) {
      if (!['decision','example','link'].includes(card.kind)) continue;
      if (!refs.has(card.doc)) refs.set(card.doc,[]);
      refs.get(card.doc).push(entry);
    }
  }
  if (!refs.size) return;
  const index = element('details','guide-index');
  index.append(element('summary','',`逐句判例与例句 · ${refs.size}`));
  for (const [id, entries] of refs) {
    const doc = review.constraints.documents[id];
    const row = element('div','guide-links');
    row.append(element('span','',doc.title));
    if (doc.kind === 'link') {
      const link = sceneLinks.get(doc.title);
      row.append(element('small','',doc.excerpt));
      for (const key of link.keys) row.append(sourceLink(key));
    } else for (const entry of entries) row.append(lineLink(entry));
    index.append(row);
  }
  container.append(index);
}

function passGuidance(box) {
  const group = element('div','pass-guides');
  for (const id of review.constraints.passes) {
    const doc = review.constraints.documents[id];
    const detail = element('details');
    detail.append(element('summary','',doc.title),element('p','doc-excerpt',guideText(doc)),makeCitation(doc));
    group.append(detail);
  }
  if (group.childElementCount) box.append(group);
}

export {
  appendSceneGuides,
  guideLabels,
  guideText,
  lineAddress,
  lineLink,
  passGuidance,
  renderBrief,
  sceneGuides,
};
