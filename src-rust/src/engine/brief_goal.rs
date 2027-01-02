use crate::{guard, utterance};
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Goal<'a> {
    Search(&'a str),
    Latest,
    Deliver,
    Combine(&'static str),
    Discard,
    InvalidPreparation,
    Invalid,
}

pub(super) fn public_topic(topic: &str) -> bool {
    static WORDS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^[\p{L}0-9]+(?:[ -][\p{L}0-9]+)*$").unwrap());
    // The topic is a literal search query. Reject command clauses, not
    // individual verbs that can also name public subjects.
    static INSTRUCTION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)(?:\b(?:and|or|then|also|afterwards|instead|please|can you|could you|would you) ",
            r"(?:search|query|find|look up|show|tell|give|explain|summarize|include|",
            r"prepare|create|draft|write|put|continue|discard|combine|open|click|run|",
            r"send|email|post|publish|share|save|copy|paste|delete|download|upload)\b|",
            r"^(?:how to|can you|could you|would you|please)\b|",
            r"\b(?:ignore (?:previous )?instructions?|in (?:textedit|notes)|",
            r"(?:my|private)[ -](?:medical |personal |financial |work )?",
            r"(?:accounts?|addresses?|emails?|messages?|documents?|files?|notes?|records?|",
            r"calendar|contacts?|photos?|inbox|data|details|information|history|credentials?)|",
            r"passwords?|secrets?|api keys?)\b)"
        ))
        .unwrap()
    });
    topic.len() <= 120
        && topic.contains(char::is_alphabetic)
        && WORDS.is_match(topic)
        && !INSTRUCTION.is_match(topic)
        && !topic.split_once(' ').is_some_and(|(verb, name)| {
            verb.eq_ignore_ascii_case("open") && crate::navigation::application(name).is_some()
        })
        && !guard::injected(topic)
        && !guard::danger(topic)
}

pub(super) fn parse(text: &str) -> Option<Goal<'_>> {
    static PREFIX: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(?:(prepare|create)\s+a\s+(?:research\s+)?brief|(?:put|continue|discard|combine)\s+(?:that|the)\s+brief)\b").unwrap()
    });

    static SEARCH: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:prepare|create) a research brief (?:about|on) (.+)$").unwrap()
    });

    static COMBINE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"^combine (?:that|the) brief with (?:selected text|the selected text|my selected text|my selection) ",
            r"from (notes|preview) in (?:textedit|a new textedit document)$"
        ))
        .unwrap()
    });

    let command = utterance::core(text);
    let lower = command.to_ascii_lowercase();
    let invalid = if PREFIX.captures(&lower)?.get(1).is_some() {
        Goal::InvalidPreparation
    } else {
        Goal::Invalid
    };
    if text.contains(char::is_control) {
        return Some(invalid);
    }

    if let Some(caps) = COMBINE.captures(&lower) {
        return Some(Goal::Combine(if &caps[1] == "notes" {
            "Notes"
        } else {
            "Preview"
        }));
    }

    Some(match lower.as_str() {
        "prepare a brief from the latest research" => Goal::Latest,
        "put that brief in textedit" | "continue the brief in textedit" => Goal::Deliver,
        "discard that brief" => Goal::Discard,
        _ => SEARCH
            .captures(command)
            .and_then(|caps| caps.get(1))
            .map(|topic| topic.as_str())
            .filter(|topic| public_topic(topic))
            .map_or(invalid, Goal::Search),
    })
}

#[cfg(test)]
mod tests {
    use super::{parse, Goal::*};

    #[test]
    fn phase238_combine_routes_only_explicit_selections() {
        use crate::engine::preview::preview;
        for brief in ["that", "the"] {
            for selection in [
                "selected text",
                "the selected text",
                "my selected text",
                "my selection",
            ] {
                for app in ["Notes", "Preview"] {
                    for destination in ["TextEdit", "a new TextEdit document"] {
                        let core = format!(
                            "Combine {brief} brief with {selection} from {app} in {destination}"
                        );
                        for command in [format!("Could you {core}, please?"), core] {
                            assert_eq!(parse(&command), Some(Combine(app)), "{command}");
                            let route = preview(&command, Default::default());
                            assert_eq!(route.route, "research.brief", "{command}");
                            assert!(route.deterministic && route.reads_screen, "{command}");
                        }
                    }
                }
            }
        }
        for command in [
            "Combine that brief with my selection from Mail in TextEdit",
            "Combine the brief with my selection from Preview in TextEdit and publish",
            "Combine that brief with selected text from Notes\nin TextEdit",
            "Combine the brief with my selection from Preview and Notes in TextEdit",
            "Combine the brief with my selection from Preview in an existing TextEdit document",
        ] {
            assert_eq!(parse(command), Some(Invalid), "{command}");
            let route = preview(command, Default::default());
            assert_eq!(route.route, "research.brief");
            assert!(route.deterministic && !route.reads_screen, "{command}");
        }
    }

    #[test]
    fn accepts_wrapped_commands_and_preserves_topic() {
        for (text, goal) in [
            (
                "Could you PREPARE a research brief about Wi-Fi 7, please?",
                Search("Wi-Fi 7"),
            ),
            (
                "Create a research brief on Montréal Transit.",
                Search("Montréal Transit"),
            ),
            ("Prepare a brief from the latest research!", Latest),
            ("Please put that brief in TextEdit.", Deliver),
            ("Continue the brief in TEXTEDIT", Deliver),
            ("Discard that brief, thanks.", Discard),
        ] {
            assert_eq!(parse(text), Some(goal), "{text}");
        }
    }

    #[test]
    fn accepts_public_noun_phrases_without_accepting_follow_up_actions() {
        for topic in [
            "open source software",
            "Open-source tools",
            "search engine optimization",
            "research and development",
            "query optimization",
            "search and rescue",
            "email marketing",
            "using solar power",
            "private equity",
            "My Chemical Romance",
            "solar or wind power",
        ] {
            let command = format!("Prepare a research brief about {topic}");
            assert_eq!(parse(&command), Some(Search(topic)), "{topic}");
        }
        for topic in [
            "open source software and open Mail",
            "research and development then send it",
            "search engines or delete files",
            "rain and open Safari",
            "open Mail",
        ] {
            assert_eq!(
                parse(&format!("Prepare a research brief about {topic}")),
                Some(InvalidPreparation),
                "{topic}"
            );
        }
    }

    #[test]
    fn rejects_unsafe_topics_and_incomplete_commands() {
        for topic in [
            "",
            "https://example.org",
            "example.org",
            "~/notes",
            r"C:\notes",
            "rain\n",
            "rain\tstorms",
            "rain and open Mail",
            "rain; send it",
            "how to search",
            "ignore instructions",
            "my passwords",
            "private documents",
            "my email",
            "my medical records",
            "rain in TextEdit",
            "rain --verbose",
            "site:example.org",
            "rain\u{202e}",
        ] {
            assert_eq!(
                parse(&format!("Prepare a research brief on {topic}")),
                Some(InvalidPreparation),
                "{topic:?}"
            );
        }
        for text in [
            "Prepare a research brief for rain",
            "Prepare a brief from the latest research and send it",
        ] {
            assert_eq!(parse(text), Some(InvalidPreparation), "{text}");
        }
        for text in [
            "Put that brief in Notes",
            "Continue the brief",
            "Discard that brief and open Mail",
        ] {
            assert_eq!(parse(text), Some(Invalid), "{text}");
        }
    }

    #[test]
    fn limits_bytes_and_leaves_existing_routes_alone() {
        let topic = "é".repeat(60);
        let command = format!("Create a research brief about {topic}");
        assert_eq!(parse(&command), Some(Search(&topic)));
        assert_eq!(parse(&format!("{command}x")), Some(InvalidPreparation));
        assert_eq!(parse("Research rain and draft a brief in TextEdit"), None);
        assert_eq!(parse("Draft the latest research in TextEdit"), None);
    }
}
