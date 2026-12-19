use super::*;

pub(super) fn event(table: &ParamTable, frame: u64, step: Step) -> VmEvent {
    let id = |i: usize| Value::Str(NAMES[i].to_vec());
    let act = |key, value| arg(table, "CGACT", key, value);
    let mut args = Vec::new();
    let mut bounds = None;
    let child = |i: usize| Value::Str([b"panel/a", b"panel/b"][i].to_vec());
    let font = || Value::Str(b"font".to_vec());
    match step {
        BitmapAtlas(_) | ColdBitmapAtlas(_) => {
            let key = if matches!(step, ColdBitmapAtlas(_)) {
                b"cold".as_slice()
            } else {
                b"glyph"
            };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", font()),
                    arg(table, "CG", "Z", Value::Int(0)),
                    arg(table, "CG", "FILE", Value::Str(key.to_vec())),
                    arg(table, "CG", "E", Value::Int(0)),
                ],
            );
        }
        ColdFullCopy(i, attrs) => args.extend([
            act("ID", font()),
            act("ID2", id(i)),
            act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
        ]),
        ColdCellCopy(i, attrs, rect) => {
            args.extend([
                act("ID", font()),
                act("ID2", id(i)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            bounds = Some(rect);
        }
        BitmapTint(gain) | CellTint(_, gain) => args.extend([
            act("ID", if let CellTint(i, _) = step { id(i) } else { font() }),
            act("MEIDO", Value::Int(1)),
            act("SET", Value::Int(i64::from(gain))),
        ]),
        BitmapDraw(i, x, y, second) => args.extend([
            act("ID", font()),
            act("ID2", id(i)),
            act(if second { "MERGE2" } else { "MERGE" }, Value::Int(1)),
            act("X", Value::Int(x)),
            act("Y", Value::Int(y)),
        ]),
        BitmapEnd => return call(frame, "CGEND", vec![arg(table, "CGEND", "ID", font())]),
        NestedImage(screen, _, x, y) => {
            let name = if screen {
                b"sub/pic".as_slice()
            } else {
                b"panel/sub/pic"
            };
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"glyph".to_vec())),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                ],
            );
        }
        PlaceGroup(screen, x, y, z, show) => {
            let name = if screen { b"sub/".as_slice() } else { b"panel/sub/" };
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                    cg("E", Value::Int(i64::from(show))),
                ],
            );
        }
        DropNested => {
            return call(
                frame,
                "CGEND",
                vec![arg(table, "CGEND", "ID", Value::Str(b"sub/".to_vec()))],
            );
        }
        Picture { screen, x, y, z, .. } => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", if screen { id(1) } else { child(1) }),
                    cg("FILE", Value::Str(b"glyph".to_vec())),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                ],
            );
        }
        FreezePicture(screen, rect) => {
            let name = if screen { id(1) } else { child(1) };
            args.extend([act("ID", name.clone()), act("ID2", name), act("COPY2", Value::Int(1))]);
            bounds = rect;
        }
        ShowPicture(screen, show) => {
            let name = if screen { id(1) } else { child(1) };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", name),
                    arg(table, "CG", "E", Value::Int(i64::from(show))),
                ],
            );
        }
        TintPicture(screen, gain) => args.extend([
            act("ID", if screen { id(1) } else { child(1) }),
            act("MEIDO", Value::Int(1)),
            act("SET", Value::Int(i64::from(gain))),
        ]),
        ScreenTile(x, y) => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", id(1)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(1)),
                ],
            );
        }
        ScreenCopyRegion(attrs, rect) => {
            args.extend([
                act("ID", Value::Str(b":/W0/".to_vec())),
                act("ID2", id(3)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            bounds = Some(rect);
        }
        ScreenCopy(attrs) => args.extend([
            act("ID", Value::Str(b":/W0/".to_vec())),
            act("ID2", id(3)),
            act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
        ]),
        Text(i, glyph, x, y) => args.extend([
            act("ID", id(i)),
            act("TEXT", Value::Int(1)),
            act("SETSTR", Value::Str(vec![glyph])),
            act("X", Value::Int(x)),
            act("Y", Value::Int(y)),
        ]),
        PageClear(i) => {
            return VmEvent::Text {
                frame,
                id: NAMES[i].to_vec(),
                bytes: Vec::new(),
            };
        }
        TransitionMask(_) => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", id(2)),
                    cg("Z", Value::Int(0)),
                    cg("FILE", Value::Str(b"mask".to_vec())),
                    cg("E", Value::Int(0)),
                ],
            );
        }
        Transition(screen, t, ta) => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", if screen { id(1) } else { child(1) }),
                    cg("TID", id(2)),
                    cg("T", Value::Int(t)),
                    cg("TA", Value::Int(ta)),
                ],
            );
        }
        GroupTransition(screen, t, ta) => {
            let cg = |key, value| arg(table, "CG", key, value);
            let name = if screen { b"sub/".as_slice() } else { b"panel/sub/" };
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", Value::Str(name.to_vec())),
                    cg("TID", id(2)),
                    cg("T", Value::Int(t)),
                    cg("TA", Value::Int(ta)),
                ],
            );
        }
        GroupText(glyph) => args.extend([
            act("ID", child(1)),
            act("TEXT", Value::Int(1)),
            act("SETSTR", Value::Str(vec![glyph])),
        ]),
        GroupBitmap => args.extend([act("ID", font()), act("ID2", child(1)), act("MERGE", Value::Int(1))]),
        Child(i, x, y, z, show) => {
            let cg = |key, value| arg(table, "CG", key, value);
            return call(
                frame,
                "CG",
                vec![
                    cg("ID", child(i)),
                    cg("FILE", Value::Str(Vec::new())),
                    cg("SX", Value::Int(2)),
                    cg("SY", Value::Int(2)),
                    cg("X", Value::Int(x)),
                    cg("Y", Value::Int(y)),
                    cg("Z", Value::Int(z)),
                    cg("E", Value::Int(i64::from(show))),
                ],
            );
        }
        Tint(i, color) => args.extend([
            act("ID", child(i)),
            act("RECTPAINT", Value::Int(1)),
            act("SET", Value::Int(i64::from(color))),
        ]),
        GroupCopy(dst, attrs, rect) => {
            args.extend([
                act("ID", Value::Str(b"panel/".to_vec())),
                act("ID2", id(dst)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            bounds = rect;
        }
        DropGroup => {
            return call(
                frame,
                "CGEND",
                vec![arg(table, "CGEND", "ID", Value::Str(b"panel/".to_vec()))],
            );
        }
        Create(i) => {
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", id(i)),
                    arg(table, "CG", "Z", Value::Int(0)),
                    arg(table, "CG", "FILE", id(i)),
                ],
            );
        }
        Canvas(i, (w, h)) => {
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", id(i)),
                    arg(table, "CG", "Z", Value::Int(0)),
                    arg(table, "CG", "FILE", Value::Str(Vec::new())),
                    arg(table, "CG", "SX", Value::Int(w as i64)),
                    arg(table, "CG", "SY", Value::Int(h as i64)),
                ],
            );
        }
        End(i) => return call(frame, "CGEND", vec![arg(table, "CGEND", "ID", id(i))]),
        Show(i, v) => {
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", id(i)),
                    arg(table, "CG", "E", Value::Int(i64::from(v))),
                ],
            );
        }
        Mode(screen, mode) => {
            let name = if screen {
                id(1)
            } else {
                Value::Str(b"panel/sub/".to_vec())
            };
            return call(
                frame,
                "CG",
                vec![arg(table, "CG", "ID", name), arg(table, "CG", "MODE", Value::Int(mode))],
            );
        }
        AffinePicture(screen, x, y) => {
            let name = if screen {
                id(1)
            } else {
                Value::Str(b"panel/sub/".to_vec())
            };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", name),
                    arg(table, "CG", "FBX", Value::Int(x * 10000)),
                    arg(table, "CG", "FBY", Value::Int(y * 10000)),
                ],
            );
        }
        GroupAlpha(screen, alpha) => {
            let name = if screen { b"sub/".as_slice() } else { b"panel/sub/" };
            return call(
                frame,
                "CG",
                vec![
                    arg(table, "CG", "ID", Value::Str(name.to_vec())),
                    arg(table, "CG", "A", Value::Int(alpha)),
                ],
            );
        }
        Alpha(i, alpha) => {
            return call(
                frame,
                "CG",
                vec![arg(table, "CG", "ID", id(i)), arg(table, "CG", "A", Value::Int(alpha))],
            );
        }
        Mask(src, dst) => {
            return call(
                frame,
                "CG",
                vec![arg(table, "CG", "ID", id(dst)), arg(table, "CG", "MID", id(src))],
            );
        }
        Merge(src, dst, second, x, y) | CellDraw(src, dst, second, x, y) => args.extend([
            act("ID", id(src)),
            act("ID2", id(dst)),
            act(if second { "MERGE2" } else { "MERGE" }, Value::Int(1)),
            act("X", Value::Int(x)),
            act("Y", Value::Int(y)),
        ]),
        Copy(a, b, attrs, rect) => {
            args.extend([
                act("ID", id(a)),
                act("ID2", id(b)),
                act(if attrs { "COPY" } else { "COPY2" }, Value::Int(1)),
            ]);
            bounds = rect;
        }
        Swap(a, b) => args.extend([act("ID", id(a)), act("ID2", id(b)), act("SWAP2", Value::Int(1))]),
        Scale4(i, (w, h), rect) => {
            bounds = rect;
            args.extend([
                act("ID", id(i)),
                act("SIZE4", Value::Int(4)),
                act("SX", Value::Int(w as i64)),
                act("SY", Value::Int(h as i64)),
            ]);
        }
        Scale(i, (w, h), linear, rect) | ScaleTo(i, _, (w, h), linear, rect) => {
            if let ScaleTo(_, dst, ..) = step {
                args.push(act("ID2", id(dst)));
            }
            bounds = rect;
            args.extend([
                act("ID", id(i)),
                act(if linear { "SIZE2" } else { "SIZE" }, Value::Int(1)),
                act("SX", Value::Int(w as i64)),
                act("SY", Value::Int(h as i64)),
            ]);
        }
        Rotate(i, angle) => {
            return call(
                frame,
                "CGACT",
                vec![
                    arg(table, "CGACT", "ID", Value::Str(NAMES[i].to_vec())),
                    arg(table, "CGACT", "ROTATION", Value::Int(1)),
                    arg(table, "CGACT", "SET", Value::Int(angle)),
                ],
            );
        }
        Priority(i, kind) => {
            args.extend([
                act("ID", id(i)),
                act("RECTPAINT3", Value::Int(1)),
                act("SET", Value::Int(0)),
            ]);
            if kind == 0 {
                args.extend([
                    act("MEIDO", Value::Int(1)),
                    act("SIZE", Value::Int(1)),
                    act("SX", Value::Int(4)),
                    act("SY", Value::Int(4)),
                ]);
            } else {
                args.push(act("REVERSE", Value::Int(1)));
            }
        }
        Modify(i, op) => {
            args.push(act("ID", id(i)));
            let name = match op {
                H => "HORIZONTAL",
                V => "VERTICAL",
                Invert => "REVERSE",
                Paint(mode, value, rect) => {
                    args.push(act("SET", Value::Int(i64::from(value))));
                    bounds = rect;
                    ["RECTPAINT", "RECTPAINT2", "RECTPAINT3"][mode as usize - 1]
                }
            };
            args.push(act(name, Value::Int(1)));
        }
        Render => return VmEvent::FrameEnd { frame },
    }
    if let Some(rect) = bounds {
        for (name, value) in ["X", "Y", "X2", "Y2"].into_iter().zip(rect) {
            args.push(act(name, Value::Int(value)));
        }
    }
    call(frame, "CGACT", args)
}
