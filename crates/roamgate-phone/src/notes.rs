//! What is new in an install, for the phone's notification: the notes an
//! agent gives, or the subjects of the commits since the previous install
//! of that package on that device. Pure: the caller runs git. The cases
//! are `contract/vectors/phone-install-notes.json`.

/// The notes are this long at most (characters).
pub const MAX_NOTES_CHARS: usize = 500;
/// The commit subjects named, the newest first; the others are counted.
pub const MAX_SUBJECTS: usize = 4;
/// One subject is this long at most (characters).
const MAX_SUBJECT_CHARS: usize = 120;
/// What the first install of a package on a device says.
pub const FIRST_INSTALL: &str = "First install";

fn clip(text: &str, chars: usize) -> &str {
    match text.char_indices().nth(chars) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// An agent's notes as the phone shows them: plain text, one line per
/// change (blank lines and control characters dropped, each line
/// trimmed), 500 characters at most; none when nothing is left.
pub fn clean_notes(text: &str) -> Option<String> {
    let lines: Vec<String> = text
        .lines()
        .map(|line| {
            line.chars()
                .map(|c| if c.is_control() { ' ' } else { c })
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
        })
        .filter(|line| !line.is_empty())
        .collect();
    let joined = lines.join("\n");
    let clipped = clip(&joined, MAX_NOTES_CHARS).trim_end();
    (!clipped.is_empty()).then(|| clipped.to_owned())
}

/// The words of an APK's file name that may name the commit it was built
/// from (`gym-783fbfc.apk`): hexadecimal, 7 to 40 digits, not only
/// decimal ones (a version or a date). The caller asks git which one is
/// a commit.
pub fn commit_candidates(file_name: &str) -> Vec<String> {
    let stem = file_name
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(file_name)
        .trim_end_matches(".apk");
    let mut out: Vec<String> = Vec::new();
    for word in stem.split(|c: char| !c.is_ascii_alphanumeric()) {
        let word = word
            .strip_prefix('g')
            .filter(|rest| rest.len() >= 7)
            .unwrap_or(word);
        if (7..=40).contains(&word.len())
            && word.bytes().all(|b| b.is_ascii_hexdigit())
            && !word.bytes().all(|b| b.is_ascii_digit())
        {
            let word = word.to_ascii_lowercase();
            if !out.contains(&word) {
                out.push(word);
            }
        }
    }
    out
}

/// The notes of the commits between two installs, newest first: the
/// first four subjects, then "and N more"; none without a commit.
pub fn derived_notes(subjects: &[String]) -> Option<String> {
    let subjects: Vec<&str> = subjects
        .iter()
        .map(|subject| subject.trim())
        .filter(|subject| !subject.is_empty())
        .collect();
    if subjects.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = subjects
        .iter()
        .take(MAX_SUBJECTS)
        .map(|subject| clip(subject, MAX_SUBJECT_CHARS).trim_end().to_owned())
        .collect();
    if subjects.len() > MAX_SUBJECTS {
        lines.push(format!("and {} more", subjects.len() - MAX_SUBJECTS));
    }
    clean_notes(&lines.join("\n"))
}

#[cfg(test)]
mod tests {
    use roamgate_protocol::vectors::{self, Call};
    use serde_json::{Value, json};

    use super::*;

    fn strings(value: &Value) -> Vec<String> {
        value
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    fn run(call: &Call) -> Value {
        let text = || vectors::text(&call.args[0]).unwrap_or_default();
        match call.target().as_str() {
            "notes.clean_notes" => json!(clean_notes(&text())),
            "notes.commit_candidates" => json!(commit_candidates(&text())),
            "notes.derived_notes" => json!(derived_notes(&strings(&call.args[0]))),
            "notes.FIRST_INSTALL" => json!(FIRST_INSTALL),
            other => panic!("phone-install-notes.json names {other}, unknown here"),
        }
    }

    /// Every case of `contract/vectors/phone-install-notes.json`.
    #[test]
    fn phone_install_notes_vectors() {
        let file = vectors::load("phone-install-notes");
        let mut failures = Vec::new();
        for case in &file.cases {
            for (index, call) in case.calls.iter().enumerate() {
                let got = run(call);
                let want = call.result.clone().unwrap_or(Value::Null);
                let want = vectors::text(&want).map_or(want, Value::String);
                if got != want {
                    failures.push(format!("{} #{index}: got {got}, want {want}", case.title()));
                }
            }
        }
        assert!(failures.is_empty(), "{}", failures.join("\n"));
    }
}
