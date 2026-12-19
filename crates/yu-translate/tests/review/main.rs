use anyhow::Result;
use serde_json::Value;
use serde_json::json;
mod documents;
mod layout;
use std::fs;
use std::path::Path;

use yu_translate::review::storage::serialize;
use yu_translate::review::workflow::Review;
use yu_translate::review::*;
mod builds_full_and_changed_scenes_tests;
mod entry_signatures_match_the_tests;
mod guides_do_not_participate_in_tests;
mod pr_review_rejects_foreign_files_tests;
mod pr_sync_updates_main_and_pr_tests;
mod qa_and_encoding_tests;
const FILE: &str = "switch/translate/scenes/s1.jsonl";
struct Fixture {
    dir: tempfile::TempDir,
    opt: Options,
}
impl Fixture {
    fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let root = dir.path();
        for args in [
            vec!["init", "-q", "-b", "main"],
            vec!["config", "user.email", "review@example.com"],
            vec!["config", "user.name", "Review Test"],
            vec!["config", "commit.gpgSign", "false"],
        ] {
            git::text(root, &args)?;
        }
        let docs = root.join("docs/translate/contracts");
        fs::create_dir_all(&docs)?;
        fs::write(
            docs.join("scenes.md"),
            "## 分段索引\n### seg01\n| 场景 | H 行 | 主要说话人 | 样例 key |\n| --- | ---: | --- | --- |\n| s1 | 0 | 惠辅 | `word:s1:pc1` |\n",
        )?;
        fs::write(
            docs.join("glossary.md"),
            "## 游戏机制与播报\n| 解錠 | 解锁 |\n| 解錠者／個室 | 解锁者／单间。说明 |\n",
        )?;
        fs::write(
            docs.join("decisions.md"),
            "## 机制\n- s1:pc1–2 对照\n\n## 扫描提示词\n<!-- yu:table decisions.scan -->\n\n| 类别 | 类型 | 模式 | 提示 |\n| --- | --- | --- | --- |\n| idiom | 字面 | 言葉を失 | 说不出话 |\n\n<!-- yu:end -->\n",
        )?;
        fs::write(
            docs.join("examples.md"),
            "## 惠辅\n### 正例\n- `word:s1:pc1`\n  > 审定译法\n  —— 理由\n",
        )?;
        fs::create_dir_all(root.join(SCENES))?;
        fs::write(
            root.join(FILE).with_extension("jp.jsonl"),
            serialize(&[
                json!({"key":"word:s1:pc1","japanese":"解錠者"}),
                json!({"key":"word:s1:pc2","japanese":"個室"}),
            ]),
        )?;
        fs::write(
            root.join(FILE).with_extension("human.jsonl"),
            serialize(&[json!({"key":"word:s1:pc1","human":"旧人工"})]),
        )?;
        fs::write(root.join(FILE), rows(&[(1, "原甲"), (2, "原乙"), (3, "未变更")]))?;
        git::text(root, &["add", "."])?;
        git::text(root, &["commit", "-qm", "base"])?;
        fs::write(root.join(FILE), rows(&[(1, "审定译法"), (3, "未变更"), (4, "新增")]))?;
        let mut opt = Options::new(root.into());
        opt.partial_contracts = Some(checks_contract());
        opt.paths.push(SCENES.into());
        opt.output = root.join("target/page.html");
        Ok(Self { dir, opt })
    }
    fn root(&self) -> &Path {
        self.dir.path()
    }
    fn review(&self) -> Result<Review> {
        Review::build(self.opt.clone(), None)
    }
    fn file(&self) -> Vec<u8> {
        fs::read(self.root().join(FILE)).unwrap()
    }
}
fn checks_contract() -> String {
    fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/translate/contracts/checks.md"
    ))
    .unwrap()
}

fn load_index(root: &Path) -> Result<yu_translate::review::documents::Index> {
    yu_translate::review::documents::Index::load_partial(root, &checks_contract())
}

fn rows(pairs: &[(usize, &str)]) -> Vec<u8> {
    serialize(
        &pairs
            .iter()
            .map(|(pc, text)| json!({"key":format!("word:s1:pc{pc}"),"translation":text,"pc":pc}))
            .collect::<Vec<_>>(),
    )
}
fn public(review: &Review) -> Value {
    let page = std::str::from_utf8(&review.page).unwrap();
    serde_json::from_str(
        page.split_once("<script id=\"review-data\" type=\"application/json\">")
            .unwrap()
            .1
            .split_once("</script>")
            .unwrap()
            .0,
    )
    .unwrap()
}
fn request(r: &mut Review, route: &str, mut p: Value) -> Result<Value> {
    p["reviewId"] = json!(r.id);
    r.dispatch(route, p)
}
fn pick(r: &mut Review, choices: Value) -> Result<Value> {
    request(r, "apply", json!({"choices":{"s1":choices}}))
}
