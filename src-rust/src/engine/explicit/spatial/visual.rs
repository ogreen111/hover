// Only region names leave the watch. Samples are never attached to a Frame,
// serialized, journaled, or sent to a provider.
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
    previous: Vec<u8>,
    streak: Vec<u8>,
    baseline: Vec<u8>,
    ready: [[bool; 4]; 9],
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
            let point = (
                window.x + (x as f64 + 0.5) * window.w / SIDE as f64,
                window.y + (y as f64 + 0.5) * window.h / SIDE as f64,
            );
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

impl Visual {
    pub(super) fn observe(&mut self, sample: Vec<u8>, first_change: bool) -> Result<Vec<&'static str>> {
        ensure!(sample.len() == SIDE * SIDE * 3, "Incomplete visual sample.");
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
            let mut updates = [0usize; 4];
            for (part, moving) in motion.iter_mut().enumerate() {
                for row in rows(part) {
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
                        if first_change {
                            let streak = &mut self.streak[offset / 3];
                            *streak = if changed { streak.saturating_add(1) } else { 0 };
                            updates[part] += usize::from(*streak >= 7);
                        } else {
                            updates[part] += usize::from(changed);
                        }
                    }
                }
            }
            // Preserve cursor tolerance across the area. Only isolate moving
            // parts when motion would otherwise suppress the entire area.
            let quiet = motion.iter().sum::<usize>() < 32;
            let stable = motion.map(|pixels| quiet || pixels < 8);
            let persistent = (0..4)
                .filter(|&part| stable[part] && self.ready[index][part])
                .map(|part| updates[part])
                .sum::<usize>();
            // Keep the original 32-pixel threshold across the entire area.
            if persistent >= 32 {
                changed.push(*name);
                // Relearn unsettled parts to avoid counting one transition twice.
                self.ready[index] = [false; 4];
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
