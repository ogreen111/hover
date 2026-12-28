//! Explicit, single-destination requests do not depend on whatever is behind
//! the widget. Complex tasks and references to the current page stay with the planner.
use crate::{model::Step, youtube::VideoQuery};
use regex::Regex;
use reqwest::Url;
use std::sync::LazyLock;
#[cfg(target_os = "macos")]
use std::{
    collections::HashMap,
    sync::RwLock,
    time::{Duration, Instant},
};

pub(crate) const GROK_URL: &str = "https://x.com/i/grok";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Destination {
    Url(String),
    App(String),
}
#[derive(Debug, Clone)]
pub struct Navigation {
    pub destination: Destination,
    pub browser: Option<&'static str>,
    pub video: Option<VideoQuery>,
    pub(crate) google_terms: Option<String>,
    pub(crate) compare: Option<String>,
    pub(crate) observed_post: Option<u32>,
    pub label: String,
}

impl Navigation {
    pub fn app(name: &str) -> Self {
        Self {
            destination: Destination::App(name.into()),
            browser: None,
            label: name.into(),
            video: None,
            google_terms: None,
            observed_post: None,
            compare: None,
        }
    }
    pub fn web(url: &str, browser: Option<&'static str>) -> Self {
        Self {
            destination: Destination::Url(url.into()),
            browser,
            label: url.into(),
            observed_post: None,
            video: None,
            google_terms: None,
            compare: None,
        }
    }
    pub(crate) fn activity(&self) -> String {
        if let Destination::App(app) = &self.destination {
            return format!("Opening {app}");
        }
        if self.video.is_some() {
            return "Searching YouTube".into();
        }
        if self.label.starts_with("Amazon.") {
            return if self.label.contains(" search for ") {
                "Searching Amazon"
            } else {
                "Opening Amazon"
            }
            .into();
        }
        if self.label.starts_with("Google search") {
            return "Searching Google".into();
        }
        self.browser
            .map(|name| format!("Opening {name}"))
            .unwrap_or_else(|| "Opening page".into())
    }
    pub fn step(&self) -> Step {
        let mut s = Step::new(format!("Open {}", self.label));
        match &self.destination {
            Destination::Url(url) => s.open_url = Some(url.clone()),
            Destination::App(name) => s.open_app = Some(name.clone()),
        }
        s
    }
    pub fn target(&self) -> &str {
        match &self.destination {
            Destination::Url(url) => url,
            Destination::App(app) => app,
        }
    }
}

/// An empty plan blocks fallback for an invalid explicit launch sequence.
pub(crate) fn app_plan(goal: &str) -> Option<Vec<&'static str>> {
    let text = crate::utterance::tail(goal.trim()).to_ascii_lowercase();
    let text = text.strip_prefix("please ").unwrap_or(&text);
    if !text.starts_with("open ") && !text.starts_with("start in ") {
        return None;
    }

    let text = text.replace(", then ", " then ").replace(',', " then ");
    let commands = text.split(" then ").map(|command| {
        let command = command.trim();
        ["open", "start in", "switch to", "finish in"]
            .into_iter()
            .find_map(|verb| {
                let raw = command.strip_prefix(verb)?;
                (raw.is_empty() || raw.starts_with(' ')).then_some((verb, raw.trim()))
            })
    });
    if !commands.clone().skip(1).any(|command| command.is_some()) {
        return None;
    }

    let mut commands = commands.peekable();
    let mut apps = Vec::new();
    while let Some(command) = commands.next() {
        let Some((verb, raw)) = command else {
            return Some(Vec::new());
        };
        if (verb == "start in" && !apps.is_empty())
            || (verb == "finish in" && commands.peek().is_some())
        {
            return Some(Vec::new());
        }
        let Some(app) = application(raw) else {
            return Some(Vec::new());
        };
        if apps.len() == 5 || apps.contains(&app) {
            return Some(Vec::new());
        }
        apps.push(app);
    }
    Some(apps)
}

pub(crate) fn application(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "safari" => Some("Safari"),
        "chrome" | "google chrome" => Some("Google Chrome"),
        "edge" | "microsoft edge" => Some("Microsoft Edge"),
        "firefox" | "mozilla firefox" => Some("Firefox"),
        "brave" | "brave browser" => Some("Brave Browser"),
        "arc" => Some("Arc"),
        "notes" | "apple notes" => Some("Notes"),
        "calendar" | "apple calendar" => Some("Calendar"),
        "calculator" => Some("Calculator"),
        "finder" => Some("Finder"),
        "mail" | "apple mail" => Some("Mail"),
        "spotify" => Some("Spotify"),
        "messages" | "imessage" => Some("Messages"),
        "music" | "apple music" => Some("Music"),
        "slack" => Some("Slack"),
        "discord" => Some("Discord"),
        "textedit" | "text edit" => Some("TextEdit"),
        "notepad" => Some("Notepad"),
        "preview" => Some("Preview"),
        "photos" => Some("Photos"),
        "reminders" => Some("Reminders"),
        "zoom" => Some("zoom.us"),
        "facetime" => Some("FaceTime"),
        "maps" => Some("Maps"),
        "clock" => Some("Clock"),
        "weather" => Some("Weather"),
        "terminal" => Some("Terminal"),
        "system settings" => Some("System Settings"),
        "1password" => Some("1Password"),
        "cursor" => Some("Cursor"),
        "vscode" | "vs code" | "visual studio code" => Some("Visual Studio Code"),
        "notion" => Some("Notion"),
        "obsidian" => Some("Obsidian"),
        "figma" => Some("Figma"),
        "linear" => Some("Linear"),
        "screen studio" => Some("Screen Studio"),
        "codex" => Some("Codex"),
        "claude" => Some("Claude"),
        "warp" => Some("Warp"),
        "ghostty" => Some("Ghostty"),
        "zed" => Some("Zed"),
        "iterm" | "iterm2" => Some("iTerm"),
        "xcode" => Some("Xcode"),
        "chatgpt" => Some("ChatGPT"),
        "whatsapp" => Some("WhatsApp"),
        "telegram" => Some("Telegram"),
        "loom" => Some("Loom"),
        "raycast" => Some("Raycast"),
        "docker" => Some("Docker"),
        "obs" | "obs studio" => Some("OBS"),
        "vlc" => Some("VLC"),
        "capcut" => Some("CapCut"),
        "davinci resolve" => Some("DaVinci Resolve"),
        "final cut" | "final cut pro" => Some("Final Cut Pro"),
        "t3 code" => Some("T3 Code"),
        "antigravity" => Some("Antigravity"),
        _ => None,
    }
}

/// Names the Windows launcher recognizes that the shared list above lacks.
/// Without these, "Open Paint" had to ask a model for an app Hover can launch.
#[cfg(not(target_os = "macos"))]
fn windows_application(raw: &str) -> Option<&'static str> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "file explorer" | "explorer" => Some("File Explorer"),
        "paint" => Some("Paint"),
        "word" | "microsoft word" => Some("Microsoft Word"),
        "excel" | "microsoft excel" => Some("Microsoft Excel"),
        "powerpoint" | "microsoft powerpoint" => Some("Microsoft PowerPoint"),
        "outlook" | "microsoft outlook" => Some("Microsoft Outlook"),
        "teams" | "microsoft teams" => Some("Microsoft Teams"),
        "onenote" => Some("OneNote"),
        "opera" => Some("Opera"),
        "vivaldi" => Some("Vivaldi"),
        _ => None,
    }
}

/// Cached index of locally installed macOS `.app` bundles so opening any installed
/// app resolves in <1ms without an LLM round-trip.
pub(crate) fn installed_application(raw: &str) -> Option<String> {
    if let Some(known) = application(raw) {
        return Some(known.to_owned());
    }
    #[cfg(target_os = "macos")]
    {
        static APP_INDEX: LazyLock<RwLock<(Instant, HashMap<String, String>)>> =
            LazyLock::new(|| {
                RwLock::new((
                    Instant::now()
                        .checked_sub(Duration::from_secs(120))
                        .unwrap_or_else(Instant::now),
                    HashMap::new(),
                ))
            });
        let needle = raw.trim().trim_end_matches(".app").to_ascii_lowercase();
        if needle.len() < 2 || needle.len() > 48 || needle.contains('/') || needle.contains("..") {
            return None;
        }
        let fresh = APP_INDEX
            .read()
            .ok()
            .filter(|guard| !guard.1.is_empty() && guard.0.elapsed() < Duration::from_secs(60))
            .map(|guard| guard.1.get(&needle).cloned());
        if let Some(hit) = fresh {
            return hit;
        }
        let mut map = HashMap::new();
        let mut roots = vec![
            std::path::PathBuf::from("/Applications"),
            std::path::PathBuf::from("/System/Applications"),
            std::path::PathBuf::from("/System/Applications/Utilities"),
        ];
        if let Some(home) = dirs::home_dir() {
            roots.push(home.join("Applications"));
        }
        for root in roots {
            let Ok(entries) = std::fs::read_dir(root) else {
                continue;
            };
            for entry in entries.flatten().take(256) {
                let name = entry.file_name();
                let Some(name_str) = name.to_str() else {
                    continue;
                };
                if let Some(stem) = name_str.strip_suffix(".app") {
                    let key = stem.to_ascii_lowercase();
                    map.entry(key).or_insert_with(|| stem.to_owned());
                }
            }
        }
        let found = map.get(&needle).cloned();
        if let Ok(mut guard) = APP_INDEX.write() {
            *guard = (Instant::now(), map);
        }
        found
    }
    #[cfg(not(target_os = "macos"))]
    {
        windows_application(raw)
            .filter(|_| cfg!(windows))
            .map(str::to_owned)
    }
}

static BROWSER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:in|using|with|on|via) (?:the )?((?:google )?chrome|safari|firefox|brave(?: browser)?|(?:microsoft )?edge|arc)(?: browser)?(?:$|,\s*|\s+and\s+)").unwrap()
});
static BROWSER_FIRST: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:open(?: up)?|go (?:to|on|open)|launch|use) ((?:google )?chrome|safari|firefox|brave(?: browser)?|(?:microsoft )?edge|arc)(?: browser)?(?:,\s*| (?:and |to )(?:then )?)").unwrap()
});
pub fn requested_browser(goal: &str) -> Option<&'static str> {
    BROWSER
        .captures(goal)
        .or_else(|| BROWSER_FIRST.captures(goal))
        .and_then(|c| application(&c[1]))
}

static OPEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:go )?open(?: up)?|go (?:to|on|onto)|visit|navigate to|launch|bring up|pull up|switch (?:over )?to|focus|show me|start) (?:the )?(.+)$").unwrap()
});
static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?:(?:can|could|would) you |please |go ahead and |go (?:(?:ahead|out) and )?please |go and )+)").unwrap()
});
static DOMAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:[a-z0-9][a-z0-9-]*\.)+[a-z]{2,}(?:[/?#][^\s]*)?$").unwrap()
});
static MORE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:then|afterwards|unless|before|after that|followed by|and (?:also |then )?(?:click|type|like|hit|select|copy|post|send|subscribe|share|save|press|comment|delete|download|open|play|watch|pause|mute|unmute|scroll|turn (?:on|off|up|down)|summari[sz]e|report|extract|tell|make|create))\b|[;\r\n]").unwrap()
});
static DATA: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b(?:firecrawl|scrape|csv|dataset|spreadsheet|research sources|collect (?:all|the)|export to)\b").unwrap()
});
static GOOGLE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^(?:(?P<visit>go (?:on|to) |open )?google (?:and )?(?P<verb>(?:search|look) (?:for |up )?)?|(?:go )?search (?:on )?google (?:for )?|(?:go )?(?:search (?:for )?|look up )(?P<before>.+) on google$)(?P<after>.*)$").unwrap()
});

pub(crate) fn without_prefix(input: &str) -> std::borrow::Cow<'_, str> {
    PREFIX.replace(crate::utterance::lead(input), "")
}

// Separate requests for a recommendation from literal search commands.
// Never send an instruction to purchase, sign in or change an account as a query.
fn amazon(q: &str, browser: Option<&'static str>, region: &str) -> Option<Navigation> {
    static SEARCH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?ix)^(?:(?:go\ (?:to|on|onto)|visit|open(?:\ up)?|show\ me|search(?:\ on)?)\ )?",
            r"(?:www\.)?amazon(?<site>\.ca|\.com|\.co\.uk|\ canada|\ uk|\ us)?",
            r"(?:\ (?:and\ )?(?:search(?:\ for)?|find(?:\ me)?|look\ (?:up|for)|for)\ (?<terms>.+?)(?:\ on\ (?:the\ )?(?:site|website))?)?$"
        )).unwrap()
    });
    static REVERSE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?:go )?(?:find(?: me)?|recommend(?: me)?|pick(?: me)?|choose(?: me)?)|search(?: for)?|look (?:up|for)|show me) (.+) (?:on|at|from) ((?:www\.)?amazon(?:\.ca|\.com|\.co\.uk| canada| uk| us)?)$").unwrap()
    });
    static COMPOUND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:and|also|or|compare|explain|buy|order|purchase|checkout|cart|add to|check out|recommend|tell me|show me|summari[sz]e|choose|pick|review the|my account|my orders)\b|[;:?!\r\n]").unwrap()
    });
    static QUALITY: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:(?:a|an|the) )?(?:good|great|best|top[- ]rated|highly[- ]rated|well[- ]reviewed) (.+)$").unwrap()
    });
    static RECOMMEND: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)\b(?:find|recommend|pick|choose)\b").unwrap());
    static ARTICLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:(?:a|an|the) )?(?:brand[- ]new |new )?").unwrap());
    let normalized = REVERSE.replace(q, "$2 search for $1");
    let m = SEARCH.captures(&normalized)?;
    let site = m
        .name("site")
        .map_or("", |v| v.as_str())
        .to_ascii_lowercase();
    let suffix = match site.as_str() {
        ".com" | " us" => "com",
        ".ca" | " canada" => "ca",
        ".co.uk" | " uk" => "co.uk",
        _ => match region {
            "CA" => "ca",
            "GB" => "co.uk",
            "AU" => "com.au",
            "DE" => "de",
            "FR" => "fr",
            "ES" => "es",
            "IT" => "it",
            "IN" => "in",
            "JP" => "co.jp",
            _ => "com",
        },
    };
    let mut url = Url::parse(&format!("https://www.amazon.{suffix}/")).ok()?;
    let mut label = format!("Amazon.{suffix}");
    let mut compare = None;
    if let Some(terms) = m.name("terms") {
        let query = terms.as_str().trim();
        if query.is_empty() || query.len() > 240 || COMPOUND.is_match(query) {
            return None;
        }
        let quality = QUALITY.captures(query);
        let recommend = quality.is_some() || RECOMMEND.is_match(q);
        let product = quality
            .as_ref()
            .map_or(query, |m| m.get(1).unwrap().as_str());
        let normalized = ARTICLE.replace(product, "");
        let product = if recommend
            && !normalized.is_empty()
            && !product.to_ascii_lowercase().starts_with("new balance ")
        {
            normalized.trim()
        } else {
            product
        };
        if product.is_empty() {
            return None;
        }
        url.set_path("s");
        url.query_pairs_mut().append_pair("k", product);
        label.push_str(&format!(" search for “{product}”"));
        if recommend {
            compare = Some(product.to_owned());
            url.query_pairs_mut().append_pair("s", "review-rank");
            label.push_str(" sorted by customer reviews");
        }
    }
    let mut nav = Navigation::web(url.as_str(), browser);
    nav.label = label;
    nav.compare = compare;
    Some(nav)
}

pub(crate) fn wants_selection_here(goal: &str) -> bool {
    static HERE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:go )?(?:find|pick|choose|recommend)(?: me)? (?:the )?(?:best|top[- ]rated)(?: one| item| thing| option| product)? (?:here|on this page|out of these)[.!?]?$").unwrap()
    });
    HERE.is_match(&without_prefix(goal))
}

// Reconstruct a search from the visible public results page. Never copy
// browser tracking parameters, referral paths or unrelated document URLs.
pub(crate) fn visible_results(document: &str, app: &str) -> Option<Navigation> {
    let site = Url::parse(document).ok()?;
    if site.scheme() != "https"
        || !site.username().is_empty()
        || site.password().is_some()
        || site.port().is_some()
        || site.path() != "/s"
    {
        return None;
    }
    let suffix = site.host_str()?.strip_prefix("www.amazon.")?;
    if !matches!(
        suffix,
        "com" | "ca" | "co.uk" | "com.au" | "in" | "de" | "fr" | "es" | "it" | "co.jp"
    ) {
        return None;
    }
    let mut terms = site.query_pairs().filter(|(k, _)| k == "k");
    let (_, query) = terms.next()?;
    if terms.next().is_some()
        || query.trim().is_empty()
        || query.len() > 160
        || !query
            .chars()
            .all(|c| c.is_alphanumeric() || " +-.&".contains(c))
        || crate::guard::injected(&query)
    {
        return None;
    }
    let mut url = Url::parse(&format!("https://www.amazon.{suffix}/s")).ok()?;
    url.query_pairs_mut()
        .append_pair("k", &query)
        .append_pair("s", "review-rank");
    let mut nav = Navigation::web(url.as_str(), Some(application(app)?));
    nav.label = format!("Amazon.{suffix} search for “{query}” sorted by customer reviews");
    nav.compare = Some(query.into_owned());
    Some(nav)
}

/// "Search Twitter for the Raptors game" opens the site's own search. It is
/// a navigation, not a research job: nothing is typed into an assistant and
/// nothing is ranked.
pub(crate) fn x_search(input: &str) -> Option<Navigation> {
    static SEARCH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^(?:search|look)(?: on| up on)? (?:twitter|x|x\.com)(?: for)?(?: posts?| tweets?)?(?: about| on| for)? (?<a>.+)$",
            r"|^search (?:for )?(?<b>.+) on (?:twitter|x|x\.com)$",
            r"|^(?:open(?: up)?|go (?:to|on|onto)|visit|pull up|launch|switch to) (?:twitter(?:\.com)?|x(?:\.com)?),? (?:and )?(?:search|look)(?: for| up)? (?<c>.+)$",
            r"|^(?:look up|find(?: me)?|pull up) (?<d>.+) on (?:twitter|x|x\.com)$"
        ))
        .unwrap()
    });
    static RESEARCH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:rank|compare|summari[sz]e|trending|viral|most (?:liked|shared|viewed)|popular|best|top (?:(?:\d+|three|five|ten) )?(?:posts?|tweets?|threads?)|top (?:\d+|three|five|ten)|then|and (?:click|open|reply|like|send|tell|give|show))\b").unwrap()
    });
    let text = crate::utterance::core(input);
    if text.contains(['\r', '\n']) || RESEARCH.is_match(text) {
        return None;
    }
    // "Find the tweet I liked on X" points at one thing the user has seen.
    static POINTED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:my|this|that|these|those|it|them)\b|\b(?:posts?|tweets?|threads?)\b")
            .unwrap()
    });
    let found = SEARCH.captures(text)?;
    if found
        .name("d")
        .is_some_and(|d| POINTED.is_match(d.as_str()))
    {
        return None;
    }
    let terms = ["a", "b", "c", "d"]
        .iter()
        .find_map(|name| found.name(name))?
        .as_str()
        .trim();
    if terms.is_empty() || terms.len() > 200 {
        return None;
    }
    let mut url = Url::parse("https://x.com/search").ok()?;
    url.query_pairs_mut().append_pair("q", terms);
    let mut nav = Navigation::web(url.as_str(), requested_browser(input));
    nav.label = format!("X search for {terms}");
    Some(nav)
}

pub fn parse(input: &str) -> Option<Navigation> {
    let trimmed = crate::utterance::tail(input.trim().trim_end_matches(['.', '!']));
    if trimmed.contains(['\r', '\n']) {
        return None;
    }
    if let Some(search) = x_search(trimmed) {
        return Some(search);
    }
    let mut q = without_prefix(trimmed).into_owned();
    if !q.contains("://") && !q.contains('?') {
        q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    if !q.contains("://") && q.ends_with('?') && trimmed.len() != q.len() {
        q.pop();
    }
    let browser = requested_browser(&q);
    if browser.is_some() {
        q = BROWSER_FIRST.replace(&q, "").into_owned();
        q = BROWSER.replace(&q, "").trim().to_string();
    }
    static NEW_GROK_CHAT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^(?:okay,? )?(?:(?:can|could|would) you )?(?:go and )?(?:uh,? )?",
            r"(?:create|start|open) (?:a )?(?:brand[- ]new|new|fresh) ",
            r"(?:grok chat|chat (?:with|in|on) grok)(?: on x)?",
            r"(?:[.?!] it(?:'s| is) on screen)?[.?!]?$"
        ))
        .unwrap()
    });
    if NEW_GROK_CHAT.is_match(&q) {
        let mut nav = Navigation::web(GROK_URL, browser);
        nav.label = "a new Grok chat".into();
        return Some(nav);
    }
    // “Open YouTube and play ...” is a single watch request. Subsequent
    // steps such as a click, download or summary still require the planner.
    static WATCH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
      r"(?i)^(?:go (?:on|to|onto)|open(?: up)?|visit|launch) you ?tube(?:\.com)? and (play|watch) (.+)$").unwrap()
    });
    q = WATCH.replace(&q, "$1 $2 on YouTube").into_owned();
    // Only interpret a spoken dot in a complete single-host command.
    static SPOKEN_DOT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:open|go to|visit) ([a-z0-9][a-z0-9-]{0,62}) dot (com|org|net|io|co|gov|edu|us|uk|app|dev|ai)$").unwrap()
    });
    if let Some(m) = SPOKEN_DOT.captures(&q) {
        return Some(Navigation::web(
            &format!("https://{}.{}", &m[1], &m[2]),
            browser,
        ));
    }
    let open = OPEN.captures(&q);
    let raw = open.as_ref().map(|m| m[1].trim()).unwrap_or(&q);
    // Never turn a bare filename into a network destination. An explicit
    // scheme still allows a site whose suffix doubles as a file extension.
    static FILE_NAME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^[^/:?#]+\.(?:zip|mov|pdf|xlsx?|docx?|pptx?|csv|txt|rtf|json|png|jpe?g|gif|webp|dmg|exe|msi|tar|gz|rar|pages|key|numbers)$").unwrap()
    });
    if FILE_NAME.is_match(raw) {
        return None;
    }
    if open.is_some() && matches!(raw.to_ascii_lowercase().as_str(), "twitter" | "twitter.com") {
        let mut nav = Navigation::web("https://x.com/", browser);
        nav.label = "X".into();
        return Some(nav);
    }
    if raw.starts_with("https://") || raw.starts_with("http://") || DOMAIN.is_match(raw) {
        if raw.contains(char::is_whitespace) {
            return None;
        }
        let url = if raw.contains("://") {
            raw.to_owned()
        } else {
            format!("https://{raw}")
        };
        return Some(Navigation::web(&url, browser));
    }
    // A review request is part of the comparison. Only consume an exact,
    // read-only suffix. Other compound tasks still go to the planner.
    static REVIEWS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)(?:,? (?:and|then|and then) )(?:(?:go through|read|check|compare|look at|open|click on|show me) (?:the |its )?(?:customer )?reviews)(?: and (?:tell me why|pick (?:one|the best)))?[.!?]?$").unwrap()
    });
    if q.to_ascii_lowercase().contains("amazon") {
        let base = REVIEWS.replace(&q, "");
        if !MORE.is_match(&base) && !DATA.is_match(&base) {
            if let Some(mut nav) = amazon(&base, browser, &crate::platform::region()) {
                if base == q {
                    return Some(nav);
                }
                if nav.compare.is_some() {
                    return Some(nav);
                }
                if let Some((_, term)) = Url::parse(nav.target())
                    .ok()?
                    .query_pairs()
                    .find(|(k, _)| k == "k")
                {
                    nav.compare = Some(term.into_owned());
                    nav.destination = Destination::Url(format!("{}&s=review-rank", nav.target()));
                    nav.label.push_str(" sorted by customer reviews");
                    return Some(nav);
                }
            }
        }
    }
    if MORE.is_match(&q) || DATA.is_match(&q) {
        return None;
    }
    if open.is_some() {
        let candidate = raw.trim_end_matches(" app");
        if let Some(app) = application(candidate) {
            return Some(Navigation::app(app));
        }
        let site = match raw.to_lowercase().as_str() {
            "youtube" | "you tube" => "https://www.youtube.com/",
            "youtube studio" => "https://studio.youtube.com/",
            "google" => "https://www.google.com/",
            "gmail" => "https://mail.google.com/",
            "google calendar" => "https://calendar.google.com/",
            "google drive" => "https://drive.google.com/",
            "github" => "https://github.com",
            "reddit" => "https://www.reddit.com/",
            "linkedin" => "https://www.linkedin.com/",
            "google docs" => "https://docs.google.com/",
            "google sheets" => "https://docs.google.com/spreadsheets/",
            "google slides" => "https://docs.google.com/presentation/",
            "google maps" => "https://www.google.com/maps",
            "google meet" => "https://meet.google.com/",
            "google photos" => "https://photos.google.com/",
            "google translate" => "https://translate.google.com/",
            "google keep" => "https://keep.google.com/",
            "google news" => "https://news.google.com/",
            "youtube music" => "https://music.youtube.com/",
            _ => "",
        };
        if !site.is_empty() {
            let mut nav = Navigation::web(site, browser);
            nav.label = raw.into();
            return Some(nav);
        }
        if browser.is_none() {
            if let Some(app) = installed_application(candidate) {
                return Some(Navigation::app(&app));
            }
        }
    }
    if let Some(video) = VideoQuery::parse(&q) {
        let mut nav = Navigation::web(video.search_url().as_str(), browser);
        nav.label = format!("YouTube search for “{}”", video.terms);
        nav.video = Some(video);
        return Some(nav);
    }
    static WEB_SEARCH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:search(?: the web)?(?: for)?|look up) (.+)$").unwrap()
    });
    let google = GOOGLE.captures(&q);
    // "Open Google in a new tab" and "Google is down" are not searches.
    static GOOGLE_STATE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^google (?:isn['’]t|won['’]t|doesn['’]t|is (?:not|down|broken|slow|frozen|stuck))\b")
            .unwrap()
    });
    if google.as_ref().is_some_and(|m| {
        m.name("verb").is_none()
            && (GOOGLE_STATE.is_match(&q)
                || m.name("visit").is_some()
                    && m.name("after").is_some_and(|after| {
                        crate::youtube::continues_a_task(after.as_str())
                            || after.as_str().to_ascii_lowercase().contains(" and ")
                    }))
    }) {
        return None;
    }
    if let Some(m) = google.or_else(|| browser.and_then(|_| WEB_SEARCH.captures(&q))) {
        let terms = ["before", "after"]
            .iter()
            .find_map(|name| m.name(name))
            .or_else(|| m.get(1))?
            .as_str()
            .trim();
        if terms.is_empty() {
            return None;
        }
        let mut url = Url::parse("https://www.google.com/search").ok()?;
        url.query_pairs_mut().append_pair("q", terms);
        let mut nav = Navigation::web(url.as_str(), browser);
        nav.google_terms = Some(terms.to_owned());
        nav.label = format!("Google search for “{terms}”");
        return Some(nav);
    }
    None
}

pub(crate) fn is_browser(app: &str) -> bool {
    let trimmed = app.trim();
    let trimmed = trimmed
        .strip_suffix(".app")
        .or_else(|| trimmed.strip_suffix(".exe"))
        .unwrap_or(trimmed);
    [
        "Safari",
        "Google Chrome",
        "Chrome",
        "Firefox",
        "Microsoft Edge",
        "msedge",
        "Brave Browser",
        "Brave",
        "Arc",
        "Chromium",
        "Opera",
        "Vivaldi",
        "Orion",
        "Zen",
        "Safari Technology Preview",
    ]
    .iter()
    .any(|name| trimmed.eq_ignore_ascii_case(name))
}

pub fn same_app(expected: &str, actual: &str) -> bool {
    let normalize = |s: &str| {
        let lower = s.trim().to_lowercase();
        let name = lower.trim_end_matches(".app").trim_end_matches(".exe");
        match name {
            "chrome" => "google chrome".into(),
            "msedge" => "microsoft edge".into(),
            "brave" => "brave browser".into(),
            "calculatorapp" | "calc" => "calculator".into(),
            "code" => "visual studio code".into(),
            "zoom" => "zoom.us".into(),
            "word" | "winword" => "microsoft word".into(),
            "excel" => "microsoft excel".into(),
            "powerpoint" | "powerpnt" => "microsoft powerpoint".into(),
            "outlook" => "microsoft outlook".into(),
            "mspaint" => "paint".into(),
            "explorer" => "file explorer".into(),
            "teams" | "ms-teams" => "microsoft teams".into(),
            _ => name.to_string(),
        }
    };
    normalize(expected) == normalize(actual)
}

/// Whether the request itself names `app`, in any spelling Hover knows.
/// "Copy this then open Chrome" names Google Chrome. An app that would only
/// be a sensible way to do the task is not named.
pub(crate) fn names_app(goal: &str, app: &str) -> bool {
    let words: Vec<_> = goal
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .collect();
    (0..words.len()).any(|start| {
        (1..=4usize.min(words.len() - start)).any(|len| {
            let name = words[start..start + len].join(" ");
            if name.is_empty() {
                return false;
            }
            // These names are also ordinary words: "type the word hello",
            // "zoom in", "fix the code". Require a verb or preposition that
            // points at an app.
            let everyday = matches!(
                name.to_ascii_lowercase().as_str(),
                "code" | "word" | "excel" | "paint" | "teams" | "explorer" | "zoom"
            );
            if everyday {
                let app_noun = words
                    .get(start + len)
                    .is_some_and(|next| next.eq_ignore_ascii_case("app"));
                let pointed = words[..start].last().is_some_and(|before| {
                    matches!(
                        before.to_ascii_lowercase().as_str(),
                        "open"
                            | "up"
                            | "launch"
                            | "start"
                            | "focus"
                            | "use"
                            | "using"
                            | "to"
                            | "in"
                            | "into"
                            | "on"
                            | "with"
                    )
                });
                if !app_noun && !pointed {
                    return false;
                }
            }
            application(&name).is_some_and(|known| same_app(known, app)) || same_app(&name, app)
        })
    })
}
/// Local verification only. Never send an address bar or unrelated tabs to a provider.
pub fn same_page(expected: &str, actual: &str) -> bool {
    let (Ok(a), Ok(b)) = (Url::parse(expected), Url::parse(actual)) else {
        return false;
    };
    // Sites move between the bare and the www. address, and from http to
    // https, before the page appears. Any other host is another site.
    let site = |url: &Url| {
        let host = url.host_str()?;
        let bare = host.strip_prefix("www.").filter(|rest| rest.contains('.'));
        Some((bare.unwrap_or(host).to_owned(), url.port()))
    };
    if site(&a).is_none()
        || site(&a) != site(&b)
        || !(a.scheme() == b.scheme() || a.scheme() == "http" && b.scheme() == "https")
    {
        return false;
    }
    // Bare root destinations (e.g. Gmail, Drive, Docs, Calendar, LinkedIn)
    // immediately redirect to an inbox/feed path on the same origin.
    if a.path() == "/" && a.query().is_none() && a.fragment().is_none() {
        return true;
    }
    let path = |url: &Url| {
        let path = url.path();
        path.strip_suffix('/').unwrap_or(path).to_owned()
    };
    // The home pages of Google Maps, Sheets and Slides add an account or a
    // map position to their own address.
    let home = matches!(
        (a.host_str(), path(&a).as_str()),
        (Some("www.google.com"), "/maps")
            | (Some("docs.google.com"), "/spreadsheets" | "/presentation")
    ) && a.query().is_none();
    if home
        && path(&b).strip_prefix(&path(&a)).is_some_and(|rest| {
            rest.is_empty() || rest.starts_with("/u/") || rest.starts_with("/@")
        })
    {
        return true;
    }
    if path(&a) != path(&b) || a.fragment() != b.fragment() {
        return false;
    }
    if matches!(a.host_str(), Some("www.youtube.com" | "youtube.com")) {
        let key = match a.path() {
            "/watch" => "v",
            "/results" => "search_query",
            _ => return a.query() == b.query(),
        };
        let mut requested = a.query_pairs().filter(|(k, _)| k == key);
        let mut actual = b.query_pairs().filter(|(k, _)| k == key);
        let Some((_, wanted)) = requested.next() else {
            return false;
        };
        return !wanted.is_empty()
            && requested.next().is_none()
            && actual.next().is_some_and(|(_, value)| value == wanted)
            && actual.next().is_none();
    }
    a.query() == b.query()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_plans_preserve_order_and_canonical_names() {
        assert_eq!(
            app_plan("Please open Calculator, then open Apple Notes."),
            Some(vec!["Calculator", "Notes"])
        );
        assert_eq!(
            app_plan("Open Google Chrome then open Preview"),
            Some(vec!["Google Chrome", "Preview"])
        );
        assert_eq!(
            app_plan("Open Calculator, then open Notes, then open Calendar"),
            Some(vec!["Calculator", "Notes", "Calendar"])
        );
        assert_eq!(
            app_plan(
                "Open Chrome then open Preview, then open Mail then open Notes then open Maps"
            ),
            Some(vec!["Google Chrome", "Preview", "Mail", "Notes", "Maps"])
        );
    }

    #[test]
    fn natural_app_plans_preserve_order() {
        assert_eq!(
            app_plan("Start in Safari, switch to Notes, then finish in Calendar"),
            Some(vec!["Safari", "Notes", "Calendar"])
        );
        assert_eq!(
            app_plan("Open Safari then switch to Notes"),
            Some(vec!["Safari", "Notes"])
        );
        assert_eq!(
            app_plan("Please start in Chrome, switch to Apple Notes, finish in Mail."),
            Some(vec!["Google Chrome", "Notes", "Mail"])
        );
    }

    #[test]
    fn invalid_app_plans_block_fallback() {
        for goal in [
            "Start in Notes, switch to Apple Notes",
            "Open Safari then switch to Unknown",
            "Start in Safari, switch to Notes, then finish in https://example.com",
            "Open Safari then switch to",
            "Start in Safari, finish in Notes, then open Calendar",
            "Open Safari then start in Notes",
            "Start in Safari, type hello, then finish in Calendar",
            "Open Safari then switch to Notes and send a message",
            "Start in Safari, switch to Notes, open Mail, open Maps, open Music, finish in Photos",
            "Open Notes then open Apple Notes",
            "Open Chrome then open Notes then open Google Chrome",
            "Open Notes then open https://example.com",
            "Open Calculator if ready then open Notes",
            "Open Notes then open Unknown then open Mail",
            "Open Notes then open Mail and send a message",
            "Open Notes then open /tmp/app",
            "Open Notes then open",
            "Open then open Notes",
            "Open Notes then open Mail then Calendar",
            "Open Notes then open Mail then open Maps then open Clock then open Music then open Photos",
        ] {
            assert_eq!(app_plan(goal), Some(vec![]), "{goal}");
        }
    }

    #[test]
    fn unrelated_requests_are_not_app_plans() {
        for goal in [
            "Open Notes",
            "Start in Safari",
            "Switch to Notes",
            "Open Notes then switch tabs",
            "Never mind, open Notes then open Preview",
            "Open Notes then type hello",
            "Open Notes then reopen Mail",
        ] {
            assert_eq!(app_plan(goal), None, "{goal}");
        }
    }

    #[test]
    fn bare_filenames_are_not_domains() {
        for name in ["budget.xlsx", "notes.txt", "invoice.zip", "draft.PDF"] {
            assert!(parse(&format!("open {name}")).is_none());
        }
        assert_eq!(
            parse("open example.com").unwrap().target(),
            "https://example.com"
        );
        assert_eq!(
            parse("open https://invoice.zip").unwrap().target(),
            "https://invoice.zip"
        );
    }

    #[test]
    fn spoken_domains_preserve_search_text() {
        assert_eq!(
            parse("visit nytimes dot com").unwrap().target(),
            "https://nytimes.com"
        );
        assert!(parse("google search for nytimes dot com")
            .unwrap()
            .target()
            .contains("nytimes+dot+com"));
        assert!(parse("do not open nytimes dot com").is_none());
    }
    #[test]
    fn new_grok_chat_is_an_explicit_destination() {
        for goal in [
            "Create a brand new chat with Grok on X.",
            "Okay, can you go and uh, create a brand new chat with Grok? It's on screen.",
        ] {
            let nav = parse(goal).unwrap();
            assert_eq!(nav.target(), GROK_URL);
            assert_eq!(nav.label, "a new Grok chat");
        }
        let nav = parse("Start a fresh Grok chat in Chrome").unwrap();
        assert_eq!(nav.browser, Some("Google Chrome"));
        assert!(parse("Start a new Grok chat and ask it about solar eclipses").is_none());
        assert!(same_page(
            "https://mail.google.com/",
            "https://mail.google.com/mail/u/0/#inbox"
        ));
        assert!(same_page(
            "https://drive.google.com/",
            "https://drive.google.com/drive/my-drive"
        ));
        assert!(!same_page(
            "https://mail.google.com/",
            "https://evil.example.com/mail/u/0/#inbox"
        ));
        assert_eq!(application("vscode"), Some("Visual Studio Code"));
        assert_eq!(application("cursor"), Some("Cursor"));
        assert!(is_browser("Google Chrome"));
        assert!(is_browser("Safari.app"));
        assert!(!is_browser("Calculator"));
    }
    #[test]
    fn shopping_is_a_single_region_aware_search_not_a_purchase() {
        let goal = "go to amazon and find me a good drone on the site";
        assert_eq!(
            amazon(goal, None, "CA").unwrap().target(),
            "https://www.amazon.ca/s?k=drone&s=review-rank"
        );
        assert_eq!(
            amazon("open Amazon", None, "GB").unwrap().target(),
            "https://www.amazon.co.uk/"
        );
        assert_eq!(
            amazon("open Amazon US", None, "CA").unwrap().target(),
            "https://www.amazon.com/"
        );
        for (goal, url) in [
            (
                "Go to Amazon.com and find me a good drone on the site in Safari",
                "https://www.amazon.com/s?k=drone&s=review-rank",
            ),
            (
                "Please look up DJI Mini 4 Pro on Amazon Canada in Safari",
                "https://www.amazon.ca/s?k=DJI+Mini+4+Pro",
            ),
            (
                "Open Safari and search Amazon.ca for USB-C & HDMI",
                "https://www.amazon.ca/s?k=USB-C+%26+HDMI",
            ),
            (
                "Find me a top-rated air fryer on Amazon UK in Safari",
                "https://www.amazon.co.uk/s?k=air+fryer&s=review-rank",
            ),
        ] {
            let nav = parse(goal).unwrap_or_else(|| panic!("{goal}"));
            assert_eq!(nav.target(), url, "{goal}");
            assert_eq!(nav.browser, Some("Safari"));
            assert!(nav.step().valid().is_ok());
        }
        for goal in [
            "Go to Amazon and find a drone then buy it",
            "Find a drone on Amazon and add it to my cart",
            "Go to Amazon and search for a laptop and compare prices",
            "Go to Amazon and find my orders",
            "Do not open Amazon",
            "Buy me a laptop on Amazon",
            "Open Amazon and select the second result",
            "Open Amazon and find the best drone and tell me why",
        ] {
            assert!(parse(goal).is_none(), "{goal}");
        }
    }
    #[test]
    fn selection_uses_only_the_current_search_term() {
        assert!(wants_selection_here("Go find me the best thing here."));
        assert!(!wants_selection_here("Find the best one here then buy it"));
        let nav = visible_results(
            "https://www.amazon.ca/s?k=camera+drone&ref=hidden",
            "Safari",
        )
        .unwrap();
        assert_eq!(
            nav.target(),
            "https://www.amazon.ca/s?k=camera+drone&s=review-rank"
        );
        for url in [
            "https://www.amazon.ca.bad/s?k=drone",
            "https://a@www.amazon.ca/s?k=drone",
            "https://www.amazon.ca/s?k=x&k=y",
            "https://www.amazon.ca/cart?k=drone",
        ] {
            assert!(visible_results(url, "Safari").is_none());
        }
    }
    #[test]
    fn requests_for_a_pick_are_not_literal_search_strings() {
        for q in [
            "find me a new drone on amazon.ca",
            "Go find me a drone on Amazon Canada",
            "find me the best drone on Amazon.ca and click on the reviews",
            "recommend a drone on Amazon.ca",
            "Amazon.ca find a brand-new drone",
            "search Amazon.ca for drone and check the reviews",
        ] {
            let n = parse(q).unwrap_or_else(|| panic!("{q}"));
            assert_eq!(n.compare.as_deref(), Some("drone"), "{q}");
            assert_eq!(
                n.target(),
                "https://www.amazon.ca/s?k=drone&s=review-rank",
                "{q}"
            );
        }
        for q in [
            "search Amazon.ca for new balance shoes",
            "look up a drone on Amazon.ca",
        ] {
            assert!(parse(q).unwrap().compare.is_none());
        }
        assert!(parse("find a drone on Amazon and read the reviews and order one").is_none());
    }

    #[test]
    fn browser_choices_and_queries_stay_separate() {
        for (goal, target) in [
            ("Open YouTube in Safari", "https://www.youtube.com/"),
            (
                "Can you open YouTube in Safari?",
                "https://www.youtube.com/",
            ),
            (
                "go open Safari and search YouTube for lunar eclipse",
                "https://www.youtube.com/results?search_query=lunar+eclipse",
            ),
            (
                "go to Safari and search for lunar eclipse",
                "https://www.google.com/search?q=lunar+eclipse",
            ),
            (
                "Open YouTube and play lunar eclipse in Safari",
                "https://www.youtube.com/results?search_query=lunar+eclipse",
            ),
            ("in Safari, open YouTube", "https://www.youtube.com/"),
            ("Open Safari and go to youtube.com", "https://youtube.com"),
            (
                "Can you open https://example.org/a?b=1&c=2 in Safari",
                "https://example.org/a?b=1&c=2",
            ),
            (
                "Search Google for tea & toast in Safari",
                "https://www.google.com/search?q=tea+%26+toast",
            ),
            (
                "Look up tea on Google in Safari",
                "https://www.google.com/search?q=tea",
            ),
            (
                "open YouTube Studio in Safari",
                "https://studio.youtube.com/",
            ),
        ] {
            let n = parse(goal).unwrap_or_else(|| panic!("{goal}"));
            assert_eq!(n.target(), target, "{goal}");
            assert_eq!(n.browser, Some("Safari"), "{goal}");
        }
        for goal in [
            "open Calendar and click Next",
            "do not open mail",
            "Can you explain YouTube?",
            "research sources on YouTube",
            "open YouTube and then subscribe",
            "scrape YouTube into a CSV",
        ] {
            assert!(parse(goal).is_none(), "{goal}");
        }
        assert_eq!(parse("open chrome").unwrap().target(), "Google Chrome");
    }
    #[test]
    fn a_site_name_without_a_search_verb_is_never_a_search() {
        for goal in [
            "open YouTube and pause the video",
            "open YouTube in a new tab",
            "open YouTube on my second monitor",
            "go to YouTube and scroll down",
            "YouTube is not loading",
            "search YouTube for cats and pause the video",
            "open Google in a new tab",
            "go to Google Maps and search for coffee",
            "Google is down",
        ] {
            assert!(parse(goal).is_none(), "{goal}");
        }
        for (goal, target) in [
            ("open Google Maps", "https://www.google.com/maps"),
            (
                "open Google Sheets",
                "https://docs.google.com/spreadsheets/",
            ),
            ("go to Google Meet", "https://meet.google.com/"),
            ("open YouTube Music", "https://music.youtube.com/"),
            ("open Google cats", "https://www.google.com/search?q=cats"),
            (
                "google is coffee healthy",
                "https://www.google.com/search?q=is+coffee+healthy",
            ),
            (
                "search YouTube for in the end",
                "https://www.youtube.com/results?search_query=in+the+end",
            ),
            (
                "YouTube lunar eclipse",
                "https://www.youtube.com/results?search_query=lunar+eclipse",
            ),
        ] {
            let nav = parse(goal).unwrap_or_else(|| panic!("{goal}"));
            assert_eq!(nav.target(), target, "{goal}");
        }
    }
    #[test]
    fn twitter_opens_and_searches_x_itself() {
        for (goal, target) in [
            ("Pull up Twitter", "https://x.com/"),
            ("open twitter.com", "https://x.com/"),
            ("Pull up x.com", "https://x.com"),
            (
                "Open Twitter and search for the Raptors game",
                "https://x.com/search?q=the+Raptors+game",
            ),
            ("Go to X and search for cats", "https://x.com/search?q=cats"),
            (
                "Look up Elon Musk on Twitter",
                "https://x.com/search?q=Elon+Musk",
            ),
            ("Pull up NASA on X", "https://x.com/search?q=NASA"),
        ] {
            let nav = parse(goal).unwrap_or_else(|| panic!("{goal}"));
            assert_eq!(nav.target(), target, "{goal}");
        }
        for goal in [
            "Find my bookmarks on X",
            "Find the tweet I liked on Twitter",
            "Open Twitter and search for cats then like the first one",
        ] {
            assert!(x_search(goal).is_none(), "{goal}");
        }
    }
    #[test]
    fn a_site_may_move_to_its_www_or_https_address_but_not_to_another_host() {
        for (wanted, actual) in [
            ("https://nytimes.com", "https://www.nytimes.com/"),
            ("https://www.notion.com/", "https://notion.com/"),
            ("http://example.org/docs", "https://example.org/docs/"),
            (
                "https://youtube.com/watch?v=abcdefgh123",
                "https://www.youtube.com/watch?v=abcdefgh123&t=1",
            ),
            (
                "https://www.google.com/maps",
                "https://www.google.com/maps/@43.6,-79.3,12z",
            ),
            (
                "https://docs.google.com/spreadsheets/",
                "https://docs.google.com/spreadsheets/u/0/",
            ),
        ] {
            assert!(same_page(wanted, actual), "{wanted} {actual}");
        }
        for (wanted, actual) in [
            ("https://nytimes.com", "https://nytimes.com.evil.com/"),
            ("https://nytimes.com", "https://m.nytimes.com/"),
            ("https://nytimes.com", "http://nytimes.com/"),
            ("https://example.org:8443/", "https://example.org/"),
            ("https://example.org/docs", "https://example.org/docs/login"),
            ("https://example.org/a?b=1", "https://example.org/a?b=2"),
            ("https://www.com/", "https://com/"),
            (
                "https://docs.google.com/spreadsheets/",
                "https://docs.google.com/spreadsheets/d/private",
            ),
        ] {
            assert!(!same_page(wanted, actual), "{wanted} {actual}");
        }
    }
    #[test]
    fn process_and_display_names_are_the_same_app() {
        for (a, b) in [
            ("Visual Studio Code", "Code"),
            ("zoom.us", "Zoom"),
            ("Microsoft Word", "Word"),
            ("Microsoft Word", "WINWORD.EXE"),
            ("Microsoft Excel", "Excel"),
            ("Microsoft Excel", "EXCEL.EXE"),
            ("Microsoft PowerPoint", "PowerPoint"),
            ("Microsoft PowerPoint", "POWERPNT.EXE"),
            ("Paint", "mspaint.exe"),
            ("File Explorer", "explorer.exe"),
            ("Microsoft Teams", "ms-teams.exe"),
            ("Microsoft Teams", "teams.exe"),
        ] {
            assert!(same_app(a, b) && same_app(b, a), "{a} {b}");
        }
        for (a, b) in [
            ("Microsoft Word", "Microsoft Excel"),
            ("Visual Studio Code", "Visual Studio"),
            ("Visual Studio Code", "Xcode"),
            ("File Explorer", "Internet Explorer"),
            ("Paint", "Paint 3D"),
        ] {
            assert!(!same_app(a, b), "{a} {b}");
        }
    }
    #[test]
    fn a_request_names_an_app_only_when_it_says_so() {
        for (goal, app) in [
            ("Copy this then open Chrome", "Google Chrome"),
            ("Type hello, then switch to VS Code", "Visual Studio Code"),
            ("open Notes, type hello and open Zoom.", "zoom.us"),
            ("Paste it into Word", "Microsoft Word"),
            ("Copy the total to the Excel app", "Microsoft Excel"),
            ("put it in “Obsidian”", "Obsidian"),
            ("then open Some Local Tool", "Some Local Tool"),
        ] {
            assert!(names_app(goal, app), "{goal} {app}");
        }
        for (goal, app) in [
            ("Look up flights to Lisbon", "Google Chrome"),
            ("Type the word hello", "Microsoft Word"),
            ("Zoom in on the chart", "zoom.us"),
            ("Fix the code in this window", "Visual Studio Code"),
            ("open Chrome", "Safari"),
            ("", "Safari"),
        ] {
            assert!(!names_app(goal, app), "{goal} {app}");
        }
    }
    #[test]
    fn url_confirmation_requires_the_requested_video_or_query() {
        let url = "https://www.youtube.com/watch?v=abcdefgh123";
        assert!(same_page(url, &format!("{url}&t=1")));
        assert!(!same_page(url, &format!("{url}&v=other")));
        assert!(!same_page(
            "https://www.youtube.com/watch?v=",
            "https://www.youtube.com/watch?v="
        ));
        assert!(!same_page(
            url,
            "https://www.youtube.com/watch?v=abcdefgh345"
        ));
        assert!(!same_page(
            url,
            "https://www.youtube.com.example.org/watch?v=abcdefgh123"
        ));
        assert!(same_app("Google Chrome", "chrome.exe"));
        assert!(!same_app("Calendar", "Not Calendar"));
        assert!(same_app("Microsoft Outlook", "OUTLOOK.EXE"));
        assert!(!same_app("Microsoft Outlook", "OtherOutlook.exe"));
    }
}

#[cfg(all(test, windows))]
mod windows_launch_tests {
    use super::*;

    #[test]
    fn recognized_windows_apps_open_without_a_model() {
        for (name, app) in [
            ("File Explorer", "File Explorer"),
            ("explorer", "File Explorer"),
            ("Paint", "Paint"),
            ("Word", "Microsoft Word"),
            ("Microsoft Excel", "Microsoft Excel"),
            ("PowerPoint", "Microsoft PowerPoint"),
            ("Outlook", "Microsoft Outlook"),
            ("Microsoft Teams", "Microsoft Teams"),
            ("OneNote", "OneNote"),
            ("Opera", "Opera"),
            ("Vivaldi", "Vivaldi"),
        ] {
            let nav = parse(&format!("open {name}"));
            assert_eq!(nav.as_ref().map(Navigation::target), Some(app), "{name}");
            let exe = crate::platform::windows_executable(app).unwrap();
            assert!(same_app(app, &exe), "{app} -> {exe}");
        }
        // Still only what the Windows launcher recognizes.
        assert!(parse("open rundll32").is_none());
    }
}
