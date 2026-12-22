use std::collections::BTreeMap;
use std::collections::BTreeSet;

use anyhow::Result;
use serde_json::Value;
use serde_json::json;

use crate::review::documents;
use crate::review::key;
use crate::review::model::Scene;
use crate::review::model::diff;
use crate::review::model::translation;

pub(super) fn view(
    scene: &Scene,
    docs: &documents::Index,
    meta: &documents::SceneInfo,
    first: Option<usize>,
    human: &BTreeMap<String, String>,
) -> Result<Value> {
    let sid = &scene.id;
    let num = sid.trim_start_matches('s').parse().unwrap_or(0);
    let heads: BTreeMap<_, _> = scene.head.iter().map(|row| (key(row), translation(row))).collect();
    let remote_heads: BTreeMap<_, _> = scene
        .remote
        .iter()
        .flatten()
        .map(|row| (key(row), translation(row)))
        .collect();
    let sample = scene
        .work
        .iter()
        .find(|r| key(r) == meta.sample_key)
        .and_then(translation)
        .unwrap_or("")
        .chars()
        .take(52)
        .collect::<String>();
    let addresses = docs.addresses(&scene.work, &scene.jp);
    let mut spoken = BTreeSet::new();
    let mut line = None;
    let mut characters = Vec::new();
    let mut entries = vec![];
    let mut count = 0;
    let mut summary = json!({"introduced":0,"fixed":0,"both":0,"review":0,"reference":0});
    for row in scene
        .work
        .iter()
        .chain(scene.base.iter().filter(|row| scene.pairs[key(row)].1.is_none()))
    {
        let k = key(row);
        let (a, b) = scene.pair(k)?;
        let old = a.and_then(translation);
        let new = b.and_then(translation);
        let offer = scene.offers.as_ref().and_then(|m| m.get(k));
        let changed = old != new || offer.is_some_and(|o| o.blocked);
        if changed {
            count += 1;
        }
        let this_line = row["line"].as_u64();
        if this_line.is_none() || this_line != line || b.is_none() {
            characters = docs.speaker_names(scene.jp.get(k).map_or("", String::as_str));
            if characters.is_empty() {
                characters = docs.speaker_names(new.or(old).unwrap_or(""));
            }
            spoken.extend(characters.iter().copied());
        }
        line = this_line;
        let cards = docs.cards(scene, k, old, new, true);
        for card in &cards {
            let label = card["status"].as_str().unwrap_or("");
            summary[label] = json!(summary[label].as_u64().unwrap_or(0) + 1);
        }
        let status = ["introduced", "both", "fixed", "review", "reference"]
            .into_iter()
            .find(|&s| cards.iter().any(|c| c["status"] == s));

        let global_line = first.zip(scene.pairs[k].1).map(|(start, index)| start + index);

        let mut entry = json!({
            "key": k, "pc": row["pc"], "line": row["line"], "globalLine": global_line,
            "proposal":offer.map(|o|&o.detail),"before": old, "after": new, "head": heads.get(k), "remoteHead": remote_heads.get(k), "changed": changed,
            "japanese": scene.jp.get(k).map_or("",String::as_str), "human":human.get(k),
            "addresses":addresses.get(k),"binding":docs.contract.bindings.expected(k,scene.jp.get(k).map_or("",String::as_str)),
            "characters":characters, "constraintStatus": status
        });
        entry["diff"] = diff(old, new);
        entry["constraints"] = Value::Array(cards);
        entries.push(entry);
    }
    let blocks:Vec<Value>=entries.chunks(25).enumerate().map(|(i,chunk)|json!({"id":format!("block-{}",i+1),"number":i+1,"startIndex":25*i,"endIndex":25*i+chunk.len()-1,"startKey":chunk[0]["key"],"endKey":chunk.last().map(|e| &e["key"]).cloned().unwrap_or(Value::Null),"changedCount":chunk.iter().filter(|e|e["changed"]==true).count()})).collect();
    let mut view = json!({
        "id":sid,"path":scene.path,"segment":meta.segment,"stage":docs.stage(num),"route":docs.route(num),
        "hLines":scene.h,"hReview":docs.is_h_scene(num),
        "emotional":docs.emotional(num) && !docs.is_h_scene(num),
        "speakers":&meta.speakers,"sample":sample,"sampleKey":meta.sample_key,"changeCount":count,"constraintSummary":summary,
        "guides":docs.guides(num),"decisionGuides":docs.references(sid),"voiceGuides":docs.voices(&meta.speakers, sid, &spoken),"blocks":blocks
    });
    view["entries"] = Value::Array(entries);
    Ok(view)
}
