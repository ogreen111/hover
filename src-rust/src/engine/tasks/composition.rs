use super::{brief_goal, result_count, LazyLock, Regex, Selection, Task};

pub(super) fn parse(text: &str) -> Option<Task> {
    static REQUEST: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)^(?P<start>find|look up|search for|research) (?P<topic>.+?)",
            r"(?P<place> near (?:my hotel|me|here))?",
            r"(?P<compare>(?:, |,? (?:and then|then|and) )compare (?:their )?(?:reviews|ratings))?",
            r"(?P<join>,? (?:and then|then|and) )(?P<verb>save|create|draft|put) ",
            r"(?:a (?:brief|summary)|(?:the )?top (?P<top>\w+)(?: by ratings?)?|(?P<sources>\w+) sources?)",
            r" (?P<prep>in|to) (?P<app>(?:apple )?notes|textedit)(?P<extra>[ ,].+)?$"
        )).unwrap()
    });
    let command = crate::utterance::core(text);
    let m = REQUEST.captures(command)?;
    if m.name("extra").is_some() {
        return Some(Task::Invalid(
            "Choose one destination and no additional actions.",
        ));
    }
    let ask = m.name("place").is_some();
    // Leave the original research grammar (including plain TextEdit briefs) to SAVE.
    if !ask
        && m["start"].eq_ignore_ascii_case("research")
        && (m["join"].eq_ignore_ascii_case(" and ")
            || (m.name("compare").is_some() && m["join"].eq_ignore_ascii_case(", and ")))
        && m["prep"].eq_ignore_ascii_case("in")
    {
        return None;
    }

    let topic = m["topic"].trim();
    let topic = if topic
        .get(..4)
        .is_some_and(|s| s.eq_ignore_ascii_case("the "))
    {
        &topic[4..]
    } else {
        topic
    };
    // Remove dictation punctuation only for a recognized public city/state pair.
    let normalized;
    let lower = topic.to_lowercase();
    let mut subject = lower.as_str();
    let topic = if let Some((prefix, area)) = lower
        .rsplit_once(" near ")
        .filter(|(_, area)| area.contains(',') || area.ends_with(" or") || area.ends_with(" me"))
    {
        if !crate::places::lookup(&format!("weather in {area}"))
            .and_then(Result::ok)
            .is_some_and(|city| city.name == area || city.name.replace(", ", " ") == area)
        {
            return Some(Task::Invalid("Choose a recognized US city and state."));
        }
        subject = prefix;
        normalized = format!("{subject} near {}", area.replace(", ", " "));
        &normalized
    } else {
        topic
    };
    // public_topic rejects command clauses while allowing conjunctions within a topic.
    if text.contains(char::is_control)
        || !brief_goal::public_topic(topic)
        || subject.split([' ', '-']).any(|word| {
            matches!(
                word,
                "then"
                    | "book"
                    | "purchase"
                    | "reserve"
                    | "also"
                    | "compare"
                    | "my"
                    | "me"
                    | "here"
                    | "save"
                    | "draft"
                    | "send"
                    | "delete"
                    | "submit"
            )
        })
    {
        return Some(Task::Invalid("Choose one short public research topic."));
    }
    let textedit = m["app"].eq_ignore_ascii_case("textedit");
    if textedit != matches!(m["verb"].to_ascii_lowercase().as_str(), "draft" | "put") {
        return Some(Task::Invalid("Save in Notes or draft in TextEdit."));
    }
    let top = m.name("top");
    if m.name("compare").is_some() && top.is_none() {
        return Some(Task::Invalid(
            "Specify the top two to five results by rating.",
        ));
    }
    let selection = if let Some(count) = top.or_else(|| m.name("sources")) {
        let Some(n) = result_count(count.as_str()) else {
            return Some(Task::Invalid(
                "Ask for two to five sources or rated results.",
            ));
        };
        if top.is_some() {
            Selection::Ratings(n)
        } else {
            Selection::Sources(n)
        }
    } else {
        Selection::Brief
    };
    Some(if ask {
        Task::AskPlace {
            topic: topic.to_owned(),
            selection,
            textedit,
        }
    } else {
        Task::SaveBrief {
            topic: Some(topic.to_owned()),
            selection,
            textedit,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distinguishes_missing_and_explicit_locations() {
        assert!(matches!(
            parse("Find the best restaurants near my hotel, compare their reviews, and save the top five in Notes."),
            Some(Task::AskPlace { topic, selection: Selection::Ratings(5), textedit: false }) if topic == "best restaurants"
        ));
        assert!(matches!(
            parse("Find restaurants near downtown Charleston, compare their reviews, and save the top three in Notes"),
            Some(Task::SaveBrief { topic: Some(topic), selection: Selection::Ratings(3), textedit: false }) if topic == "restaurants near downtown Charleston"
        ));
    }

    #[test]
    fn recognizes_explicit_outputs() {
        for (text, expected, editor) in [
            (
                "Could you look up Lake Erie then save a summary to Notes please?",
                Selection::Brief,
                false,
            ),
            (
                "Search for Lake Erie and draft the top 3 by rating in TextEdit",
                Selection::Ratings(3),
                true,
            ),
            (
                "Find Lake Erie, and then save four sources to Apple Notes",
                Selection::Sources(4),
                false,
            ),
        ] {
            assert!(
                matches!(parse(text), Some(Task::SaveBrief { topic: Some(topic), selection, textedit })
                if topic == "Lake Erie" && selection == expected && textedit == editor),
                "{text}"
            );
        }
    }

    #[test]
    fn public_subjects_and_state_codes_are_not_commands() {
        for subject in [
            "cafes near Portland OR",
            "fish and chips restaurants",
            "cafes near Portland, ME",
            "bed and breakfasts near Portland, Oregon",
        ] {
            let goal = format!("Find {subject} and save a summary in Notes");
            assert!(
                matches!(parse(&goal), Some(Task::SaveBrief {topic:Some(t), ..}) if t.to_lowercase() == subject.to_lowercase().replace(", ", " ")),
                "{goal}"
            );
        }
    }

    #[test]
    fn spoken_city_and_state() {
        assert!(
            matches!(parse("Find cafes near Charleston, South Carolina, compare their reviews, and save the top three in Notes."),
            Some(Task::SaveBrief { topic: Some(t), selection: Selection::Ratings(3), textedit:false }) if t == "cafes near charleston south carolina")
        );
        assert!(matches!(
            parse("Find cafes and save a summary in Notes then send it"),
            Some(Task::Invalid(_))
        ));
    }

    #[test]
    fn rejects_extra_actions_and_ambiguous_requests() {
        for text in [
            "Find cafes and email Bob and save a summary in Notes",
            "Find cafes then book one and save a summary in Notes",
            "Find my medical records and save a summary to Notes",
            "Find cafes and compare ratings and save two sources in Notes",
            "Find cafes and save six sources to Notes",
            "Find cafes and draft a summary in Notes",
            "Find cafes and save a summary in Notes then send it",
            "Find cafes and save a summary in Notes or TextEdit",
            "Find cafes and save a summary",
            "Find cafes in Notes",
            "Find cafes and compare their reviews",
            "Find cafes and save a summary in Notes\n",
        ] {
            assert!(
                matches!(parse(text), None | Some(Task::Invalid(_))),
                "{text}"
            );
        }
        assert!(parse("Research cafes and draft a brief in TextEdit").is_none());
    }
}
