use super::OrganizerItem;
use anyhow::{ensure, Result};
use tokio::process::Command;

const NOTE: &str = r#"
on run argv
    set noteHTML to item 1 of argv
    tell application id "com.apple.Notes"
        set dest to default folder of default account
        if dest is missing value then error "No default folder"
        if shared of dest then error "Shared folder"
        set createdNote to make new note at dest with properties {body:noteHTML}
        set newID to id of createdNote
        return plaintext of note id newID of dest
    end tell
end run
"#;

const REMINDER: &str = r#"
on run argv
    set requestedTitle to item 1 of argv
    tell application id "com.apple.reminders"
        set dest to default list
        if dest is missing value then error "No default list"
        set createdReminder to make new reminder at dest with properties {name:requestedTitle}
        set newID to id of createdReminder
        set savedReminder to reminder id newID of dest
        if completed of savedReminder then error "Already completed"
        return name of savedReminder
    end tell
end run
"#;

// Calendar's scripting dictionary exposes writable calendars but no default.
const EVENT: &str = r#"
on run argv
    set requestedTitle to item 1 of argv
    set y to (item 2 of argv) as integer
    set m to (item 3 of argv) as integer
    set d to (item 4 of argv) as integer
    set h to (item 5 of argv) as integer
    set mins to (item 6 of argv) as integer
    set spanMinutes to (item 7 of argv) as integer
    set startsAt to current date
    set day of startsAt to 1
    set year of startsAt to y
    set month of startsAt to m
    set day of startsAt to d
    set time of startsAt to h * hours + mins * minutes
    if year of startsAt is not y or (month of startsAt as integer) is not m or day of startsAt is not d then error "Invalid date"
    if time of startsAt is not (h * hours + mins * minutes) then error "Invalid time"
    set endsAt to startsAt + spanMinutes * minutes
    tell application id "com.apple.iCal"
        set candidates to every calendar whose writable is true
        if (count of candidates) is not 1 then error "Expected one writable calendar"
        set dest to item 1 of candidates
        set createdEvent to make new event at end of events of dest with properties {summary:requestedTitle, start date:startsAt, end date:endsAt, allday event:false}
        set newID to uid of createdEvent
        set savedEvent to event id newID of dest
        if uid of savedEvent is not newID or allday event of savedEvent then error "Unexpected event"
        if start date of savedEvent is not startsAt or end date of savedEvent is not endsAt then error "Unexpected dates"
        return summary of savedEvent
    end tell
end run
"#;

fn note_html(text: &str) -> String {
    let body = text
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
        .replace('\n', "<br>");
    format!("<div>{body}</div>")
}

fn matches_readback(expected: &str, stdout: &[u8], note: bool) -> bool {
    // osascript terminates its output with LF. Notes may also end its
    // plaintext with a paragraph break after the enclosing HTML div.
    let Some(actual) = stdout.strip_suffix(b"\n") else {
        return false;
    };
    let expected = expected.as_bytes();
    actual == expected
        || (note && matches!(actual.strip_prefix(expected), Some(b"\n" | b"\r" | b"\r\n")))
}

pub(super) async fn create(item: &OrganizerItem) -> Result<()> {
    let mut command = Command::new("/usr/bin/osascript");
    // End option parsing before passing any user text, including leading "-e".
    command.arg("-e");
    let expected = match item {
        OrganizerItem::Note(text) => {
            command.args([NOTE, "--"]).arg(note_html(text));
            text
        }
        OrganizerItem::Reminder(title) => {
            command.args([REMINDER, "--"]).arg(title);
            title
        }
        OrganizerItem::Event {
            title,
            year,
            month,
            day,
            hour,
            minute,
            duration,
        } => {
            command.args([EVENT, "--"]).arg(title).args([
                year.to_string(),
                month.to_string(),
                day.to_string(),
                hour.to_string(),
                minute.to_string(),
                duration.to_string(),
            ]);
            title
        }
    };

    // A failed read-back can follow a successful write. Never retry or echo
    // osascript diagnostics, which can contain private text.
    // Dropping the task must also stop a script waiting for app launch or permission.
    let output = command.kill_on_drop(true).output().await?;

    ensure!(
        output.status.success()
            && matches_readback(
                expected,
                &output.stdout,
                matches!(item, OrganizerItem::Note(_))
            ),
        "Could not verify creation. Check the destination app before trying again."
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_allow_one_final_paragraph_break_only() {
        let expected = "NWS forecast (F). Saturday low 22 vs 40.";
        for ending in ["", "\n", "\r", "\r\n"] {
            assert!(matches_readback(
                expected,
                format!("{expected}{ending}\n").as_bytes(),
                true
            ));
        }
        for output in [
            format!("{expected}\n\n\n"),
            format!("{expected} \n"),
            format!("{expected} extra\n"),
            "NWS forecast (F).\n".into(),
            expected.into(),
        ] {
            assert!(!matches_readback(expected, output.as_bytes(), true));
        }
        assert!(!matches_readback(
            expected,
            format!("{expected}\n\n").as_bytes(),
            false
        ));
    }

    #[test]
    fn notes_render_markup_as_text() {
        assert_eq!(
            note_html("<br> &amp;\n\"'"),
            "<div>&lt;br&gt; &amp;amp;<br>&quot;&#39;</div>"
        );
    }
}
