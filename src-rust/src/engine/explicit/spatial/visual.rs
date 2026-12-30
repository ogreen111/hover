// Only region names leave the watch. Samples are never attached to a Frame,
// serialized, journaled, or sent to a provider.
use anyhow::{ensure, Result};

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
    baseline: Vec<u8>,
    ready: [bool; 9],
}

fn different(a: &[u8], b: &[u8]) -> bool {
    a.iter().zip(b).any(|(a, b)| a.abs_diff(*b) >= 28)
}

impl Visual {
    pub(super) fn observe(&mut self, sample: Vec<u8>) -> Result<Vec<&'static str>> {
        ensure!(sample.len() == SIDE * SIDE * 3, "Incomplete visual sample.");
        let last = std::mem::replace(&mut self.previous, sample);
        if last.is_empty() {
            self.baseline.resize(self.previous.len(), 0);
            return Ok(Vec::new());
        }
        let mut changed = Vec::new();
        for (index, name) in AREAS.iter().enumerate() {
            let start = ((index / 3) * TILE * SIDE + index % 3 * TILE) * 3;
            let rows = (0..TILE).map(|y| {
                let offset = start + y * SIDE * 3;
                offset..offset + TILE * 3
            });
            // Ignore small cursor-like changes and require two similar samples
            // per region. Motion elsewhere must not suppress a stable update.
            let mut moving = 0;
            let mut persistent = 0;
            for row in rows.clone() {
                for offset in row.step_by(3) {
                    let pixel = offset..offset + 3;
                    let now = &self.previous[pixel.clone()];
                    let before = &last[pixel.clone()];
                    let base = &self.baseline[pixel];
                    if different(now, before) {
                        moving += 1;
                    } else if different(now, base) && different(before, base) {
                        persistent += 1;
                    }
                }
            }
            if moving >= 32 || (self.ready[index] && persistent < 32) {
                continue;
            }
            if self.ready[index] {
                changed.push(*name);
            }
            self.ready[index] = true;
            for row in rows {
                self.baseline[row.clone()].copy_from_slice(&self.previous[row]);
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
        assert!(watch.observe(vec![0; 4]).is_err());
        let blank = vec![0; SIDE * SIDE * 3];
        let mut read = |pixels: &Vec<u8>| watch.observe(pixels.clone()).unwrap();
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
}
