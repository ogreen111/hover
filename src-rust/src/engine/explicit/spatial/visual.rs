// Only change numbers and fixed area and role descriptions leave the detector. Samples, changed
// indices and control geometry stay local to the watch, never in events or storage.
use super::{Frame, Rect};
use anyhow::{ensure, Result};
use std::time::{Duration, Instant};

const SIDE: usize = 96;
const TILE: usize = SIDE / 3;
const AREAS: [&str; 9] = [
    "top left",
    "top center",
    "top right",
    "middle left",
    "center",
    "middle right",
    "bottom left",
    "bottom center",
    "bottom right",
];

#[derive(Default)]
pub(super) struct Visual {
    location: Option<(usize, Instant, &'static str, &'static str)>,
    prior: [Appearance; 9],
    returned: [Option<usize>; 9],
    points: [Vec<u16>; 9],
    dirty: [bool; 9],
    previous: Vec<u8>,
    streak: Vec<u8>,
    baseline: Vec<u8>,
    ready: [[bool; 4]; 9],
}

fn center(window: Rect, index: usize) -> (f64, f64) {
    (
        window.x + ((index % SIDE) as f64 + 0.5) * window.w / SIDE as f64,
        window.y + ((index / SIDE) as f64 + 0.5) * window.h / SIDE as f64,
    )
}

#[derive(PartialEq)]
pub(super) struct Cover {
    rect: Rect,
    // None vetoes attribution, even if a sensitive field crosses a region boundary.
    role: Option<&'static str>,
}

pub(super) fn clear_layout(frame: &Frame) -> bool {
    frame.field_values.is_empty() && covers(frame, "").iter().all(|c| c.role.is_some())
}

pub(super) fn covers(f: &Frame, region: &str) -> Vec<Cover> {
    let window = f.window.bounds;
    if f.source != "Accessibility" || f.restricted {
        return vec![Cover { rect: window, role: None }];
    }
    f.targets.iter().chain(&f.scene_signals).filter_map(|t| {
        let rect = t.rect;
        if t.protected || t.editable {
            return Some(Cover { rect: if rect.valid() { rect } else { window }, role: None });
        }
        if !rect.valid() {
            return None;
        }
        let role = match t.role.as_str() {
            "AXButton" => " near a button",
            "AXLink" => " near a link",
            "AXImage" => " near an image",
            "AXProgressIndicator" => " near a progress bar",
            "AXStaticText" => " near text",
            "AXCheckBox" => " near a checkbox",
            "AXTab" | "AXTabButton" => " near a tab",
            "AXSlider" => " near a slider",
            "AXList" => " near a list",
            "AXSwitch" | "AXMenuItem" | "AXRadioButton" | "AXPopUpButton" => " near a control",
            "AXGroup" | "AXScrollArea" | "AXWindow" | "AXWebArea" | "AXDocument" => return None,
            _ => return Some(Cover { rect, role: None }),
        };
        // A neighboring control may extend into this region. It can veto
        // a location, but cannot lend its role to the selected area.
        let eligible = window.contains(rect.center())
            && (region.is_empty() || super::super::position(window, rect) == region);
        Some(Cover { rect, role: eligible.then_some(role) })
    }).collect()
}

pub(super) fn attribute(window: Rect, points: &[u16], before: &[Cover], after: &[Cover]) -> Option<&'static str> {
    // Compare geometry too: identical role counts can hide moving controls.
    let named = |c: &&Cover| c.role.is_some();
    if !after.iter().any(|c| c.role.is_some()) || !before.iter().filter(named).eq(after.iter().filter(named)) {
        return None;
    }
    let first = usize::from(*points.first()?);
    // A single sample line may just be a border.
    if points.iter().all(|&p| p as usize / SIDE == first / SIDE)
        || points.iter().all(|&p| p as usize % SIDE == first % SIDE) {
        return None;
    }
    let samples: Vec<_> = points.iter().map(|&p| center(window, p as usize)).collect();
    if before.iter().chain(after).any(|c| {
        c.role.is_none() && samples.iter().any(|&point| c.rect.contains(point))
    }) {
        return None;
    }
    // Count the union so two overlapping controls cannot double-count a point.
    let mut covered = [false; TILE * TILE];
    let mut smallest = f64::INFINITY;
    let mut best = None;
    for cover in after.iter().filter(named) {
        let mut count = 0;
        for (i, &point) in samples.iter().enumerate() {
            if cover.rect.contains(point) {
                covered[i] = true;
                count += 1;
            }
        }
        if count * 4 >= points.len() * 3 {
            let size = cover.rect.w * cover.rect.h;
            if size < smallest {
                smallest = size;
                best = cover.role;
            } else if size == smallest && best != cover.role {
                best = None;
            }
        }
    }
    if covered.iter().filter(|&&hit| hit).count() * 4 < points.len() {
        return Some(" outside the mapped controls");
    }
    best
}

fn different(a: &[u8], b: &[u8]) -> bool {
    a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) >= 28)
}

/// Crop to the reviewed control plus a small margin, in window coordinates.
/// Keep only this crop while waiting for a second observation.
pub(in crate::engine) fn crop(
    window: crate::model::Rect,
    target: crate::model::Rect,
    sample: &[u8],
) -> Option<Vec<u8>> {
    if sample.len() != SIDE * SIDE * 3 || !target.valid() || !window.contains(target.center()) {
        return None;
    }
    let mut pixels = Vec::new();
    for y in 0..SIDE {
        for x in 0..SIDE {
            let point = center(window, y * SIDE + x);
            if target.contains(point) {
                let i = (y * SIDE + x) * 3;
                pixels.extend_from_slice(&sample[i..i + 3]);
            }
        }
    }
    (pixels.len() >= 16 * 3).then_some(pixels)
}

pub(in crate::engine) fn settled(before: &[u8], first: &[u8], second: &[u8]) -> bool {
    if before.len() != first.len() || first.len() != second.len() {
        return false;
    }
    let mut updates = 0;
    for ((old, a), b) in before
        .chunks_exact(3)
        .zip(first.chunks_exact(3))
        .zip(second.chunks_exact(3))
    {
        if different(a, b) {
            return false;
        }
        if different(old, a) && different(old, b) {
            updates += 1;
        }
    }
    updates >= 16
}

// Only the most recent report in each watched area, for this watch alone.
#[derive(Default)]
struct Appearance {
    number: usize,
    pixels: Vec<(u16, [u8; 3])>,
}

impl Appearance {
    fn record(&mut self, number: usize, points: &[u16], baseline: &[u8], last: &[u8], now: &[u8]) -> Option<usize> {
        let local = |p: usize| (p / SIDE % TILE) * TILE + p % TILE;
        let mut included = [false; TILE * TILE];
        for &p in points {
            included[local(p as usize)] = true;
        }
        // Require the same positions and matching colours on both stable reads.
        let matches = self.pixels.iter().filter(|(p, rgb)| {
            let i = *p as usize * 3;
            included[local(*p as usize)] && !different(rgb, &last[i..i + 3]) && !different(rgb, &now[i..i + 3])
        }).count();
        let link = (matches * 10 >= points.len() * 9 && matches * 4 >= self.pixels.len() * 3)
            .then_some(self.number);
        self.number = number;
        self.pixels.clear();
        self.pixels.extend(points.iter().map(|&p| {
            let i = p as usize * 3;
            (p, [baseline[i], baseline[i + 1], baseline[i + 2]])
        }));
        link
    }
}

impl Visual {
    // A part becomes ready only after two validated samples. Motion elsewhere
    // (for example a spinner) must not hold back the settled parts.
    pub(super) fn has_baseline(&self) -> bool {
        self.ready.iter().flatten().any(|&ready| ready)
    }


    // Retain only a fixed description of a compact change in one quarter of
    // one area. No sample coordinates or control labels enter the reply.
    pub(super) fn locate(&mut self, window: Rect, covers: &[Cover], area: &'static str, number: usize, at: Instant) {
        self.location = None;
        let points = self.changed_points(area);
        let half = TILE / 2;
        let Some(&first) = points.first() else { return };
        let x = first as usize % SIDE / half;
        let y = first as usize / SIDE / half;
        let mut rows = 0u32;
        let mut cols = 0u32;
        for &p in points {
            let (i, j) = (p as usize % SIDE, p as usize / SIDE);
            if i / half != x || j / half != y { return; }
            rows |= 1 << (j % half);
            cols |= 1 << (i % half);
        }
        let contiguous = |bits: u32| {
            let span = 32 - bits.leading_zeros() - bits.trailing_zeros();
            span >= 2 && span == bits.count_ones()
        };
        if !contiguous(rows) || !contiguous(cols) ||
            points.len() * 4 < (rows.count_ones() * cols.count_ones()) as usize { return; }
        let left = window.x + window.w * x as f64 / 6.;
        let top = window.y + window.h * y as f64 / 6.;
        if covers.iter().any(|c| c.role.is_none() &&
            c.rect.x <= left + window.w / 6. && c.rect.x + c.rect.w >= left &&
            c.rect.y <= top + window.h / 6. && c.rect.y + c.rect.h >= top) { return; }
        let part = ["upper left", "upper right", "lower left", "lower right"][(y%2)*2 + x%2];
        self.location = Some((number, at, area, part));
    }

    fn current_location(&self, number: usize) -> Option<(&'static str, &'static str)> {
        let (n, at, area, part) = self.location?;
        (n == number && at.elapsed() < Duration::from_secs(60)).then_some((area, part))
    }

    pub(super) fn focus_area(&self, number: usize, window: Rect, covers: &[Cover]) -> Option<&'static str> {
        let (area, _) = self.current_location(number)?;
        // Narrowing keeps the entire cell, so veto sensitive covers anywhere in it.
        let i = AREAS.iter().position(|&name| name == area)?;
        let left = window.x + window.w * (i % 3) as f64 / 3.;
        let top = window.y + window.h * (i / 3) as f64 / 3.;
        (!covers.iter().any(|c| c.role.is_none() &&
            c.rect.x <= left + window.w / 3. && c.rect.x + c.rect.w >= left &&
            c.rect.y <= top + window.h / 3. && c.rect.y + c.rect.h >= top)).then_some(area)
    }

    pub(super) fn location(&self, number: usize) -> Option<String> {
        let (area, part) = self.current_location(number)?;
        Some(format!("Change {number} was in the {part} quarter of the {area} area. No input sent."))
    }

    // The final pair of reads cannot establish that the same controls were
    // present when we learned the baseline. Keep no history of old outlines.
    pub(super) fn geometry_changed(&mut self) {
        self.location = None;
        self.prior = Default::default();
        self.returned = [None; 9];
        self.dirty = [true; 9];
        // A report on this same read learned an ambiguous baseline. It
        // cannot clear the mark when the next sample arrives.
        for points in &mut self.points {
            points.clear();
        }
    }

    pub(super) fn changed_points(&self, area: &str) -> &[u16] {
        AREAS.iter().position(|&name| name == area)
            .filter(|&i| !self.dirty[i])
            .map_or(&[], |i| &self.points[i])
    }

    pub(super) fn observe(&mut self, sample: Vec<u8>, first_change: bool) -> Result<Vec<&'static str>> {
        self.observe_inner(sample, first_change, None)
    }

    pub(super) fn returned_before(&self, area: &str) -> Option<usize> {
        AREAS.iter().position(|&name| name == area).and_then(|i| self.returned[i])
    }

    pub(super) fn observe_report(&mut self, sample: Vec<u8>, number: usize, region: &str) -> Result<Vec<&'static str>> {
        self.observe_inner(sample, false, Some((number, region)))
    }

    fn observe_inner(&mut self, sample: Vec<u8>, first_change: bool, report: Option<(usize, &str)>) -> Result<Vec<&'static str>> {
        ensure!(sample.len() == SIDE * SIDE * 3, "Incomplete visual sample.");
        self.returned = [None; 9];
        if self.location.is_some() && self.previous != sample {
            self.location = None;
        }
        let last = std::mem::replace(&mut self.previous, sample);
        if last.is_empty() {
            if first_change {
                self.streak.resize(SIDE * SIDE, 0);
            }
            self.baseline.resize(self.previous.len(), 0);
            return Ok(Vec::new());
        }
        let mut changed = Vec::new();
        for (index, name) in AREAS.iter().enumerate() {
            let start = ((index / 3) * TILE * SIDE + index % 3 * TILE) * 3;
            // Learn and refresh the four parts independently so a spinner
            // does not mask a stable update elsewhere in the same area.
            let half = TILE / 2;
            let rows = |part: usize| {
                let corner = start + (part / 2 * half * SIDE + part % 2 * half) * 3;
                (0..half).map(move |y| {
                    let offset = corner + y * SIDE * 3;
                    offset..offset + half * 3
                })
            };
            let mut motion = [0usize; 4];
            let points = &mut self.points[index];
            // Only a reported area relearned its baseline on the previous call.
            if !points.is_empty() {
                self.dirty[index] = false;
                points.clear();
            }
            for (part, moving) in motion.iter_mut().enumerate() {
                for row in rows(part) {
                    // An unchanged pair can still be settling against an older baseline.
                    // Skip only exact three-way matches, resetting persistence as below.
                    if self.previous[row.clone()] == last[row.clone()]
                        && self.previous[row.clone()] == self.baseline[row.clone()]
                    {
                        if first_change {
                            self.streak[row.start / 3..row.end / 3].fill(0);
                        }
                        continue;
                    }
                    for offset in row.step_by(3) {
                        let pixel = offset..offset + 3;
                        let now = &self.previous[pixel.clone()];
                        let before = &last[pixel.clone()];
                        let base = &self.baseline[pixel];
                        let moved = different(now, before);
                        let changed = !moved && different(now, base) && different(before, base);
                        *moving += usize::from(moved);
                        // Ending a watch is final. Require the same pixels to
                        // persist for eight samples to reject short blinks.
                        let persistent = if first_change {
                            let streak = &mut self.streak[offset / 3];
                            *streak = if changed { streak.saturating_add(1) } else { 0 };
                            *streak >= 7
                        } else {
                            changed
                        };
                        if persistent && self.ready[index][part] {
                            points.push((offset / 3) as u16);
                        }
                    }
                }
            }
            // Preserve cursor tolerance across the area. Only isolate moving
            // parts when motion would otherwise suppress the entire area.
            let quiet = motion.iter().sum::<usize>() < 32;
            let stable = motion.map(|pixels| quiet || pixels < 8);
            points.retain(|&p| {
                let p = p as usize;
                stable[(p / SIDE % TILE) / half * 2 + (p % TILE) / half]
            });
            // Keep the original 32-pixel threshold across the entire area.
            if points.len() >= 32 {
                changed.push(*name);
                if let Some((number, scope)) = report {
                    if !self.dirty[index] && (scope.is_empty() || scope == *name) {
                        self.returned[index] = self.prior[index].record(
                            number, points, &self.baseline, &last, &self.previous,
                        );
                    }
                }
                // Relearn unsettled parts to avoid counting one transition twice.
                self.ready[index] = [false; 4];
            } else {
                points.clear();
            }
            for (part, settled) in stable.into_iter().enumerate() {
                if settled && !self.ready[index][part] {
                    self.ready[index][part] = true;
                    for row in rows(part) {
                        self.baseline[row.clone()].copy_from_slice(&self.previous[row]);
                    }
                }
            }
        }
        Ok(changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phase226_restore_needs_a_pair_but_not_a_motionless_window() {
        let mut detector = Visual::default();
        let mut sample = vec![0; SIDE * SIDE * 3];
        detector.observe(sample.clone(), false).unwrap();
        assert!(!detector.has_baseline());
        sample[..48 * 3].fill(200);
        detector.observe(sample, false).unwrap();
        assert!(!detector.ready[0][0]);
        assert!(detector.has_baseline());
    }

    #[test]
    fn phase44_confirms_each_region_and_ignores_noise_and_flashes() {
        let mut watch = Visual::default();
        assert!(watch.observe(vec![0; 4], false).is_err());
        let blank = vec![0; SIDE * SIDE * 3];
        let mut read = |pixels: &Vec<u8>| watch.observe(pixels.clone(), false).unwrap();
        assert!(read(&blank).is_empty());
        assert!(read(&blank).is_empty());
        let mut next = blank.clone();
        next[..12].fill(255);
        assert!(read(&next).is_empty());
        assert!(read(&next).is_empty());
        assert!(read(&vec![255; blank.len()]).is_empty());
        assert!(read(&blank).is_empty());
        for (i, name) in AREAS.iter().enumerate() {
            let offset = (i / 3 * TILE * SIDE + i % 3 * TILE) * 3;
            for start in [offset, offset + SIDE * 3] {
                next[start..start + TILE * 3].fill(180);
            }
            assert!(read(&next).is_empty());
            assert_eq!(read(&next), vec![*name]);
            assert!(read(&next).is_empty());
        }
    }

    #[test]
    fn phase116_motion_alone_and_a_flash_do_not_trigger_or_repeat() {
        let mut watch = Visual::default();
        for i in 0..10 {
            let mut sample = vec![0; SIDE * SIDE * 3];
            for row in 0..8 {
                let start = row * SIDE * 3;
                sample[start..start + 24].fill(if i % 2 == 0 { 180 } else { 40 });
                if i == 2 || i >= 5 {
                    sample[start + 60..start + 84].fill(200);
                }
            }
            let changed = watch.observe(sample, false).unwrap();
            if i == 6 {
                assert_eq!(changed, ["top left"]);
            } else {
                assert!(changed.is_empty(), "{i} {changed:?}");
            }
        }
    }

    #[test]
    fn phase116_small_motion_in_the_same_part_does_not_hide_updates() {
        for (start, width, visible) in [(0, 2, true), (0, 5, false), (14, 8, true)] {
            let mut watch = Visual::default();
            for i in 0..6 {
                let mut sample = vec![0; SIDE * SIDE * 3];
                for row in 0..8 {
                    let offset = (row * SIDE + start) * 3;
                    sample[offset..offset + width * 3].fill(if i % 2 == 0 { 180 } else { 40 });
                    if i >= 3 {
                        let y = if start == 14 { 20 } else { 8 };
                        let update = ((row + y) * SIDE + 6) * 3;
                        sample[update..update + 24].fill(200);
                    }
                }
                let changes = watch.observe(sample, false).unwrap();
                assert_eq!(changes.len(), usize::from(i == 4 && visible), "{start} {width} {i}");
            }
        }
    }

    #[test]
    fn phase116_one_change_settling_in_stages_counts_once() {
        let mut watch = Visual::default();
        for i in 0..7 {
            let mut sample = vec![0; SIDE * SIDE * 3];
            if i >= 2 {
                for row in 0..8 {
                    let start = row * SIDE * 3;
                    sample[start..start + 24].fill(180);
                    sample[start + 60..start + 84].fill(if i == 2 { 100 } else { 180 });
                }
            }
            assert_eq!(watch.observe(sample, false).unwrap().len(), usize::from(i == 3));
        }
    }

    fn phase175_frame(rows: usize, color: u8) -> Vec<u8> {
        let mut frame = vec![0; SIDE * SIDE * 3];
        for y in 0..rows {
            let start = y * SIDE * 3;
            frame[start..start + 24].fill(color);
        }
        frame
    }

    fn phase175_change(watch: &mut Visual, number: usize, frame: Vec<u8>) -> Option<usize> {
        assert!(watch.observe_report(frame.clone(), number, "").unwrap().is_empty());
        assert_eq!(watch.observe_report(frame, number, "").unwrap(), ["top left"]);
        watch.returned_before("top left")
    }

    fn phase175_changed() -> Visual {
        let mut watch = Visual::default();
        for _ in 0..2 {
            assert!(watch.observe_report(phase175_frame(0, 0), 1, "").unwrap().is_empty());
        }
        assert_eq!(phase175_change(&mut watch, 1, phase175_frame(8, 200)), None);
        watch
    }

    #[test]
    fn phase175_revert_to_prior_colours_is_flagged() {
        let mut watch = phase175_changed();
        assert_eq!(phase175_change(&mut watch, 3, phase175_frame(8, 27)), Some(1));
        assert_eq!(phase175_change(&mut watch, 4, phase175_frame(8, 200)), Some(3));
    }

    #[test]
    fn phase175_new_state_in_same_area_is_not_flagged() {
        assert_eq!(phase175_change(&mut phase175_changed(), 2, phase175_frame(8, 100)), None);
    }

    #[test]
    fn phase175_partial_revert_not_flagged() {
        for (remaining, expected) in [(3, None), (2, Some(1))] {
            assert_eq!(phase175_change(&mut phase175_changed(), 2, phase175_frame(remaining, 200)), expected);
        }
    }

    #[test]
    fn phase175_requires_both_reads_to_match_at_least_nine_tenths() {
        for (different, expected) in [(6, Some(1)), (7, None)] {
            let mut watch = phase175_changed();
            let mut first = phase175_frame(8, 27);
            first[..different * 3].fill(28);
            assert!(watch.observe_report(first, 2, "").unwrap().is_empty());
            assert_eq!(watch.observe_report(phase175_frame(8, 27), 2, "").unwrap(), ["top left"]);
            assert_eq!(watch.returned_before("top left"), expected);
        }
    }

    #[test]
    fn phase175_links_only_the_reported_area() {
        let mut watch = Visual::default();
        for color in [0, 200, 0] {
            let frame = vec![color; SIDE * SIDE * 3];
            for _ in 0..2 {
                watch.observe_report(frame.clone(), 1, "bottom right").unwrap();
            }
        }
        assert_eq!(watch.returned_before("bottom right"), Some(1));
        assert_eq!(watch.returned_before("top left"), None);
        assert!(watch.prior[0].pixels.is_empty());
    }

    #[test]
    fn phase175_geometry_change_and_reset_clear_prior() {
        let mut watch = phase175_changed();
        watch.geometry_changed();
        assert_eq!(phase175_change(&mut watch, 2, phase175_frame(0, 0)), None);
        watch = Visual::default();
        for _ in 0..2 {
            watch.observe_report(phase175_frame(8, 200), 3, "").unwrap();
        }
        assert_eq!(phase175_change(&mut watch, 3, phase175_frame(0, 0)), None);
    }

    #[test]
    fn phase169_quiet_rows_reset_streaks_and_keep_neighboring_updates() {
        for first in [false, true] {
            let mut watch = Visual::default();
            let mut frame = vec![64; SIDE * SIDE * 3];
            for _ in 0..2 {
                assert!(watch.observe(frame.clone(), first).unwrap().is_empty());
            }
            // Two rows at the far edge of the last tile, right at the RGB threshold.
            let start = SIDE * SIDE - 16;
            for change in [92, 64] {
                for offset in [start - SIDE, start] {
                    frame[offset * 3..(offset + 16) * 3].fill(change);
                }
                for _ in 0..if first { 7 } else { 1 } {
                    assert!(watch.observe(frame.clone(), first).unwrap().is_empty());
                }
                assert_eq!(watch.observe(frame.clone(), first).unwrap(), ["bottom right"]);
                let points = watch.changed_points("bottom right");
                assert_eq!(points.len(), 32);
                assert_eq!(points[31] as usize, SIDE * SIDE - 1);
                assert!(watch.observe(frame.clone(), first).unwrap().is_empty());
                assert!(watch.changed_points("bottom right").is_empty());
                assert!(watch.streak.iter().all(|&count| count == 0));
            }
        }
    }

    #[test]
    fn phase119_first_change_requires_eight_consistent_samples() {
        let mut watch = Visual::default();
        for (i, value) in [
            0, 0, 180, 180, 180, 180, 180, 180, 180, 0, 200, 200, 200, 200, 200, 200, 200, 200,
        ]
        .into_iter()
        .enumerate()
        {
            let mut sample = vec![0; SIDE * SIDE * 3];
            sample[..96].fill(value);
            assert_eq!(
                watch.observe(sample, true).unwrap().len(),
                usize::from(i == 17)
            );
        }
    }
}

#[derive(Default)]
pub(super) struct Activity {
    history: std::collections::VecDeque<Vec<u8>>,
    last: Option<Instant>,
    motion: Option<&'static str>,
    quiet_since: Option<Instant>,
    quiet_frames: usize,
    anchor: Vec<u8>,
}

fn movement(before: &[u8], now: &[u8], region: &str) -> Option<&'static str> {
    let mut counts = [0usize; 9];
    for (i, (a, b)) in before.chunks_exact(3).zip(now.chunks_exact(3)).enumerate() {
        if different(a, b) {
            counts[i / SIDE / TILE * 3 + i % SIDE / TILE] += 1;
        }
    }
    counts
        .into_iter()
        .zip(AREAS)
        .filter(|&(count, area)| count >= 32 && (region.is_empty() || area == region))
        .max_by_key(|&(count, _)| count)
        .map(|(_, area)| area)
}

impl Activity {
    // Only within the same verified window and scope. Retain the last
    // movement area and sample clock, never compare across two layouts.
    pub(super) fn relayout(
        &mut self,
        discarded: Vec<u8>,
        at: Instant,
        checked: Instant,
    ) -> Result<()> {
        self.advance(&discarded, at, checked)?;
        self.history.clear();
        self.anchor.clear();
        self.quiet_frames = 0;
        self.quiet_since = None;
        Ok(())
    }

    fn advance(&mut self, sample: &[u8], at: Instant, checked: Instant) -> Result<()> {
        let gap = Duration::from_millis(1500);
        ensure!(sample.len() == SIDE * SIDE * 3, "Incomplete visual sample.");
        ensure!(
            checked >= at
                && checked - at <= gap
                && self.last.is_none_or(|last| at > last && at - last <= gap),
            "Visual samples interrupted. Watch stopped."
        );
        self.last = Some(at);
        Ok(())
    }

    pub(super) fn last_movement(&self) -> Option<&'static str> {
        self.motion
            .filter(|_| self.history.len() > 1 && self.quiet_frames == 0)
    }

    pub(super) fn observe(
        &mut self,
        sample: Vec<u8>,
        at: Instant,
        checked: Instant,
        region: &str,
    ) -> Result<Option<(&'static str, u64)>> {
        self.advance(&sample, at, checked)?;
        if let Some(previous) = self.history.back() {
            let moved = movement(previous, &sample, region);
            if let Some(area) = moved.or_else(|| movement(&self.anchor, &sample, region)) {
                // Require three consecutive transitions through distinct views of
                // the same tile. A flash or a repeating blink cannot arm the watch.
                if self.motion.is_some()
                    || (self.history.len() == 3
                        && self.history.iter().enumerate().all(|(i, old)| {
                            movement(old, &sample, area).is_some()
                                && self
                                    .history
                                    .iter()
                                    .take(i)
                                    .all(|other| movement(other, old, area).is_some())
                        }))
                {
                    self.motion = Some(area);
                    self.quiet_since = Some(at);
                    self.anchor.clone_from(&sample);
                }
                self.quiet_frames = 0;
            } else if let (Some(area), Some(since)) = (self.motion, self.quiet_since) {
                self.quiet_frames += 1;
                let seconds = (at - since).as_secs();
                if seconds >= 3 && self.quiet_frames >= 5 {
                    return Ok(Some((area, seconds)));
                }
            }
        } else if self.motion.is_some() {
            // The first post-layout sample establishes a new baseline only.
            self.anchor.clone_from(&sample);
            self.quiet_since = Some(at);
        }
        if self.history.len() == 3 {
            self.history.pop_front();
        }
        self.history.push_back(sample);
        Ok(None)
    }
}

#[cfg(test)]
mod activity_tests {
    use super::*;

    fn image(level: u8) -> Vec<u8> {
        let mut pixels = vec![0; SIDE * SIDE * 3];
        pixels[..96].fill(level);
        pixels
    }

    #[test]
    fn phase152_static_noise_flash_blink_and_other_areas_never_arm() {
        for (levels, region) in [
            ([0, 0, 0, 0], ""),
            ([0, 8, 16, 24], ""),
            ([0, 200, 0, 0], ""),
            ([0, 200, 0, 200], ""),
            ([0, 70, 140, 210], "bottom right"),
        ] {
            let mut watch = Activity::default();
            let start = Instant::now();
            for i in 0..24 {
                let mut pixels = image(levels[i.min(11) % 4]);
                pixels[96..96 + 31 * 3].fill((i * 9) as u8);
                let at = start + Duration::from_millis(i as u64 * 500);
                assert_eq!(watch.observe(pixels, at, at, region).unwrap(), None);
                assert!(watch.motion.is_none());
            }
        }
    }

    #[test]
    fn phase152_motion_restarts_quiet_and_updates_area() {
        let mut watch = Activity::default();
        let start = Instant::now();
        for i in 0..=15 {
            let mut pixels = image(70 * i.min(3) as u8);
            if i >= 9 {
                pixels[96..192].fill(200);
            }
            let at = start + Duration::from_millis(i * 500);
            let result = watch.observe(pixels, at, at, "").unwrap();
            assert_eq!(result, (i == 15).then_some(("top center", 3)));
        }
    }

    #[test]
    fn phase152_relayout_requires_a_new_quiet_interval_and_prior_motion() {
        for armed in [false, true] {
            for spacing in [500, 1000] {
                let mut watch = Activity::default();
                let start = Instant::now();
                for i in 0..=3 {
                    let at = start + Duration::from_millis(i * 500);
                    let level = if armed { 70 * i as u8 } else { 0 };
                    assert_eq!(watch.observe(image(level), at, at, "").unwrap(), None);
                }
                // Both gaps are 900 ms. Skipping the discarded clock would appear to be 1800 ms.
                let discarded = start + Duration::from_millis(2400);
                watch
                    .relayout(image(35), discarded, discarded + Duration::from_millis(800))
                    .unwrap();
                let baseline = start + Duration::from_millis(3300);
                for i in 0..=6 {
                    let at = baseline + Duration::from_millis(i * spacing);
                    let result = watch.observe(image(210), at, at, "").unwrap();
                    assert_eq!(watch.last_movement(), None);
                    let seconds = (at - baseline).as_secs();
                    if armed && i >= 5 && seconds >= 3 {
                        assert_eq!(result, Some(("top left", seconds)));
                        break;
                    }
                    assert_eq!(result, None);
                }
            }
        }
    }

    #[test]
    fn phase152_consecutive_relayouts_preserve_only_continuity() {
        let mut watch = Activity::default();
        let start = Instant::now();
        let at = |i: u64| start + Duration::from_millis(900 * i);
        for i in 0..=3 {
            assert_eq!(
                watch
                    .observe(image(70 * i as u8), at(i), at(i), "")
                    .unwrap(),
                None
            );
        }
        for i in 4..=8 {
            let mut discarded = image(0);
            discarded[96..192].fill(200);
            watch.relayout(discarded, at(i), at(i + 1)).unwrap();
            assert_eq!(watch.last_movement(), None);
            assert!(watch.anchor.is_empty() && watch.history.is_empty());
        }
        assert!(watch.observe(image(210), at(8), at(8), "").is_err());
        assert!(watch.observe(image(210), at(10), at(10), "").is_err());
        assert!(watch.observe(image(210), at(9), at(11), "").is_err());
        for i in 9..=14 {
            let result = watch.observe(image(210), at(i), at(i), "").unwrap();
            assert_eq!(result, (i == 14).then_some(("top left", 4)));
        }
    }

    #[test]
    fn phase152_gap_stale_repeated_and_incomplete_samples_fail_closed() {
        for (millis, delay, size) in [
            (6000, 0, SIDE * SIDE * 3),
            (4500, 1600, SIDE * SIDE * 3),
            (4000, 0, SIDE * SIDE * 3),
            (4500, 0, 10),
        ] {
            let start = Instant::now();
            let mut watch = Activity::default();
            for i in 0..=8 {
                let at = start + Duration::from_millis(i * 500);
                assert_eq!(
                    watch
                        .observe(image(70 * i.min(3) as u8), at, at, "")
                        .unwrap(),
                    None
                );
            }
            let at = start + Duration::from_millis(millis);
            let mut sample = image(210);
            sample.truncate(size);
            let checked = at + Duration::from_millis(delay);
            assert!(watch.observe(sample.clone(), at, checked, "").is_err());
            assert!(watch.relayout(sample, at, checked).is_err());
        }
    }
}

#[cfg(test)]
mod attribution_tests {
    use super::*;
    use crate::model::Target;

    fn fixture() -> (Frame, Vec<u16>) {
        let mut f = Frame { source: "Accessibility".into(), ..Frame::default() };
        f.window.bounds = Rect { x: -20., y: 5., w: 192., h: 96. };
        f.targets.push(Target {
            role: "AXButton".into(),
            label: "private title secret".into(),
            rect: Rect { x: -20., y: 5., w: 16., h: 8. },
            ..Default::default()
        });
        let points = (0..8).flat_map(|y| (0..8).map(move |x| y * 96 + x)).collect();
        (f, points)
    }

    #[test]
    fn phase202_focus_excludes_sensitive_neighbors_and_expired_changes() {
        let (f, points) = fixture();
        let window = f.window.bounds;
        let mut detector = Visual::default();
        detector.points[0] = points;
        let neighbor = Cover { role: None, rect: Rect {
            x: window.x + window.w / 4., y: window.y + window.h / 4., w: 2., h: 2.,
        }};
        detector.locate(window, &[], "top left", 3, Instant::now());
        assert_eq!(detector.focus_area(3, window, &[]), Some("top left"));
        assert!(detector.focus_area(3, window, &[neighbor]).is_none());
        assert!(detector.focus_area(4, window, &[]).is_none());
        detector.locate(window, &[], "top left", 3, Instant::now() - Duration::from_secs(61));
        assert!(detector.focus_area(3, window, &[]).is_none());
    }

    #[test]
    fn phase199_one_byte_of_noise_retires_the_location_without_reporting_a_change() {
        let (f, points) = fixture();
        let mut detector = Visual::default();
        let mut sample = vec![0; SIDE * SIDE * 3];
        detector.observe_report(sample.clone(), 1, "").unwrap();
        detector.points[0] = points;
        detector.locate(f.window.bounds, &[], "top left", 1, Instant::now());
        assert!(detector.location(1).is_some());
        sample[0] = 1;
        assert!(detector.observe_report(sample, 2, "").unwrap().is_empty());
        assert!(detector.location(1).is_none());
    }

    #[test]
    fn phase199_location_requires_one_compact_safe_quarter_and_current_number() {
        let (f, points) = fixture();
        let window = f.window.bounds;
        let mut detector = Visual::default();
        let at = Instant::now();
        detector.points[0] = points.clone();
        detector.locate(window, &[], "top left", 2, at);
        assert!(detector.location(2).unwrap().contains("upper left quarter"));
        assert!(detector.location(1).is_none());
        detector.geometry_changed();
        assert!(detector.location(2).is_none());
        detector.points[0] = points.clone();
        detector.locate(window, &[], "top left", 2, at);
        assert!(detector.location(2).is_none());
        detector.dirty[0] = false;
        detector.locate(window, &[], "top left", 2, at - Duration::from_secs(61));
        assert!(detector.location(2).is_none());
        let veto = Cover { role: None, rect: Rect { x: 8., y: 16., w: 5., h: 4. } };
        detector.locate(window, &[veto], "top left", 2, at);
        assert!(detector.location(2).is_none());
        for invalid in [vec![], (0..16).collect(), vec![0, 1, 96, 97, 14*96+14, 15*96+15],
                        (0..32).map(|p| p%2*96 + p/2 + 8).collect()] {
            detector.points[0] = invalid;
            detector.locate(window, &[], "top left", 2, at);
            assert!(detector.location(2).is_none());
        }
    }

    fn suffix(f: &Frame, points: &[u16]) -> Option<&'static str> {
        let controls = covers(f, "");
        attribute(f.window.bounds, points, &controls, &controls)
    }

    #[test]
    fn phase164_single_button_change_reports_role_only() {
        let (mut f, points) = fixture();
        assert_eq!(suffix(&f, &points), Some(" near a button"));
        f.restricted = true;
        assert_eq!(suffix(&f, &points), None);
        f.restricted = false;
        f.targets[0].rect.w = 12.;
        assert_eq!(suffix(&f, &points), Some(" near a button"));
        f.targets[0].rect.w = 10.;
        assert_eq!(suffix(&f, &points), None);
        f.targets[0].role = "AXPrivateRole".into();
        assert_eq!(suffix(&f, &points), None);
    }

    #[test]
    fn phase164_uncovered_change_and_split_coverage() {
        let (mut f, points) = fixture();
        f.targets[0].rect.w = 2.;
        assert_eq!(suffix(&f, &points), Some(" outside the mapped controls"));
        let mut other = f.targets[0].clone();
        other.rect.x += 2.;
        f.scene_signals.push(other);
        assert_eq!(suffix(&f, &points), None);
        assert_eq!(suffix(&f, &(0..32).collect::<Vec<_>>()), None);
    }

    #[test]
    fn phase164_protected_or_editable_overlap_suppresses_suffix() {
        for protected in [true, false] {
            let (mut f, points) = fixture();
            let mut field = f.targets[0].clone();
            field.protected = protected;
            field.editable = !protected;
            field.rect.x = -6.;
            field.rect.w = 150.;
            f.scene_signals.push(field);
            let c = covers(&f, "top left");
            assert_eq!(attribute(f.window.bounds, &points, &c, &c), None);
        }
    }

    #[test]
    fn phase164_rect_moved_between_reads_falls_back_to_area_only() {
        let (mut f, points) = fixture();
        let before = covers(&f, "");
        f.targets[0].rect.x += 1.;
        let after = covers(&f, "");
        assert_eq!(attribute(f.window.bounds, &points, &before, &after), None);
    }

    #[test]
    fn phase164_nested_smallest_wins_and_equal_tie_is_ambiguous() {
        let (mut f, points) = fixture();
        let mut nested = f.targets[0].clone();
        nested.role = "AXImage".into();
        nested.rect.w = 12.;
        f.scene_signals.push(nested);
        assert_eq!(suffix(&f, &points), Some(" near an image"));
        f.scene_signals[0].rect.w = 16.;
        assert_eq!(suffix(&f, &points), None);
    }

    #[test]
    fn phase164_regional_watch_ignores_out_of_scope_targets() {
        let (f, _) = fixture();
        assert!(covers(&f, "bottom right").iter().all(|c| c.role.is_none()));
        assert_eq!(covers(&f, "top left").len(), 1);
    }

    #[test]
    fn phase164_boundary_overlap_vetoes_but_never_names_a_neighbor() {
        let (mut f, points) = fixture();
        assert_eq!(attribute(f.window.bounds, &points, &[], &[]), None);
        let mut other = f.targets[0].clone();
        other.rect = Rect { x: 10., y: 20., w: 12., h: 5. };
        f.targets.push(other);
        for (x, width) in [(-20., 150.), (-120., 116.)] {
            f.targets[0].rect.x = x;
            f.targets[0].rect.w = width;
            let boundary = covers(&f, "top left");
            assert_eq!(attribute(f.window.bounds, &points, &boundary, &boundary), None, "{x}");
            let inside = &boundary[1..];
            assert_eq!(attribute(f.window.bounds, &points, &boundary, inside), None);
            assert_eq!(attribute(f.window.bounds, &points, inside, &boundary), None);
        }
        f.targets[0].rect.y += 10.;
        let clear = covers(&f, "top left");
        assert_eq!(attribute(f.window.bounds, &points, &clear, &clear), Some(" outside the mapped controls"));
        let inside = &clear[1..];
        assert_eq!(attribute(f.window.bounds, &points, &clear, inside), Some(" outside the mapped controls"));
    }

    #[test]
    fn phase164_outline_change_withholds_only_the_hint_until_each_area_relearns() {
        let (_, points) = fixture();
        for first in [false, true] {
            let mut detector = Visual::default();
            let mut sample = vec![0; SIDE * SIDE * 3];
            for _ in 0..2 {
                detector.observe(sample.clone(), first).unwrap();
            }
            // Geometry changes early, then stays fixed through confirmation.
            for (offset, value, area, hint) in [
                (0, 200, "top left", false),
                (0, 0, "top left", true),
                (32, 200, "top center", false),
                (32, 0, "top center", true),
            ] {
                for &p in &points {
                    sample[(p as usize + offset) * 3] = value;
                }
                let mut changed = Vec::new();
                for tick in 0..if first { 8 } else { 2 } {
                    changed.extend(detector.observe(sample.clone(), first).unwrap());
                    if tick == 0 && offset == 0 && value == 200 {
                        detector.geometry_changed();
                    }
                }
                assert_eq!(changed, [area]);
                assert_eq!(!detector.changed_points(area).is_empty(), hint);
            }
        }
    }

    #[test]
    fn phase164_geometry_change_on_report_cannot_certify_the_next_baseline() {
        let (f, points) = fixture();
        for first in [false, true] {
            let mut detector = Visual::default();
            let mut sample = vec![0; SIDE * SIDE * 3];
            for _ in 0..2 {
                detector.observe(sample.clone(), first).unwrap();
            }
            for (report, value) in [200, 0, 200].into_iter().enumerate() {
                for &p in &points {
                    sample[p as usize * 3] = value;
                }
                let mut changed = Vec::new();
                for _ in 0..if first { 8 } else { 2 } {
                    changed.extend(detector.observe(sample.clone(), first).unwrap());
                }
                assert_eq!(changed, ["top left"]);
                if report == 0 {
                    detector.geometry_changed();
                }
                let hint = suffix(&f, detector.changed_points("top left"));
                assert_eq!(hint, (report == 2).then_some(" near a button"), "report {report}");
            }
        }
    }

    #[test]
    fn phase164_only_stable_points_survive_and_reset_clears_them() {
        let (_, points) = fixture();
        for first in [true, false] {
            let mut detector = Visual::default();
            let mut sample = vec![0; SIDE * SIDE * 3];
            for i in 0..if first { 10 } else { 4 } {
                if i >= 2 {
                    for &p in &points {
                        sample[p as usize * 3] = 200;
                    }
                    for y in 0..8 {
                        sample[(y * SIDE + 16) * 3..(y * SIDE + 24) * 3].fill(if i % 2 == 0 { 100 } else { 200 });
                    }
                }
                detector.observe(sample.clone(), first).unwrap();
            }
            assert_eq!(detector.changed_points("top left"), points);
            detector = Visual::default();
            assert!(detector.changed_points("top left").is_empty());
            assert!(detector.observe(sample, first).unwrap().is_empty());
        }
    }
}
