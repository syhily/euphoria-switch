import { contextWeight, sameRecipient, sourceBody, speakerOf, stageOf, strictTerms } from './inspector.js';
import { conflicts } from './notebook.js';
import { memoryAllowed, routeOf } from './proof.js';
import { choicesFor, finalText } from './review.js';
import { prefs } from './workbench.js';

class TranslationLibrary {
  constructor(corpus, scenes) {
    this.entries = new Map();
    this.byText = new Map();
    this.byBody = new Map();
    this.postings = new Map();
    this.similar = new Map();
    for (const scene of scenes) {
      for (const entry of scene.entries) this.entries.set(entry.key, { scene, entry });
    }
    for (const [key, text, current, history] of corpus) {
      if (!this.byText.has(text)) {
        this.byText.set(text, []);
        const body=sourceBody(text);
        if (!this.byBody.has(body)) this.byBody.set(body,new Set());
        if (body.length>=4) this.byBody.get(body).add(text);
      }
      this.byText.get(text).push({ key, current, history });
    }
    this.repeated = [...this.byText].filter(([, rows]) => rows.length > 1);
    for (const text of this.byText.keys()) {
      const grams = this.grams(text);
      if (!grams.size) continue;
      const candidate = { text, size: grams.size };
      for (const gram of grams) {
        if (!this.postings.has(gram)) this.postings.set(gram, []);
        this.postings.get(gram).push(candidate);
      }
    }
  }

  grams(text) {
    const clean = Array.from(text.normalize("NFKC").replace(/[\s…！？。、.?!「」『』―ー〜～]/g, ""));
    const grams = new Set();
    for (let i = 1; i < clean.length; i++) grams.add(clean[i - 1] + clean[i]);
    return grams;
  }

  neighbors(text) {
    if (this.similar.has(text)) return this.similar.get(text);
    const grams = this.grams(text);
    const overlap = new Map();
    for (const gram of grams) {
      for (const candidate of this.postings.get(gram) || []) {
        if (candidate.text === text || candidate.size * 2 < grams.size || candidate.size > grams.size * 2) continue;
        overlap.set(candidate, (overlap.get(candidate) || 0) + 1);
      }
    }
    const scores = [];
    for (const [candidate, count] of overlap) {
      const score = Math.round(200 * count / (candidate.size + grams.size));
      if (score >= 55 && (count >= 2 || score === 100)) scores.push([candidate.text, score]);
    }
    scores.sort((a, b) => b[1] - a[1]);
    const result = scores.slice(0, 4);
    this.similar.set(text, result);
    return result;
  }

  examples(text, key, state) {
    const matches = [];
    const add = (jp, score, source, cn, origin, rank) => {
      if (cn) matches.push({ jp, score, source, cn, origin, rank });
    };
    const candidates=new Map(this.neighbors(text));
    for (const other of this.byBody.get(sourceBody(text))||[]) candidates.set(other,98);
    candidates.set(text,100);
    for (const [jp, score] of candidates) {
      for (const row of this.byText.get(jp) || []) {
        if (row.key===key || !memoryAllowed(row.key)) continue;
        const prior = state.approved[row.key];
        if (prior && prior.jp === jp) add(jp, score, row.key, prior.cn, "审定译法", 0);
        if (prefs.memoryOrigin==='仅审定') continue;
        const ref = this.entries.get(row.key);
        if (ref && row.key !== key && ref.entry.japanese === jp && choicesFor(ref.scene.id)[row.key]) {
          add(jp, score, row.key, finalText(ref.scene, ref.entry), "本轮已选", 2);
        }
        if (ref?.entry.proposal && !ref.entry.proposal.blocked) add(jp,score,row.key,ref.entry.after,'PR 建议',5);
        if (row.current) add(jp,score,row.key,row.current,'主稿',3);
        for (const [label, cn] of row.history) {
          if (prefs.memoryOrigin==='排除旧人工稿' && label==='旧人工稿') continue;
          add(jp, score, row.key, cn, label, label === "定稿正例" ? 1 : label === "旧人工稿" ? 5 : 6);
        }
      }
    }
    for (const match of matches) {
      const sameSpeaker = speakerOf(key) && speakerOf(key) === speakerOf(match.source);
      const sameStage = stageOf(key) && stageOf(key) === stageOf(match.source);
      const near=contextWeight(key,match.source);
      match.kind=match.jp===text?'同句':sourceBody(match.jp)===sourceBody(text)?'去名签或注音匹配':`字面相似 ${match.score}%`;
      match.weight=near+(6-match.rank)*12+(match.score===98?2:0);
      match.context = [routeOf(match.source),speakerOf(match.source), stageOf(match.source), sameSpeaker && '同角色', sameStage && '同阶段',sameRecipient(key,match.source)&&'同一称呼对象',sourceBody(text).length<5 && '短句，先看语境'].filter(Boolean).join(' · ');
    }
    matches.sort((a, b) => Number(b.jp === text) - Number(a.jp === text) || b.weight - a.weight || b.score - a.score || a.rank - b.rank || Number(a.source === key) - Number(b.source === key));
    const unique = new Map();
    for (const match of matches) {
      const id = JSON.stringify([match.jp, match.cn]);
      if (!unique.has(id)) unique.set(id, match);
    }
    return [...unique.values()];
  }

  conflicts() {
    const result = [];
    for (const [jp, rows] of this.repeated) {
      const versions = new Map();
      for (const row of rows) {
        const ref = this.entries.get(row.key);
        const cn = ref && ref.entry.japanese === jp ? finalText(ref.scene, ref.entry) : row.current;
        if (cn == null) continue;
        if (!versions.has(cn)) versions.set(cn, []);
        versions.get(cn).push(row.key);
      }
      if (versions.size > 1) {
        const id = JSON.stringify([jp, [...versions].sort()]);
        const seen = new Set();
        const same = rows.some(row => {
          const name = speakerOf(row.key);
          if (!name) return false;
          const who = `${row.key.split(':')[1]}:${name}`;
          if (seen.has(who)) return true;
          seen.add(who);
          return false;
        });
        const priority = same || strictTerms.some(t => jp.includes(t)) ? '优先核对' : jp.length <= 6 ? '短句' : '一般';
        result.push({ jp, versions, id, priority });
      }
    }
    const rank = { '优先核对': 0, '一般': 1, '短句': 2 };
    return result.sort((a,b) => rank[a.priority] - rank[b.priority]);
  }
}

export {
  TranslationLibrary,
};
