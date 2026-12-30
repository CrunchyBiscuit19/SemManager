//! The categories from CLAUDE.md and the items they are attached to.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Category key to the values an item holds in it. Every category may hold several.
pub type Tags = BTreeMap<String, BTreeSet<String>>;

pub struct Axis {
    pub key: &'static str,
    pub label: &'static str,
    /// Allowed values with a short explanation. Empty means free text.
    pub values: &'static [(&'static str, &'static str)],
    pub hint: &'static str,
}

impl Axis {
    pub fn is_fixed(&self) -> bool {
        !self.values.is_empty()
    }
}

pub const AXES: &[Axis] = &[
    Axis {
        key: "scope",
        label: "Scope",
        hint: "How much does it cover?",
        values: &[
            ("degree", "More than one academic year"),
            ("semester", "A whole semester, or the academic year around it"),
            ("module", "One module"),
        ],
    },
    Axis { key: "module", label: "Module", hint: "CS3230", values: &[] },
    Axis {
        key: "activity",
        label: "Activity",
        hint: "Which part of the module?",
        values: &[
            ("lecture", "Slides, weekly topics, readings"),
            ("tutorial", "Tutorials, recitations, worksheets"),
            ("lab", "Lab sessions"),
            ("assignment", "Graded take-home work, including projects"),
            ("exam", "Quizzes, midterms, finals, practicals"),
            ("general", "The module as a whole: syllabus, textbook"),
        ],
    },
    Axis {
        key: "role",
        label: "Role",
        hint: "What is it to you?",
        values: &[
            ("material", "Given to learn from or build on"),
            ("reference", "Looked up, not read through"),
            ("brief", "What an assignment or lab requires"),
            ("question", "Tutorial sheets and exam papers"),
            ("solution", "An answer key, whoever wrote it"),
            ("work", "Your attempts, code, submissions and exam scripts"),
            ("notes", "Explanations and summaries"),
            ("cheatsheet", "Condensed for use in an exam"),
            ("info", "Syllabus, schedule, timetable, exam instructions"),
            ("record", "Receipts, feedback, marked scripts, bills"),
            ("support", "Only serves other files"),
        ],
    },
    Axis {
        key: "assessment",
        label: "Assessment",
        hint: "Which exam?",
        values: &[
            ("quiz", "Quiz"),
            ("midterm", "Midterm"),
            ("final", "Final"),
            ("practical", "Practical"),
        ],
    },
    Axis { key: "session", label: "Session", hint: "2526S1", values: &[] },
    Axis {
        key: "source",
        label: "Paper source",
        hint: "Where does the paper come from?",
        values: &[
            ("practice", "Given out as preparation. Add past if it is a reused paper"),
            ("past", "A real exam that other people sat"),
            ("actual", "The assessment you sat"),
        ],
    },
    Axis { key: "number", label: "Number", hint: "01 or W05", values: &[] },
    Axis { key: "topic", label: "Topic", hint: "graphs", values: &[] },
    Axis { key: "author", label: "Author", hint: "staff, me or a name", values: &[] },
    Axis {
        key: "status",
        label: "Status",
        hint: "",
        values: &[
            ("current", "In use"),
            ("draft", "Not finished"),
            ("submitted", "The version you handed in"),
            ("old", "Superseded"),
        ],
    },
];

pub fn axis(key: &str) -> Option<&'static Axis> {
    AXES.iter().find(|a| a.key == key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    File,
    Folder,
    Repo,
}

impl Kind {
    pub const ALL: [Kind; 3] = [Kind::File, Kind::Folder, Kind::Repo];

    pub fn key(self) -> &'static str {
        match self {
            Kind::File => "file",
            Kind::Folder => "folder",
            Kind::Repo => "repo",
        }
    }
}

/// One entry in the meta file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default)]
    pub tags: Tags,
    /// Size and modified time identify a file that was renamed outside the app.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<String>,
    /// When the tags last changed. Decides which side wins a merge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited: Option<String>,
    /// Fields written by a newer version, kept as they are.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Item {
    pub fn new(kind: Kind) -> Self {
        Item {
            kind,
            url: None,
            tags: Tags::new(),
            size: None,
            modified: None,
            edited: None,
            extra: Map::new(),
        }
    }
}

pub fn has(tags: &Tags, key: &str, value: &str) -> bool {
    tags.get(key).is_some_and(|v| v.contains(value))
}

pub fn add(tags: &mut Tags, key: &str, value: &str) {
    let value = value.trim();
    if !value.is_empty() {
        tags.entry(key.to_owned()).or_default().insert(value.to_owned());
    }
}

pub fn remove(tags: &mut Tags, key: &str, value: &str) {
    if let Some(values) = tags.get_mut(key) {
        values.remove(value);
        if values.is_empty() {
            tags.remove(key);
        }
    }
}

/// Categories that every item needs but this one lacks.
pub fn missing_required(tags: &Tags) -> Vec<&'static str> {
    let empty = |key: &str| tags.get(key).is_none_or(BTreeSet::is_empty);
    let mut missing = Vec::new();
    if empty("scope") {
        missing.push("scope");
    }
    if has(tags, "scope", "module") {
        missing.extend(["module", "activity"].into_iter().filter(|k| empty(k)));
    }
    if empty("role") {
        missing.push("role");
    }
    missing
}

#[cfg(test)]
pub fn tags(pairs: &[(&str, &str)]) -> Tags {
    let mut t = Tags::new();
    for (k, v) in pairs {
        add(&mut t, k, v);
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn required_tags_depend_on_scope() {
        assert_eq!(missing_required(&Tags::new()), ["scope", "role"]);
        assert_eq!(missing_required(&tags(&[("scope", "module")])), ["module", "activity", "role"]);
        assert!(missing_required(&tags(&[("scope", "semester"), ("role", "info")])).is_empty());
    }

    #[test]
    fn removing_the_last_value_removes_the_category() {
        let mut t = tags(&[("role", "notes")]);
        remove(&mut t, "role", "notes");
        assert!(t.is_empty());
    }
}
