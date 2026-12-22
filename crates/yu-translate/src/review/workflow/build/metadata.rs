use std::collections::BTreeMap;
use std::collections::BTreeSet;

use serde_json::Value;
use serde_json::json;

use crate::review::Options;
use crate::review::documents;
use crate::review::model::Scene;

pub(crate) struct ReviewMetadataInput<'a> {
    pub corpus: &'a Value,
    pub docs: &'a documents::Index,
    pub last: Option<&'a Value>,
    pub opt: &'a Options,
    pub public: &'a mut Value,
    pub scenes: &'a BTreeMap<String, Scene>,
    pub skipped: &'a [String],
    pub views: Vec<Value>,
}

pub(crate) fn populate_review_metadata(input: ReviewMetadataInput<'_>) {
    let ReviewMetadataInput {
        corpus,
        docs,
        last,
        opt,
        public,
        scenes,
        skipped,
        views,
    } = input;
    public["constraints"] = docs.metadata();
    let mut related = BTreeMap::<&str, BTreeSet<&str>>::new();
    if let Some(rows) = corpus.as_array() {
        for row in rows.iter().filter(|r| !r[2].is_null()) {
            if let (Some(doc), Some(text)) = (row[1].as_str(), row[0].as_str()) {
                for group in docs.catalog.groups(doc) {
                    related.entry(group).or_default().insert(text);
                }
            }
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
            if k.starts_with("word:")
                && let Some(name) = docs.contract.bindings.expected(k, jp)
            {
                sites.entry(name).or_insert_with(|| docs.contract.bindings.sites(jp));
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
        .into_iter()
        .flatten()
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
            *counts.entry(offer.detail["status"].as_str().unwrap_or("")).or_default() += 1;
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
}
