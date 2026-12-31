use super::*;

pub(super) fn normalized(label: &str) -> String {
    label
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn same_row(a: Rect, b: Rect) -> bool {
    (a.center().1 - b.center().1).abs() <= a.h.min(b.h) * 0.4
}

pub(super) fn split_label(f: &Frame, wanted: &str) -> Result<Option<Vec<Rect>>> {
    split_label_where(f, wanted, |_| true)
}

pub(super) fn split_label_where(
    f: &Frame,
    wanted: &str,
    in_area: impl Fn(&[Rect]) -> bool,
) -> Result<Option<Vec<Rect>>> {
    const MAX_PARTS: usize = 6;
    let wanted = normalized(wanted);
    if !wanted.contains(' ') || !f.window.bounds.valid() {
        return Ok(None);
    }
    let bounds = f.window.bounds;
    // Keep unsafe OCR boxes in reading order so a match cannot skip over them.
    let mut words: Vec<_> = f
        .targets
        .iter()
        .filter(|t| t.role == "ocr" && t.rect.valid())
        .map(|t| (t, normalized(&t.label)))
        .collect();
    words.sort_by(|a, b| a.0.rect.x.total_cmp(&b.0.rect.x));

    let mut found = None;
    for (start, (first, label)) in words.iter().enumerate() {
        if label.is_empty()
            || !wanted
                .strip_prefix(label.as_str())
                .is_some_and(|s| s.starts_with(' '))
        {
            continue;
        }
        let mut rest = wanted.as_str();
        let mut pieces: Vec<Rect> = Vec::new();
        for (index, (target, text)) in words
            .iter()
            .enumerate()
            .skip(start)
            .filter(|(_, (t, _))| same_row(first.rect, t.rect))
            .take(MAX_PARTS)
        {
            let r = target.rect;
            if target.protected
                || target.editable
                || text.is_empty()
                || !bounds.contains((r.x, r.y))
                || r.x + r.w > bounds.x + bounds.w
                || r.y + r.h > bounds.y + bounds.h
            {
                break;
            }
            if let Some(prev) = pieces.last() {
                let gap = r.x - (prev.x + prev.w);
                if gap < 0. || gap > prev.h.min(r.h).min(24.) {
                    break;
                }
            }
            let Some(tail) = rest.strip_prefix(text.as_str()) else {
                break;
            };
            pieces.push(r);
            if tail.is_empty() {
                // Match the complete phrase before applying a region. Individual words
                // can straddle its boundary, and skipped words must still block gaps.
                if !in_area(&pieces) {
                    break;
                }
                // Another box at either edge could give a second reading of this phrase.
                let overlaps = words.iter().enumerate().any(|(i, (t, _))| {
                    !(start..=index).contains(&i)
                        && same_row(first.rect, t.rect)
                        && t.rect.x < r.x + r.w
                        && t.rect.x + t.rect.w > first.rect.x
                });
                ensure!(
                    found.is_none() && !overlaps,
                    "The label is ambiguous. Nothing clicked."
                );
                found = Some(pieces);
                break;
            }
            let Some(next) = tail.strip_prefix(' ') else {
                break;
            };
            rest = next;
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(label: &str, x: f64, y: f64) -> Target {
        Target {
            role: "ocr".into(),
            label: label.into(),
            rect: Rect {
                x,
                y,
                w: 30.,
                h: 14.,
            },
            ..Default::default()
        }
    }

    fn frame(targets: Vec<Target>) -> Frame {
        let mut f = Frame::default();
        f.window.bounds = Rect {
            x: 0.,
            y: 0.,
            w: 400.,
            h: 200.,
        };
        f.targets = targets;
        f
    }

    #[test]
    fn returns_whole_boxes_in_reading_order() {
        let f = frame(vec![
            word("Now", 46., 12.),
            word("other", 30., 40.),
            word("  Sign  IN ", 10., 10.),
        ]);
        assert_eq!(
            split_label(&f, "sign in now").unwrap(),
            Some(vec![f.targets[2].rect, f.targets[0].rect])
        );
        for label in ["sign in", "in now", "sign in no", "sign in now!"] {
            assert!(split_label(&f, label).unwrap().is_none());
        }
    }

    #[test]
    fn requires_adjacent_visible_ocr() {
        let second = word("in", 46., 10.);
        for target in [
            word("in", 100., 10.),
            word("in", 46., 25.),
            Target {
                role: "button".into(),
                ..second.clone()
            },
            Target {
                protected: true,
                ..second.clone()
            },
            Target {
                editable: true,
                ..second
            },
        ] {
            let f = frame(vec![word("sign", 10., 10.), target]);
            assert!(split_label(&f, "sign in").unwrap().is_none());
        }
        let mut f = frame(vec![word("sign", 10., 10.), word("in", 46., 10.)]);
        f.window.bounds.w = 75.;
        assert!(split_label(&f, "sign in").unwrap().is_none());
    }

    #[test]
    fn never_skips_intervening_boxes() {
        let mut middle = word("x", 41., 10.);
        middle.rect.w = 4.;
        middle.protected = true;
        let f = frame(vec![word("sign", 10., 10.), middle, word("in", 46., 10.)]);
        assert!(split_label(&f, "sign in").unwrap().is_none());
    }

    #[test]
    fn rejects_duplicate_readings() {
        let mut f = frame(vec![
            word("sign", 10., 10.),
            word("in", 46., 10.),
            word("in", 46., 10.),
        ]);
        assert!(split_label(&f, "sign in").is_err());
        f.targets[2].rect.y = 50.;
        f.targets.push(word("sign", 10., 50.));
        assert!(split_label(&f, "sign in").is_err());
    }

    #[test]
    fn limits_phrase_length() {
        let f = frame((0..7).map(|i| word("a", i as f64 * 35., 10.)).collect());
        assert!(split_label(&f, "a a a a a a a").unwrap().is_none());
    }
}
