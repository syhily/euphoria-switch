pub(super) fn fold_dead_shadows(glsl: &mut String) {
    const SOFT: &str = ".soft_shadow_size;";
    const FLAG: &str = "_LIGHT_FLAGS_SHADOWS_ENABLED_BIT";
    if !glsl.contains(SOFT) && !glsl.contains(FLAG) {
        return;
    }
    let mut out = String::with_capacity(glsl.len());
    for line in glsl.split_inclusive('\n') {
        let body = line.trim_end_matches('\n');
        let trimmed = body.trim_start();

        if trimmed.starts_with("float ") && trimmed.ends_with(SOFT) {
            if let Some(eq) = body.find(" = ") {
                out.push_str(&body[..eq]);
                out.push_str(" = 0.0;");
                out.push_str(&line[body.len()..]);
                continue;
            }
        }

        let mut rest = body.to_string();
        if !trimmed.starts_with("const ") {
            while let Some(at) = rest.find(FLAG) {
                let Some(open) = rest[..at].rfind("((_e") else {
                    break;
                };
                let Some(close) = rest[at..].find(") != 0u)").map(|c| at + c + ") != 0u)".len()) else {
                    break;
                };
                rest.replace_range(open..close, "false");
            }
        }
        out.push_str(&rest);
        out.push_str(&line[body.len()..]);
    }
    *glsl = out;
}

pub(super) fn drop_shadow_lod(glsl: &mut String) {
    const EXT: &str = "#extension GL_EXT_texture_shadow_lod : require\n";
    if !glsl.contains(EXT) {
        return;
    }
    *glsl = glsl.replace(EXT, "");
    let mut shadows = Vec::new();
    for kind in ["sampler2DArrayShadow ", "samplerCubeArrayShadow ", "samplerCubeShadow "] {
        let mut from = 0;
        while let Some(i) = glsl[from..].find(kind).map(|i| i + from) {
            let name: String = glsl[i + kind.len()..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() {
                shadows.push(name);
            }
            from = i + kind.len();
        }
    }
    for (call, plain, level_from_end) in [
        ("textureLodOffset(", "textureOffset(", 1),
        ("textureLod(", "texture(", 0),
    ] {
        let mut from = 0;
        while let Some(i) = glsl[from..].find(call).map(|i| i + from) {
            let args = i + call.len();
            let first: String = glsl[args..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !shadows.contains(&first) {
                from = args;
                continue;
            }

            let (mut depth, mut commas, mut end) = (0i32, Vec::new(), None);
            for (k, c) in glsl[args..].char_indices() {
                match c {
                    '(' | '[' => depth += 1,
                    ')' | ']' if depth > 0 => depth -= 1,
                    ')' => {
                        end = Some(args + k);
                        break;
                    }
                    ',' if depth == 0 => commas.push(args + k),
                    _ => {}
                }
            }
            let Some(end) = end else { break };

            let n = commas.len();
            if n < 1 + level_from_end {
                from = args;
                continue;
            }
            let start = commas[n - 1 - level_from_end];
            let stop = if level_from_end == 0 { end } else { commas[n - 1] };
            glsl.replace_range(start..stop, "");
            glsl.replace_range(i..args, plain);
            from = i + plain.len();
        }
    }
}

pub(super) fn unshadow_uncompared(glsl: &mut String) {
    const KINDS: [(&str, &str); 3] = [
        ("sampler2DArrayShadow ", "sampler2DArray "),
        ("samplerCubeShadow ", "samplerCube "),
        ("sampler2DShadow ", "sampler2D "),
    ];
    const PLAIN_USES: [&str; 6] = [
        "textureGather",
        "textureGatherOffset",
        "texelFetch",
        "texelFetchOffset",
        "textureSize",
        "textureQueryLevels",
    ];
    for (shadow, plain) in KINDS {
        let mut from = 0;
        while let Some(i) = glsl[from..].find(shadow).map(|i| i + from) {
            let start = i + shadow.len();
            let name: String = glsl[start..]
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            from = start;
            if name.is_empty() {
                continue;
            }
            let call_arg = format!("({name},");
            let mut uses = 0;
            let mut all_plain = true;
            let mut at = 0;
            while let Some(k) = glsl[at..].find(&call_arg).map(|k| k + at) {
                at = k + call_arg.len();
                uses += 1;
                let func: String = glsl[..k]
                    .chars()
                    .rev()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect();
                if !PLAIN_USES.contains(&func.as_str()) {
                    all_plain = false;
                    break;
                }
                if func.starts_with("textureGather") {
                    let (mut depth, mut last, mut end) = (0i32, at, None);
                    for (n, c) in glsl[at..].char_indices() {
                        match c {
                            '(' | '[' => depth += 1,
                            ')' | ']' if depth > 0 => depth -= 1,
                            ')' => {
                                end = Some(at + n);
                                break;
                            }
                            ',' if depth == 0 => last = at + n + 1,
                            _ => {}
                        }
                    }
                    let arg = end.map(|e| glsl[last..e].trim().to_string()).unwrap_or_default();
                    if arg.is_empty() || !arg.chars().all(|c| c.is_ascii_digit()) {
                        all_plain = false;
                        break;
                    }
                }
            }
            if uses > 0 && all_plain {
                glsl.replace_range(i..start, plain);
                from = i + plain.len();
            }
        }
    }
}
