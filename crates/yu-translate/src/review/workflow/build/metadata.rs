use std::collections::BTreeMap;
use std::collections::BTreeSet;

use anyhow::Result;
use serde_json::Value;
use serde_json::json;

use crate::review::Options;
use crate::review::documents;
use crate::review::model::Scene;

pub(crate) fn populate_review_metadata(
    corpus: &Value,
    docs: &documents::Index,
    last: Option<&Value>,
    opt: &Options,
    public: &mut Value,
    scenes: &BTreeMap<String, Scene>,
    skipped: &[String],
    views: Vec<Value>,
) -> Result<()> {
    public["constraints"] = docs.metadata();
    let mut related = BTreeMap::<&str, BTreeSet<&str>>::new();
    for row in corpus.as_array().unwrap().iter().filter(|r| !r[2].is_null()) {
        for group in docs.catalog.groups(row[1].as_str().unwrap()) {
            related.entry(group).or_default().insert(row[0].as_str().unwrap());
        }
    }
    for scene in scenes.values() {
        for (key, jp) in &scene.jp {
            for group in docs.catalog.groups(jp) {
                related.entry(group).or_default().insert(key);
            }
        }
    }
    let mut sites = BTreeMap::new();
    for scene in scenes.values() {
        for (k, jp) in &scene.jp {
            if k.starts_with("word:") {
                if let Some(name) = docs.contract.bindings.expected(k, jp) {
                    sites.entry(name).or_insert_with(|| docs.contract.bindings.sites(jp));
                }
            }
        }
    }
    for (target, origins) in &docs.catalog.landings {
        for (k, _) in origins {
            public["landings"][k] = json!(target);
        }
    }
    public["nameSites"] = json!(sites);
    public["sceneLinks"] = json!(docs.links);
    public["related"] = json!(related);
    let current = corpus
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .filter_map(|(i, r)| Some((r[0].as_str()?, (i, r[2].as_str()?))))
        .collect();
    public["exampleWarnings"] = json!(docs.examples_check(&current).1);
    public["corpus"] = corpus.clone();
    public["scenes"] = Value::Array(views);
    if let Some(pr) = &opt.pr {
        public["pr"] = pr.info.clone();
        public["pr"]["skipped"] = json!(skipped);
        let mut counts = BTreeMap::<&str, usize>::new();
        for offer in scenes
            .values()
            .filter_map(|s| s.offers.as_ref())
            .flat_map(|offers| offers.values())
        {
            *counts.entry(offer.detail["status"].as_str().unwrap()).or_default() += 1;
        }
        println!("PR #{} · {} · {counts:?}", pr.info["number"], opt.target.name());
        public["pr"]["counts"] = json!(counts);
    }
    if let Some(result) = last {
        public["lastCommit"] = json!(
            { "hash" : result["commit"], "local" : result["localCommit"], "source" :
            result["sourceCommit"], "message" : result["message"], "url" :
            result["commitUrl"], "target" : result["target"], }
        );
    }
    Ok(())
}
