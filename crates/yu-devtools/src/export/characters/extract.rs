use crate::export::group_arg_literals;
use crate::export::quoted_segments;
use crate::export::scenarios::decode_text;
use crate::export::scenarios::group_literals;
use crate::export::scenarios::window_payload;

pub(crate) struct CharacterExtractQuery<'a> {
    pub args: &'a [u8],
    pub variant: &'a str,
    pub table: &'a str,
    pub codec: yu_format::Codec,
    pub tunnel: Option<&'a yu_format::text::TunnelTable>,
    pub sid: u32,
    pub name_api: &'a str,
    pub mark_api: &'a str,
    pub match_arg: usize,
    pub name_arg: usize,
}

pub(crate) fn extract_character_rows(
    script: &yu_format::script::ystb::DecodedScript,
    params: CharacterExtractQuery<'_>,
) -> (Vec<[String; 8]>, Vec<[String; 5]>) {
    let CharacterExtractQuery {
        args,
        variant,
        table,
        codec,
        tunnel,
        sid,
        name_api,
        mark_api,
        match_arg,
        name_arg,
    } = params;
    let mut rows = Vec::new();
    let mut marks = Vec::new();
    let mut index = 0u32;
    let mut mark_order = 0u32;
    for (pc, group) in script.groups.iter().enumerate() {
        let labels = group_literals(group, args, codec, tunnel);
        let is_gosub = group.command.eq_ignore_ascii_case("GOSUB");
        let has_name = is_gosub && labels.iter().any(|text| text.eq_ignore_ascii_case(name_api));
        let has_mark =
            is_gosub && !mark_api.is_empty() && labels.iter().any(|text| text.eq_ignore_ascii_case(mark_api));
        if has_name {
            let params = group_arg_literals(group, args, codec, tunnel);
            let display = params.get(match_arg).cloned().flatten().unwrap_or_default();
            let name = params.get(name_arg).cloned().flatten().unwrap_or_default();
            if display.is_empty() {
                continue;
            }
            rows.push([
                variant.to_string(),
                table.to_string(),
                index.to_string(),
                display,
                name,
                sid.to_string(),
                pc.to_string(),
                codec.as_str().to_string(),
            ]);
            index += 1;
        } else if has_mark {
            let mark: Vec<String> = labels
                .into_iter()
                .filter(|text| !text.is_empty() && !text.eq_ignore_ascii_case(mark_api))
                .collect();
            for text in mark {
                marks.push([
                    variant.to_string(),
                    table.to_string(),
                    mark_order.to_string(),
                    codec.as_str().to_string(),
                    text,
                ]);
                mark_order += 1;
            }
        }
    }
    (rows, marks)
}

pub(crate) fn extract_choice_rows(
    group: &yu_format::script::ystb::Group,
    pc: usize,
    args: &[u8],
    codec: yu_format::Codec,
    tunnel: Option<&yu_format::text::TunnelTable>,
    sid: u32,
) -> Vec<[String; 5]> {
    if group.command.as_ref() != "GOSUB" {
        return Vec::new();
    }
    let label = group
        .windows
        .iter()
        .find(|window| window.bytes[4..8] != [0, 0, 0, 0])
        .and_then(|window| window_payload(&window.bytes, args))
        .and_then(|payload| quoted_segments(codec, payload).first().copied())
        .map_or_default(|bytes| decode_text(codec, tunnel, bytes).0);
    let upper = label.trim().to_ascii_uppercase();
    if upper != "ES.SEL.SET" && upper != "ES.CSEL.SET" {
        return Vec::new();
    }
    let mut rows = Vec::new();
    let mut arg = 0u32;
    for window in group.windows.iter().skip(1) {
        if window.bytes[4..8] == [0, 0, 0, 0] {
            continue;
        }
        if let Some(payload) = window_payload(&window.bytes, args)
            && let Some(raw) = quoted_segments(codec, payload).first()
        {
            let (text, _) = decode_text(codec, tunnel, raw);
            if !text.trim().is_empty() {
                rows.push([
                    sid.to_string(),
                    pc.to_string(),
                    arg.to_string(),
                    text,
                    codec.as_str().to_string(),
                ]);
            }
        }
        arg += 1;
    }
    rows
}
