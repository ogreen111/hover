//! Appearance choices shared by all four local windows.
//!
//! Omarchy is an opt-in choice on Linux. Its palette is read with byte caps and
//! is only used when the checked interface colours meet contrast thresholds.
use crate::settings::Prefs;
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::SystemTime,
};

#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
    Omarchy,
}

/// How the box around a desktop target is drawn.
#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Highlight {
    #[default]
    Corners,
    Outline,
    Tinted,
}

#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HighlightSize {
    #[default]
    Standard,
    Large,
}

/// The size of the cursor the command bar collapses to.
#[derive(Debug, Default, Copy, Clone, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorSize {
    Small,
    #[default]
    Standard,
    Large,
}

/// Largest `colors.toml` Hover reads. Omarchy's own files are under 1 KiB.
pub const MAX_COLORS_BYTES: u64 = 16 * 1024;
/// Largest `theme.name` Hover reads.
pub const MAX_NAME_BYTES: u64 = 128;
const MAX_NAME_CHARS: usize = 48;

/// Colour roles in `public/theme.css`, each read from the first Omarchy key that is set.
const ROLES: [(&str, &[&str]); 9] = [
    ("background", &["background"]),
    ("foreground", &["foreground"]),
    ("accent", &["accent"]),
    ("red", &["red"]),
    ("green", &["green"]),
    ("yellow", &["yellow"]),
    ("orange", &["orange"]),
    ("magenta", &["magenta"]),
    ("cyan", &["cyan"]),
];

/// The built-in palettes, matching the `:root` blocks in `public/theme.css`.
const LIGHT: [&str; 9] = [
    "#ffffff", "#09101d", "#2468b5", "#b53226", "#27836c", "#e6c17c", "#f96b1a", "#a78bfa",
    "#38bdf8",
];
const DARK: [&str; 9] = [
    "#0f1622", "#eef3fa", "#6aa5ee", "#f0796d", "#4cc3a0", "#e9c47e", "#ff8b4d", "#b7a1ff",
    "#5ccff8",
];

/// WCAG 2.1 minimum for normal text.
pub const TEXT_CONTRAST: f64 = 4.5;
/// WCAG 2.1 minimum for large text and interface accents.
pub const UI_CONTRAST: f64 = 3.0;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Omarchy {
    pub name: String,
    pub dark: bool,
    /// All nine roles, or `None` when a pair failed contrast and the built-in
    /// palette for `dark` applies instead.
    pub colors: Option<Map<String, Value>>,
    /// The first pair that failed contrast.
    pub low_contrast: Option<&'static str>,
}

fn color(raw: &str) -> Option<String> {
    let hex = raw.strip_prefix('#')?;
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => Some(format!("#{}", hex.to_ascii_lowercase())),
        3 => Some(hex.chars().fold(String::from("#"), |mut s, c| {
            let c = c.to_ascii_lowercase();
            s.push(c);
            s.push(c);
            s
        })),
        _ => None,
    }
}

pub fn rgb(hex: &str) -> Option<[u8; 3]> {
    let hex = color(hex)?;
    let channel = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    Some([channel(1)?, channel(3)?, channel(5)?])
}

/// A colour in Oklab, the space `color-mix(in oklab, …)` interpolates in.
#[derive(Debug, Copy, Clone)]
struct Lab([f64; 3]);

impl Lab {
    fn hex(hex: &str) -> Option<Self> {
        let linear = rgb(hex)?.map(|c| {
            let c = f64::from(c) / 255.;
            if c <= 0.04045 {
                c / 12.92
            } else {
                ((c + 0.055) / 1.055).powf(2.4)
            }
        });
        let [r, g, b] = linear;
        let l = (0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b).cbrt();
        let m = (0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b).cbrt();
        let s = (0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b).cbrt();
        Some(Lab([
            0.210_454_255_3 * l + 0.793_617_785 * m - 0.004_072_046_8 * s,
            1.977_998_495_1 * l - 2.428_592_205 * m + 0.450_593_709_9 * s,
            0.025_904_037_1 * l + 0.782_771_766_2 * m - 0.808_675_766 * s,
        ]))
    }

    /// The nearest sRGB colour, clipping anything outside the gamut.
    fn to_hex(self) -> String {
        let [r, g, b] = self.linear().map(|c| {
            let c = c.clamp(0., 1.);
            let c = if c <= 0.003_130_8 {
                c * 12.92
            } else {
                1.055 * c.powf(1. / 2.4) - 0.055
            };
            (c * 255.).round() as u8
        });
        format!("#{r:02x}{g:02x}{b:02x}")
    }

    /// `color-mix(in oklab, self p, other)`.
    fn mix(self, p: f64, other: Lab) -> Lab {
        Lab(std::array::from_fn(|i| {
            self.0[i] * p + other.0[i] * (1. - p)
        }))
    }

    /// WCAG relative luminance after clipping to sRGB.
    fn luminance(self) -> f64 {
        let [r, g, b] = self.linear().map(|c| c.clamp(0., 1.));
        0.2126 * r + 0.7152 * g + 0.0722 * b
    }

    fn linear(self) -> [f64; 3] {
        let [l, a, b] = self.0;
        let l_ = (l + 0.396_337_777_4 * a + 0.215_803_757_3 * b).powi(3);
        let m_ = (l - 0.105_561_345_8 * a - 0.063_854_172_8 * b).powi(3);
        let s_ = (l - 0.089_484_177_5 * a - 1.291_485_548 * b).powi(3);
        let r = 4.076_741_662_1 * l_ - 3.307_711_591_3 * m_ + 0.230_969_929_2 * s_;
        let g = -1.268_438_004_6 * l_ + 2.609_757_401_1 * m_ - 0.341_319_396_5 * s_;
        let b = -0.004_196_086_3 * l_ - 0.703_418_614_7 * m_ + 1.707_614_701 * s_;
        [r, g, b]
    }
}

/// WCAG 2.1 contrast ratio between two relative luminances.
pub fn contrast_ratio(a: f64, b: f64) -> f64 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn contrast(a: Lab, b: Lab) -> f64 {
    contrast_ratio(a.luminance(), b.luminance())
}

/// A text colour as `public/app.css` mixes it: `share` of one role over
/// `foreground` of the foreground mixed into the background.
#[derive(Debug, Copy, Clone, PartialEq)]
struct Recipe {
    role: usize,
    share: f64,
    foreground: f64,
}

impl Recipe {
    fn paint(self, roles: &[Lab; 9]) -> Lab {
        let [bg, fg, ..] = *roles;
        roles[self.role].mix(self.share, fg.mix(self.foreground, bg))
    }
}

/// Every text colour `public/app.css` builds from the theme roles, as
/// `(role, share, foreground)`. A test keeps it equal to the stylesheet.
const TEXT_RECIPES: [(usize, f64, f64); 129] = [
    (2, 0.0, 0.0),
    (2, 0.0, 0.02),
    (2, 0.0, 0.06),
    (2, 0.0, 0.2),
    (2, 0.0, 0.37),
    (2, 0.0, 0.45),
    (2, 0.0, 0.72),
    (2, 0.0, 0.8),
    (2, 0.0, 0.95),
    (2, 0.0, 1.0),
    (2, 0.06, 0.91),
    (2, 0.07, 0.97),
    (2, 0.08, 0.78),
    (2, 0.09, 0.92),
    (2, 0.1, 0.66),
    (2, 0.1, 0.95),
    (2, 0.14, 0.58),
    (2, 0.14, 0.7),
    (2, 0.14, 0.94),
    (2, 0.15, 0.94),
    (2, 0.15, 0.96),
    (2, 0.16, 0.77),
    (2, 0.16, 0.86),
    (2, 0.16, 0.95),
    (2, 0.17, 0.75),
    (2, 0.17, 0.94),
    (2, 0.18, 0.65),
    (2, 0.18, 0.97),
    (2, 0.18, 1.0),
    (2, 0.19, 0.63),
    (2, 0.19, 1.0),
    (2, 0.2, 0.58),
    (2, 0.2, 0.61),
    (2, 0.2, 0.62),
    (2, 0.2, 0.7),
    (2, 0.2, 0.73),
    (2, 0.2, 0.85),
    (2, 0.2, 0.95),
    (2, 0.2, 0.97),
    (2, 0.21, 0.88),
    (2, 0.21, 0.95),
    (2, 0.22, 0.53),
    (2, 0.22, 0.63),
    (2, 0.22, 0.87),
    (2, 0.22, 0.96),
    (2, 0.23, 0.93),
    (2, 0.23, 0.96),
    (2, 0.24, 0.98),
    (2, 0.25, 0.64),
    (2, 0.25, 0.7),
    (2, 0.25, 0.85),
    (2, 0.26, 0.72),
    (2, 0.26, 1.0),
    (2, 0.27, 0.62),
    (2, 0.27, 0.76),
    (2, 0.29, 0.66),
    (2, 0.29, 0.7),
    (2, 0.29, 0.8),
    (2, 0.3, 0.59),
    (2, 0.3, 0.67),
    (2, 0.3, 0.8),
    (2, 0.3, 0.95),
    (2, 0.32, 0.77),
    (2, 0.32, 0.82),
    (2, 0.33, 0.88),
    (2, 0.34, 0.68),
    (2, 0.35, 0.94),
    (2, 0.36, 1.0),
    (2, 0.37, 0.65),
    (2, 0.37, 0.88),
    (2, 0.38, 0.85),
    (2, 0.38, 0.89),
    (2, 0.4, 0.75),
    (2, 0.4, 0.83),
    (2, 0.4, 1.0),
    (2, 0.42, 0.65),
    (2, 0.42, 0.68),
    (2, 0.46, 0.98),
    (2, 0.49, 1.0),
    (2, 0.5, 1.0),
    (2, 0.51, 1.0),
    (2, 0.53, 1.0),
    (2, 0.55, 0.92),
    (2, 0.56, 1.0),
    (2, 0.59, 1.0),
    (2, 0.6, 1.0),
    (2, 0.64, 1.0),
    (2, 0.67, 1.0),
    (2, 0.68, 0.65),
    (2, 0.68, 0.72),
    (2, 0.69, 1.0),
    (2, 0.7, 0.67),
    (2, 0.7, 0.88),
    (2, 0.7, 0.9),
    (2, 0.74, 0.9),
    (2, 0.75, 0.7),
    (2, 0.75, 0.8),
    (2, 0.75, 1.0),
    (2, 0.78, 0.65),
    (2, 0.8, 0.85),
    (2, 0.82, 1.0),
    (2, 0.85, 0.95),
    (2, 0.97, 1.0),
    (2, 1.0, 0.0),
    (3, 0.14, 0.0),
    (3, 0.15, 1.0),
    (3, 0.2, 1.0),
    (3, 0.65, 1.0),
    (3, 0.71, 1.0),
    (3, 0.8, 0.9),
    (3, 0.82, 0.73),
    (3, 0.85, 0.95),
    (3, 0.9, 0.7),
    (4, 0.14, 0.0),
    (4, 0.75, 1.0),
    (4, 0.85, 1.0),
    (5, 0.19, 0.0),
    (5, 0.4, 0.21),
    (5, 0.48, 0.0),
    (5, 0.8, 0.0),
    (6, 0.11, 1.0),
    (6, 0.12, 1.0),
    (6, 0.18, 1.0),
    (6, 0.35, 0.04),
    (7, 0.06, 0.96),
    (7, 0.58, 1.0),
    (7, 0.65, 1.0),
    (8, 0.26, 1.0),
    (8, 0.28, 0.92),
];

/// Text on the page background and on a hovered row. A pair the built-in
/// palettes themselves keep below WCAG text contrast (text on an accent
/// fill, a placeholder under the pointer) is deliberately subdued and is
/// left to the explicit checks.
static TEXT_PAIRS: LazyLock<Vec<(Recipe, bool)>> = LazyLock::new(|| {
    let builtin = [LIGHT, DARK].map(|p| p.map(|c| Lab::hex(c).unwrap()));
    TEXT_RECIPES
        .into_iter()
        .map(|(role, share, foreground)| Recipe {
            role,
            share,
            foreground,
        })
        .flat_map(|r| [(r, false), (r, true)])
        .filter(|&(r, hovered)| {
            builtin
                .iter()
                .all(|roles| contrast(r.paint(roles), surface(roles, hovered)) >= TEXT_CONTRAST)
        })
        .collect()
});

fn surface(roles: &[Lab; 9], hovered: bool) -> Lab {
    if hovered {
        roles[2].mix(0.12, roles[0])
    } else {
        roles[0]
    }
}

/// Check the pairs Hover draws, mixed as `public/app.css` mixes them, and
/// return the first that misses its WCAG 2.1 minimum.
fn readable(c: &Map<String, Value>) -> Result<(), &'static str> {
    let mut roles = [Lab([0.; 3]); 9];
    for (slot, (name, _)) in roles.iter_mut().zip(ROLES) {
        *slot = c
            .get(name)
            .and_then(Value::as_str)
            .and_then(Lab::hex)
            .ok_or("palette")?;
    }
    let [bg, fg, accent, red, .., cyan] = roles;
    let text = |p: f64| fg.mix(p, bg);
    let approval = accent.mix(0.33, text(0.88));
    let checks = [
        ("approval text", approval, bg, TEXT_CONTRAST),
        (
            "approval text",
            approval,
            cyan.mix(0.10, text(0.01)),
            TEXT_CONTRAST,
        ),
        (
            "approval button",
            accent.mix(0.35, text(0.94)),
            text(0.01),
            TEXT_CONTRAST,
        ),
    ]
    .into_iter()
    .chain(TEXT_PAIRS.iter().map(|&(r, hovered)| {
        (
            "interface text",
            r.paint(&roles),
            surface(&roles, hovered),
            TEXT_CONTRAST,
        )
    }))
    .chain([
        (
            "primary button",
            bg,
            accent.mix(0.46, text(0.98)),
            TEXT_CONTRAST,
        ),
        (
            "primary button",
            bg,
            accent.mix(0.65, text(0.82)),
            TEXT_CONTRAST,
        ),
        ("danger text", red.mix(0.85, text(0.95)), bg, TEXT_CONTRAST),
        ("focus ring", accent.mix(0.69, bg), bg, UI_CONTRAST),
    ]);
    match checks
        .into_iter()
        .find(|&(_, a, b, min)| contrast(a, b) < min)
    {
        Some((name, ..)) => Err(name),
        None => Ok(()),
    }
}

/// The shade of a chosen accent that one of the built-in modes paints. The
/// pick is kept when the interface passes the same contrast checks as an
/// Omarchy palette with it. Otherwise its lightness moves the shortest way
/// that passes, towards the foreground or towards the built-in accent.
pub fn accent_for(accent: &str, dark: bool) -> Option<String> {
    const STEPS: u32 = 50;
    let builtin = if dark { DARK } else { LIGHT };
    let pick = Lab::hex(accent)?;
    let targets = [Lab::hex(builtin[1])?.0[0], Lab::hex(builtin[2])?.0[0]];
    let mut colors: Map<String, Value> = ROLES
        .iter()
        .zip(builtin)
        .map(|((role, _), value)| (role.to_string(), value.into()))
        .collect();
    (0..=STEPS)
        .flat_map(|step| targets.map(|target| (f64::from(step) / f64::from(STEPS), target)))
        .find_map(|(t, target)| {
            // Hue survives the whole way. Chroma only fades near the end.
            let chroma = 1. - t * t * t;
            let shade = Lab([
                pick.0[0] + (target - pick.0[0]) * t,
                pick.0[1] * chroma,
                pick.0[2] * chroma,
            ])
            .to_hex();
            colors.insert("accent".into(), shade.as_str().into());
            readable(&colors).is_ok().then_some(shade)
        })
}

/// Read a regular file of at most `max` bytes. Larger files, directories,
/// FIFOs, devices, dangling links and non-UTF-8 text are rejected. The read
/// itself is capped, so a file that grows after the size check is still
/// never read past `max + 1` bytes.
pub fn read_bounded(path: &Path, max: u64) -> Option<String> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max {
        return None;
    }
    let mut options = File::options();
    options.read(true);
    // Keep directory links for the active theme. Do not follow a swapped
    // final symlink or wait on a FIFO between the metadata check and open.
    #[cfg(target_os = "linux")]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW | libc::O_NOCTTY);
    }
    let file = options.open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > max {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// All nine roles, or the first pair that failed contrast.
pub type Verdict = Result<Map<String, Value>, &'static str>;

/// Read the flat `key = "value"` pairs of an Omarchy `colors.toml` and check
/// that the result is readable.
pub fn parse(text: &str) -> Option<(bool, Verdict)> {
    let mut found = Map::new();
    for line in text.lines() {
        let mut quoted = false;
        let end = line
            .char_indices()
            .find(|&(_, c)| {
                quoted ^= c == '"';
                c == '#' && !quoted
            })
            .map_or(line.len(), |(i, _)| i);
        let Some((key, value)) = line[..end].split_once('=') else {
            continue;
        };
        if let Some(c) = color(value.trim().trim_matches(['"', '\''])) {
            found.insert(key.trim().to_string(), Value::String(c));
        }
    }
    let pick = |keys: &[&str]| keys.iter().find_map(|k| found.get(*k)).cloned();
    let background = pick(&["background"])?;
    pick(&["foreground"])?;
    pick(&["accent"])?;
    // Built-in fallbacks follow the background, not the file's own mode key.
    let dark = Lab::hex(background.as_str()?)?.luminance() < 0.18;
    let builtin = if dark { DARK } else { LIGHT };
    let colors: Map<String, Value> = ROLES
        .iter()
        .zip(builtin)
        .map(|((role, keys), default)| {
            (
                role.to_string(),
                pick(keys).unwrap_or_else(|| default.into()),
            )
        })
        .collect();
    let verdict = readable(&colors).map(|()| colors);
    Some((dark, verdict))
}

/// The active theme directory. Releases before 3.0 kept it under `~/.config`.
pub fn omarchy_dir(home: &Path) -> Option<PathBuf> {
    [
        ".local/state/omarchy/current/theme",
        ".config/omarchy/current/theme",
    ]
    .into_iter()
    .map(|p| home.join(p))
    .find(|p| p.join("colors.toml").is_file())
}

fn title(name: &str) -> Option<String> {
    let name = name.trim();
    if name.is_empty()
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
    {
        return None;
    }
    let titled = name
        .split(['-', '_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c).collect::<String>())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ");
    (!titled.is_empty() && titled.chars().count() <= MAX_NAME_CHARS).then_some(titled)
}

pub fn omarchy_in(home: &Path) -> Option<Omarchy> {
    let dir = omarchy_dir(home)?;
    let text = read_bounded(&dir.join("colors.toml"), MAX_COLORS_BYTES)?;
    let (dark, verdict) = parse(&text)?;
    let name = dir
        .parent()
        .and_then(|p| read_bounded(&p.join("theme.name"), MAX_NAME_BYTES))
        .and_then(|n| title(&n))
        .unwrap_or_else(|| "Omarchy".into());
    let (colors, low_contrast) = match verdict {
        Ok(colors) => (Some(colors), None),
        Err(pair) => (None, Some(pair)),
    };
    Some(Omarchy {
        name,
        dark,
        colors,
        low_contrast,
    })
}

#[cfg(target_os = "linux")]
fn home() -> Option<PathBuf> {
    dirs::home_dir()
}
#[cfg(not(target_os = "linux"))]
fn home() -> Option<PathBuf> {
    None
}

pub fn omarchy() -> Option<Omarchy> {
    omarchy_in(&home()?)
}

/// Changes whenever `omarchy theme set` rewrites the active palette. Nothing
/// is checked unless the Omarchy theme is chosen.
pub fn omarchy_stamp(theme: Theme) -> Option<(SystemTime, u64, Option<SystemTime>)> {
    if theme != Theme::Omarchy {
        return None;
    }
    let dir = omarchy_dir(&home()?)?;
    let colors = fs::metadata(dir.join("colors.toml")).ok()?;
    let name = dir
        .parent()
        .and_then(|p| fs::metadata(p.join("theme.name")).ok())
        .and_then(|m| m.modified().ok());
    Some((colors.modified().ok()?, colors.len(), name))
}

/// What the windows need to paint. Omarchy files are read only when chosen.
pub fn appearance(prefs: &Prefs) -> Value {
    let theme = prefs.theme;
    let available = cfg!(target_os = "linux");
    let omarchy = (theme == Theme::Omarchy).then(omarchy).flatten();
    let accent = (!prefs.accent.is_empty()).then(|| {
        json!({
            "pick": prefs.accent,
            "light": accent_for(&prefs.accent, false),
            "dark": accent_for(&prefs.accent, true),
        })
    });
    json!({
        "theme": theme,
        "omarchy": omarchy,
        "omarchy_available": available,
        "accent": accent,
        "highlight": prefs.highlight,
        "highlight_size": prefs.highlight_size,
        "cursor_size": prefs.cursor_size,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    use regex::Regex;
    use std::collections::HashMap;

    fn builtin_with(accent: &str, dark: bool) -> Map<String, Value> {
        ROLES
            .iter()
            .zip(if dark { DARK } else { LIGHT })
            .map(|((role, _), default)| {
                let value = if *role == "accent" { accent } else { default };
                (role.to_string(), value.into())
            })
            .collect()
    }

    /// The swatches offered in `public/connections.js`, then awkward picks.
    const ACCENTS: [&str; 14] = [
        "#5b5bd6", "#8e4ec6", "#d6409f", "#e5700f", "#0d9488", "#64748b", "#ffff00", "#00ff00",
        "#ff0000", "#0000ff", "#00ffff", "#ffffff", "#000000", "#777777",
    ];

    #[test]
    fn every_accent_is_made_readable_in_both_modes() {
        for accent in ACCENTS {
            for dark in [false, true] {
                let shown = accent_for(accent, dark)
                    .unwrap_or_else(|| panic!("{accent} has no readable shade, dark {dark}"));
                assert_eq!(
                    readable(&builtin_with(&shown, dark)),
                    Ok(()),
                    "{accent} {shown}"
                );
            }
        }
    }

    #[test]
    fn a_readable_accent_is_kept_and_an_adjusted_one_keeps_its_hue() {
        assert_eq!(accent_for("#2468b5", false).as_deref(), Some("#2468b5"));
        assert_eq!(accent_for("#6aa5ee", true).as_deref(), Some("#6aa5ee"));
        // Pure yellow cannot be read on white, so it is darkened, not replaced.
        let [r, g, b] = rgb(&accent_for("#ffff00", false).unwrap()).unwrap();
        assert!(r > b && g > b, "{r} {g} {b}");
        assert!(r < 200 && g < 200, "{r} {g} {b}");
    }

    #[test]
    fn appearance_reports_the_accent_and_marker_choices() {
        let mut prefs = Prefs::default();
        let plain = appearance(&prefs);
        assert!(plain["accent"].is_null());
        assert_eq!(plain["highlight"], "corners");
        assert_eq!(plain["highlight_size"], "standard");
        assert_eq!(plain["cursor_size"], "standard");

        prefs.accent = "#ffff00".into();
        let chosen = appearance(&prefs);
        assert_eq!(chosen["accent"]["pick"], "#ffff00");
        assert_eq!(
            chosen["accent"]["light"],
            accent_for("#ffff00", false).unwrap()
        );
        assert_eq!(chosen["accent"]["dark"], "#ffff00");
    }

    impl Recipe {
        fn parse(value: &str, variables: &HashMap<&str, Vec<Recipe>>) -> Vec<Recipe> {
            let value = value.trim().trim_end_matches("!important").trim();
            if let Some(name) = value
                .strip_prefix("var(--theme-")
                .and_then(|v| v.strip_suffix(')'))
            {
                let only = |role, share, foreground| {
                    vec![Recipe {
                        role,
                        share,
                        foreground,
                    }]
                };
                return match name {
                    "foreground" => only(2, 0., 1.),
                    "background" => only(2, 0., 0.),
                    _ => ROLES
                        .iter()
                        .position(|(r, _)| *r == name)
                        .map_or_else(Vec::new, |role| only(role, 1., 0.)),
                };
            }
            if let Some(name) = value
                .strip_prefix("var(--")
                .and_then(|v| v.strip_suffix(')'))
            {
                return variables.get(name).cloned().unwrap_or_default();
            }
            let Some((first, rest)) = value
                .strip_prefix("color-mix(in oklab, var(--theme-")
                .and_then(|v| v.strip_suffix(')'))
                .and_then(|v| v.split_once(", "))
            else {
                return Vec::new();
            };
            let Some((name, share)) = first
                .split_once(") ")
                .and_then(|(n, p)| Some((n, p.strip_suffix('%')?.parse::<f64>().ok()? / 100.)))
            else {
                return Vec::new();
            };
            if name == "foreground" && rest.trim() == "var(--theme-background)" {
                return vec![Recipe {
                    role: 2,
                    share: 0.,
                    foreground: share,
                }];
            }
            let Some(role) = ROLES.iter().position(|(r, _)| *r == name) else {
                return Vec::new();
            };
            Recipe::parse(rest, variables)
                .into_iter()
                .filter(|base| base.share == 0.)
                .map(|base| Recipe {
                    role,
                    share,
                    foreground: base.foreground,
                })
                .collect()
        }
    }

    fn text_recipes(css: &str) -> Vec<Recipe> {
        let defined = Regex::new(r"--([\w-]+):\s*([^;}]+)").unwrap();
        let used = Regex::new(r"(?:^|[^-\w])color:\s*([^;}]+)").unwrap();
        let mut variables: HashMap<&str, Vec<Recipe>> = HashMap::new();
        for c in defined.captures_iter(css) {
            let found = Recipe::parse(&c[2], &variables);
            variables
                .entry(c.get(1).unwrap().as_str())
                .or_default()
                .extend(found);
        }
        let mut found: Vec<Recipe> = used
            .captures_iter(css)
            .flat_map(|c| Recipe::parse(&c[1], &variables))
            .collect();
        found.sort_by(|a, b| {
            (a.role, a.share, a.foreground)
                .partial_cmp(&(b.role, b.share, b.foreground))
                .unwrap()
        });
        found.dedup();
        found
    }

    const STARSHIP: &str = r##"mode = "dark"

accent = "#ff9f0a"
background = "#1C1C1E"
foreground = "#f5f5f7" # text
red = "#ff5f4a"
yellow = "#ffc27a"
green = "#ff9f0a"
cyan = "url(evil)"
"##;

    const PAPER: &str = r##"mode = "light"
accent = "#1d4ed8"
background = "#ffffff"
foreground = "#111111"
red = "#b91c1c"
green = "#15803d"
yellow = "#a16207"
orange = "#c2410c"
magenta = "#a21caf"
cyan = "#0e7490"
"##;

    const FLEXOKI_LIGHT: &str = r##"mode = "light"
accent = "#205EA6"
background = "#FFFCF0"
foreground = "#100F0F"
red = "#D14D41"
cyan = "#3AA99F"
"##;

    const TOKYO_NIGHT: &str = r##"accent = "#7aa2f7"
background = "#1a1b26"
foreground = "#a9b1d6"
red = "#f7768e"
cyan = "#449dab"
"##;

    const MATTE_BLACK: &str = r##"accent = "#e68e0d"
background = "#121212"
foreground = "#bebebe"
red = "#D35F5F"
cyan = "#bebebe"
"##;

    const ROSE_PINE_DAWN: &str = r##"accent = "#56949f"
background = "#faf4ed"
foreground = "#575279"
red = "#b4637a"
cyan = "#56949f"
"##;

    fn palette(roles: [&str; 9]) -> Map<String, Value> {
        ROLES
            .iter()
            .zip(roles)
            .map(|((r, _), c)| (r.to_string(), c.into()))
            .collect()
    }

    fn write_theme(home: &Path, colors: &[u8], name: Option<&[u8]>) -> PathBuf {
        let dir = home.join(".local/state/omarchy/current/theme");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("colors.toml"), colors).unwrap();
        if let Some(name) = name {
            fs::write(dir.parent().unwrap().join("theme.name"), name).unwrap();
        }
        dir
    }

    #[test]
    fn built_in_palettes_match_the_stylesheet_and_pass_every_check() {
        let css = include_str!("../../public/theme.css");
        for (selector, roles) in [(":root {", LIGHT), (":root[data-theme='dark'] {", DARK)] {
            let block = css
                .split(selector)
                .skip(1)
                .find(|b| b.contains("--theme-scheme"))
                .and_then(|b| b.split('}').next())
                .unwrap();
            for ((role, _), value) in ROLES.iter().zip(roles) {
                assert!(
                    block.contains(&format!("--theme-{role}: {value};")),
                    "{selector} {role}"
                );
            }
            assert_eq!(readable(&palette(roles)), Ok(()), "{selector}");
        }
    }

    #[test]
    fn text_colours_are_read_from_the_stylesheet() {
        let css = ":root { --ink: color-mix(in oklab, var(--theme-accent) 16%, color-mix(in oklab, var(--theme-foreground) 95%, var(--theme-background))); }\n.a { color: var(--ink); background-color: color-mix(in oklab, var(--theme-foreground) 5%, var(--theme-background)); }\n.b {color:color-mix(in oklab, var(--theme-green) 75%, var(--theme-foreground))}";
        let r = |role, share, foreground| Recipe {
            role,
            share,
            foreground,
        };
        assert_eq!(text_recipes(css), vec![r(2, 0.16, 0.95), r(4, 0.75, 1.)]);
        let stylesheet: Vec<(usize, f64, f64)> = text_recipes(concat!(
            include_str!("../../public/theme.css"),
            include_str!("../../public/app.css")
        ))
        .into_iter()
        .map(|g| (g.role, g.share, g.foreground))
        .collect();
        assert_eq!(
            stylesheet, TEXT_RECIPES,
            "update TEXT_RECIPES to match public/app.css"
        );
        let checked =
            |want: Recipe, hovered| TEXT_PAIRS.iter().any(|&(g, h)| g == want && h == hovered);
        assert!(checked(r(2, 0.22, 0.53), false) && checked(r(2, 0.27, 0.62), true));
        assert!(!checked(r(2, 0., 0.02), false), "text on an accent fill");
    }

    #[test]
    fn contrast_matches_wcag_reference_values() {
        let l = |h| Lab::hex(h).unwrap().luminance();
        assert!((l("#ffffff") - 1.).abs() < 1e-6);
        assert!(l("#000000").abs() < 1e-6);
        assert!((contrast_ratio(l("#000000"), l("#ffffff")) - 21.).abs() < 1e-3);
        assert!((contrast_ratio(l("#777777"), l("#ffffff")) - 4.48).abs() < 0.01);
        let mid = Lab::hex("#000000")
            .unwrap()
            .mix(0.5, Lab::hex("#ffffff").unwrap());
        assert!((mid.luminance() - l("#636363")).abs() < 0.002);
    }

    #[test]
    fn reads_valid_dark_and_light_palettes() {
        let (dark, colors) = parse(STARSHIP).unwrap();
        let colors = colors.unwrap();
        assert!(dark);
        assert_eq!(colors["background"], "#1c1c1e");
        assert_eq!(colors["red"], "#ff5f4a");
        assert_eq!(
            colors["cyan"], DARK[8],
            "invalid values use the built-in role"
        );
        assert_eq!(colors.len(), 9);
        let (dark, colors) = parse(PAPER).unwrap();
        assert!(!dark);
        assert_eq!(colors.unwrap()["accent"], "#1d4ed8");
    }

    #[test]
    fn rejects_incomplete_palettes() {
        assert!(parse("background = \"#000000\"\naccent = \"#ffffff\"").is_none());
        assert!(parse("foreground = \"#000000\"\naccent = \"#ffffff\"").is_none());
        assert!(
            parse("background = \"#00000\"\nforeground = \"#fff\"\naccent = \"#fff\"").is_none()
        );
    }

    #[test]
    fn low_contrast_palettes_fall_back_to_the_matching_built_in() {
        for (text, dark, pair) in [
            // Dark text on a dark background.
            ("background = \"#121212\"\nforeground = \"#2a2a2a\"\naccent = \"#333333\"", true, "approval text"),
            // Light text on a light background.
            ("background = \"#fafafa\"\nforeground = \"#dddddd\"\naccent = \"#cccccc\"", false, "approval text"),
            // A near-black accent darkens approval text more than body text.
            ("background = \"#303030\"\nforeground = \"#e8e8e8\"\naccent = \"#000000\"", true, "approval text"),
            // Rose Pine Dawn's muted approval text on its tinted card.
            (ROSE_PINE_DAWN, false, "approval text"),
            // Tokyo Night and Matte Black: body text passes, dimmer labels do not.
            (TOKYO_NIGHT, true, "interface text"),
            (MATTE_BLACK, true, "interface text"),
            // Flexoki Light's green status text.
            (FLEXOKI_LIGHT, false, "interface text"),
            // A dark red makes error text unreadable.
            ("background = \"#101010\"\nforeground = \"#ffffff\"\naccent = \"#82fb9c\"\nred = \"#5a0000\"", true, "interface text"),
        ] {
            let (d, verdict) = parse(text).unwrap();
            assert_eq!(d, dark, "{text}");
            assert_eq!(verdict, Err(pair), "{text}");
        }
    }

    #[test]
    fn finds_the_current_theme_and_its_name() {
        let home = tempfile::tempdir().unwrap();
        assert!(omarchy_in(home.path()).is_none());
        write_theme(home.path(), STARSHIP.as_bytes(), Some(b"starship\n"));
        let p = omarchy_in(home.path()).unwrap();
        assert_eq!(p.name, "Starship");
        assert!(p.dark);
        assert_eq!(p.low_contrast, None);
        assert_eq!(p.colors.unwrap()["accent"], "#ff9f0a");
    }

    #[test]
    fn a_low_contrast_theme_reports_the_fallback() {
        let home = tempfile::tempdir().unwrap();
        write_theme(
            home.path(),
            b"background = \"#fafafa\"\nforeground = \"#dddddd\"\naccent = \"#cccccc\"",
            None,
        );
        let p = omarchy_in(home.path()).unwrap();
        assert_eq!(
            (p.dark, p.colors, p.low_contrast),
            (false, None, Some("approval text"))
        );
    }

    #[test]
    fn falls_back_to_the_legacy_location() {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join(".config/omarchy/current/theme");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("colors.toml"), PAPER).unwrap();
        let p = omarchy_in(home.path()).unwrap();
        assert_eq!(p.name, "Omarchy");
        assert!(!p.dark);
    }

    #[test]
    fn oversized_files_are_rejected_before_reading() {
        let home = tempfile::tempdir().unwrap();
        let mut big = STARSHIP.as_bytes().to_vec();
        big.resize(MAX_COLORS_BYTES as usize + 1, b'\n');
        let dir = write_theme(home.path(), &big, Some(b"starship"));
        assert!(read_bounded(&dir.join("colors.toml"), MAX_COLORS_BYTES).is_none());
        assert!(omarchy_in(home.path()).is_none());
        big.truncate(MAX_COLORS_BYTES as usize);
        fs::write(dir.join("colors.toml"), &big).unwrap();
        assert!(omarchy_in(home.path()).is_some());

        let name = dir.parent().unwrap().join("theme.name");
        fs::write(&name, vec![b'a'; MAX_NAME_BYTES as usize + 1]).unwrap();
        assert!(read_bounded(&name, MAX_NAME_BYTES).is_none());
        assert_eq!(omarchy_in(home.path()).unwrap().name, "Omarchy");
        fs::write(&name, "x".repeat(MAX_NAME_CHARS + 1)).unwrap();
        assert_eq!(omarchy_in(home.path()).unwrap().name, "Omarchy");
        fs::write(&name, "evil\u{1b}[2J").unwrap();
        assert_eq!(omarchy_in(home.path()).unwrap().name, "Omarchy");
    }

    #[test]
    fn the_read_itself_is_capped() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("f");
        fs::write(&path, "abcdef").unwrap();
        assert_eq!(read_bounded(&path, 6).as_deref(), Some("abcdef"));
        assert!(read_bounded(&path, 5).is_none());
        fs::write(&path, [0xff, 0xfe]).unwrap();
        assert!(read_bounded(&path, 6).is_none());
        assert!(read_bounded(dir.path(), 6).is_none());
        assert!(read_bounded(&dir.path().join("missing"), 6).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn links_fifos_and_missing_files_fail_closed() {
        use std::os::unix::fs::symlink;
        let home = tempfile::tempdir().unwrap();
        let dir = write_theme(home.path(), STARSHIP.as_bytes(), None);
        let name = dir.parent().unwrap().join("theme.name");
        symlink(home.path().join("nowhere"), &name).unwrap();
        assert_eq!(omarchy_in(home.path()).unwrap().name, "Omarchy");
        fs::remove_file(&name).unwrap();
        let real = home.path().join("real-name");
        fs::write(&real, "matte-black").unwrap();
        symlink(&real, &name).unwrap();
        assert_eq!(omarchy_in(home.path()).unwrap().name, "Omarchy");

        fs::remove_file(dir.join("colors.toml")).unwrap();
        symlink(home.path().join("nowhere"), dir.join("colors.toml")).unwrap();
        assert!(omarchy_in(home.path()).is_none());

        let fifo = home.path().join("fifo");
        assert!(std::process::Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success());
        assert!(read_bounded(&fifo, MAX_NAME_BYTES).is_none());
    }

    #[test]
    fn omarchy_files_are_read_only_when_chosen() {
        for theme in [Theme::System, Theme::Light, Theme::Dark] {
            assert!(appearance(&Prefs {
                theme,
                ..Default::default()
            })["omarchy"]
                .is_null());
        }
        assert_eq!(
            serde_json::from_value::<Theme>(json!("omarchy")).unwrap(),
            Theme::Omarchy
        );
    }
}
