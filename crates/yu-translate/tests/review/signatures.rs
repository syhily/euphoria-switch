use serde_json::Value;
use serde_json::json;

#[test]
fn entry_signatures_match_the_legacy_canonical_form() {
    use yu_translate::review::storage::canonical;
    use yu_translate::review::storage::signature;

    let key = "word:s1:pc1";
    let row =
        |text: &str, pc: Value| json!({"key":key,"translation":text,"pc":pc,"line":1,"script_id":3,"source":null});
    let tricky = "「引号\"\\\t\r\n\u{1}\u{1f}\u{7f}中文😀€\u{2028}\u{feff}";
    for (before, after, jp, offer) in [
        (Some(row("原甲", json!(1))), None, Some("解錠者"), None),
        (
            Some(row(tricky, json!(-3))),
            Some(row("审定\u{3000}译法", json!(1.5))),
            None,
            Some(json!({"status":"PR 修改","ancestor":tricky,"blocked":false,"source":null})),
        ),
        (
            None,
            Some(json!({"nested":[1,2.5,true,false,null,{"a":"b"}],"list":[]})),
            Some(""),
            Some(json!([[1,2],{"x":"y"}])),
        ),
    ] {
        let mut item = json!([{"key":key,"before":before,"after":after},jp]);
        if let Some(detail) = &offer {
            item.as_array_mut().unwrap().push(detail.clone());
        }
        assert_eq!(
            signature(key, before.as_ref(), after.as_ref(), jp, offer.as_ref(),),
            canonical(&item, true),
        );
    }
}
