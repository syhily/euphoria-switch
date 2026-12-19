use yu_test_support::evidence;

#[test]
fn dirty_rect_propagation_reference_matches_0474_and_the_game_build() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;

    for evidence in [
        evidence!("render_dirty_vectors.flat.tsv"),
        evidence!("render_dirty_vectors_game.flat.tsv"),
    ] {
        #[derive(Clone, Copy, Debug, PartialEq)]
        struct Rect {
            x: i32,
            y: i32,
            x2: i32,
            y2: i32,
        }
        impl Rect {
            fn union(self, o: Self) -> Self {
                Self {
                    x: self.x.min(o.x),
                    y: self.y.min(o.y),
                    x2: self.x2.max(o.x2),
                    y2: self.y2.max(o.y2),
                }
            }
        }
        fn propagate(parent: Rect, existing: Option<Rect>, cx: i32, cy: i32, cw: i32, ch: i32) -> Option<Rect> {
            let inside_x = parent.x2 - parent.x + 1;
            let inside_y = parent.y2 - parent.y + 1;
            if cx >= inside_x || cy >= inside_y {
                return existing;
            }
            let child = Rect {
                x: cx,
                y: cy,
                x2: cx + cw - 1,
                y2: cy + ch - 1,
            };
            Some(existing.map_or(child, |e| e.union(child)))
        }
        let recorded = |path: &str| -> Rect {
            let v = ints(get(&evidence, path));
            Rect {
                x: v[0] as i32,
                y: v[1] as i32,
                x2: v[2] as i32,
                y2: v[3] as i32,
            }
        };
        let valid = |path: &str| ints(get(&evidence, path))[0] == 1;
        let bounds = Rect {
            x: 0,
            y: 0,
            x2: 7,
            y2: 7,
        };
        for (case, cx, cy) in [
            ("child_inside", 2, 3),
            ("overhang_not_clipped", 6, 6),
            ("outside_start_skipped", 8, 0),
            ("negative_origin_kept", -2, 1),
        ] {
            let got = propagate(bounds, None, cx, cy, 4, 4);
            assert_eq!(got.is_some(), valid(&format!("{case}.valid")), "{case}");
            if let Some(got) = got {
                assert_eq!(got, recorded(&format!("{case}.rect")), "{case}");
                assert_eq!(ints(get(&evidence, &format!("{case}.count"))), [1], "{case}");
            } else {
                assert_eq!(ints(get(&evidence, &format!("{case}.count"))), [0], "{case}: skipped");
            }
        }
        let union = propagate(bounds, propagate(bounds, None, 2, 3, 4, 4), 1, 5, 2, 2).unwrap();
        assert_eq!(union, recorded("two_children_union.rect"));
        let parent_at = |px: i32, py: i32| Rect {
            x: px,
            y: py,
            x2: px + 15,
            y2: py + 15,
        };
        let grandparent = Rect {
            x: 0,
            y: 0,
            x2: 31,
            y2: 31,
        };
        for (case, px, py, cx, cy) in [
            ("ancestor_uses_own_bounds", 2, 3, 1, 1),
            ("ancestor_outside_skipped", 100, 50, 2, 3),
        ] {
            let parent = parent_at(px, py);
            let child = propagate(parent, None, cx, cy, 4, 4).unwrap();
            assert_eq!(child, recorded(&format!("{case}.parent.rect")), "{case} parent");
            let grand = propagate(grandparent, None, px, py, 16, 16);
            assert_eq!(grand.is_some(), valid(&format!("{case}.grandparent.valid")), "{case}");
            if let Some(grand) = grand {
                assert_eq!(
                    grand,
                    recorded(&format!("{case}.grandparent.rect")),
                    "{case} grandparent"
                );
            }
        }
        assert_eq!(
            ints(get(&evidence, "touch_marks_node_and_ancestors.parent.subtree")),
            [1]
        );
        assert_eq!(
            ints(get(&evidence, "touch_marks_node_and_ancestors.child.subtree")),
            [0]
        );
    }
    let diff = evidence!("render_dirty_vectors_game_diff.flat.tsv");
    for case in [
        "child_inside",
        "overhang_not_clipped",
        "outside_start_skipped",
        "negative_origin_kept",
        "two_children_union",
        "ancestor_uses_own_bounds",
        "ancestor_outside_skipped",
        "touch_marks_node_and_ancestors",
    ] {
        assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
    }
    assert_eq!(get(&diff, "identical_cases"), "8");
}
