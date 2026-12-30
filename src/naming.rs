//! The filename convention from CLAUDE.md: `<CourseCode>_<Title>.<ext>`.

use crate::model::{Tags, add};

/// `CS2040S`, `GESS1025`: two to four capitals, four digits, up to two capitals.
pub fn is_course_code(s: &str) -> bool {
    let letters = s.chars().take_while(char::is_ascii_uppercase).count();
    let rest = &s[letters..];
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let suffix = &rest[digits..];
    (2..=4).contains(&letters)
        && digits == 4
        && suffix.len() <= 2
        && suffix.chars().all(|c| c.is_ascii_uppercase())
}

/// `Y3S2`
pub fn is_semester(s: &str) -> bool {
    matches!(s.as_bytes(), [b'Y', y, b'S', n] if y.is_ascii_digit() && n.is_ascii_digit())
}

/// `AY2627`
fn is_academic_year(s: &str) -> bool {
    s.len() == 6 && s.starts_with("AY") && s[2..].chars().all(|c| c.is_ascii_digit())
}

/// `2526S1`
fn is_session(s: &str) -> bool {
    s.len() == 6 && s[..4].chars().all(|c| c.is_ascii_digit()) && matches!(&s[4..], "S1" | "S2")
}

fn is_prefix(s: &str) -> bool {
    is_course_code(s) || is_semester(s) || is_academic_year(s) || s == "Degree"
}

pub fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

/// Whether a name follows the convention.
pub fn follows_convention(name: &str) -> bool {
    let (stem, _) = split_ext(name);
    stem.split_once('_').is_some_and(|(prefix, title)| {
        is_prefix(prefix)
            && title.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit())
            && title.chars().all(|c| c.is_ascii_alphanumeric())
    })
}

pub fn build(prefix: &str, title: &str, ext: &str) -> String {
    let prefix = prefix.trim();
    let title = pascal(title);
    if prefix.is_empty() { format!("{title}{ext}") } else { format!("{prefix}_{title}{ext}") }
}

const NUMBERED: [&str; 9] =
    ["Lecture", "Tutorial", "Lab", "Assignment", "Quiz", "Project", "Reflection", "Week", "Chapter"];

/// "tutorial #3 solutions" becomes "Tutorial03Solutions".
pub fn pascal(text: &str) -> String {
    let mut words: Vec<String> = Vec::new();
    for w in text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()) {
        let mut chars = w.chars();
        let first = chars.next().into_iter().flat_map(char::to_uppercase);
        words.push(first.chain(chars).collect());
    }
    let mut out = String::new();
    for w in &words {
        let single_digit = w.len() == 1 && w.chars().all(|c| c.is_ascii_digit());
        if single_digit && NUMBERED.iter().any(|n| out.ends_with(n)) {
            out.push('0');
        }
        out.push_str(w);
    }
    // The same for a number already attached: Tutorial3
    for n in NUMBERED {
        if let Some(rest) = out.strip_prefix(n) {
            let digits = rest.chars().take_while(char::is_ascii_digit).count();
            if digits == 1 {
                return format!("{n}0{rest}");
            }
        }
    }
    out
}

/// Splits a dropped file's name into a likely prefix and title.
pub fn guess(name: &str) -> (Option<String>, String) {
    let (stem, _) = split_ext(name);
    let mut prefix = None;
    let rest: Vec<&str> = stem
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            let up = w.to_uppercase();
            if prefix.is_none() && (is_course_code(&up) || is_semester(&up)) {
                prefix = Some(up);
                return false;
            }
            !w.is_empty()
        })
        .collect();
    (prefix, pascal(&rest.join(" ")))
}

/// Splits `Tutorial03DynamicProgramming` into words and numbers. `2526S1` stays whole.
fn words(title: &str) -> Vec<String> {
    let chars: Vec<char> = title.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let six: String = chars[i..].iter().take(6).collect();
        if is_session(&six) {
            out.push(six);
            i += 6;
            continue;
        }
        let start = i;
        i += 1;
        if chars[start].is_ascii_digit() {
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
        } else {
            while i < chars.len() && chars[i].is_alphabetic() {
                let next_is_lower = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
                // Break at "aB" and before the last capital of "AIFor".
                if chars[i].is_uppercase() && (chars[i - 1].is_lowercase() || next_is_lower) {
                    break;
                }
                i += 1;
            }
        }
        out.push(chars[start..i].iter().collect());
    }
    out
}

/// Tags that a well-formed name makes obvious. The paper source is not guessed from a session,
/// because CLAUDE.md requires reading the title page for that.
pub fn suggest(name: &str) -> Tags {
    let mut t = Tags::new();
    let (stem, _) = split_ext(name);
    let (prefix, title) = match stem.split_once('_') {
        Some((p, rest)) if is_prefix(p) => (p, rest),
        _ => return t,
    };
    if is_course_code(prefix) {
        add(&mut t, "scope", "module");
        add(&mut t, "module", prefix);
    } else {
        add(&mut t, "scope", if prefix == "Degree" { "degree" } else { "semester" });
    }

    let w = words(title);
    let has = |options: &[&str]| w.iter().any(|x| options.contains(&x.as_str()));
    let first = w.first().map(String::as_str).unwrap_or_default();
    let number = w.get(1).filter(|n| n.len() <= 2 && n.chars().all(|c| c.is_ascii_digit()));

    let mut default_role = None;
    match first {
        "Lecture" => {
            add(&mut t, "activity", "lecture");
            default_role = Some("material");
        }
        "Tutorial" => {
            add(&mut t, "activity", "tutorial");
            default_role = Some("question");
        }
        "Lab" => {
            add(&mut t, "activity", "lab");
            default_role = Some("brief");
        }
        "Assignment" | "Project" => {
            add(&mut t, "activity", "assignment");
            default_role = Some("brief");
        }
        "Syllabus" | "Schedule" | "Calendar" | "Timetable" => default_role = Some("info"),
        "Textbook" => default_role = Some("reference"),
        "Bill" => default_role = Some("record"),
        _ => {}
    }
    if t.contains_key("activity")
        && let Some(n) = number
    {
        add(&mut t, "number", n);
    }

    let assessment = [("Quiz", "quiz"), ("Midterm", "midterm"), ("Final", "final"), ("Practical", "practical")]
        .into_iter()
        .find(|(word, _)| has(&[word]));
    if let Some((_, a)) = assessment {
        add(&mut t, "activity", "exam");
        add(&mut t, "assessment", a);
        if let Some(s) = w.iter().find(|x| is_session(x)) {
            add(&mut t, "session", s);
            default_role = Some("question");
        }
        if has(&["Sample", "Mock", "Practice"]) {
            add(&mut t, "source", "practice");
            default_role = Some("question");
        }
        if first == "Quiz"
            && let Some(n) = number
        {
            add(&mut t, "number", n);
        }
    }

    let mut role = None;
    match w.last().map(String::as_str).unwrap_or_default() {
        "Slides" => role = Some("material"),
        "Notes" | "Summary" => role = Some("notes"),
        "Solutions" => role = Some("solution"),
        "Attempt" => role = Some("work"),
        "Submission" => {
            role = Some("work");
            add(&mut t, "status", "submitted");
        }
        "Script" => {
            role = Some("work");
            add(&mut t, "role", "record");
            if assessment.is_some() {
                add(&mut t, "source", "actual");
            }
        }
        "Receipt" => role = Some("record"),
        "Cheatsheet" => {
            role = Some("cheatsheet");
            add(&mut t, "activity", "exam");
        }
        _ => {}
    }
    if let Some(r) = role.or(default_role) {
        add(&mut t, "role", r);
    }
    if is_course_code(prefix) && !t.contains_key("activity") && matches!(first, "Syllabus" | "Schedule" | "Textbook") {
        add(&mut t, "activity", "general");
    }
    t
}

/// Why Windows, Drive or Obsidian would reject a name.
pub fn problem(name: &str) -> Option<String> {
    let name_trimmed = name.trim();
    if name_trimmed.is_empty() || split_ext(name_trimmed).0.is_empty() {
        return Some("Enter a name".into());
    }
    if let Some(c) = name.chars().find(|c| r#"\/:*?"<>|"#.contains(*c) || c.is_control()) {
        return Some(format!("A name can't contain {c}"));
    }
    if name.ends_with(['.', ' ']) || name.starts_with(' ') {
        return Some("A name can't end with a dot or start or end with a space".into());
    }
    if name.starts_with('.') {
        return Some("Names starting with a dot are hidden".into());
    }
    if name.encode_utf16().count() > 200 {
        return Some("The name is too long".into());
    }
    let stem = name.split('.').next().unwrap_or_default().to_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL"].contains(&stem.as_str())
        || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit()));
    reserved.then(|| format!("Windows reserves the name {stem}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::tags;

    #[test]
    fn accepts_every_new_name_in_claude_md() {
        let doc = include_str!("../CLAUDE.md");
        let table = doc.split("| Existing name | New name |").nth(1).unwrap().split("\n\n").next().unwrap();
        let names: Vec<&str> = table
            .lines()
            .skip(2)
            .filter_map(|l| l.split('|').nth(2)?.trim().strip_prefix('`')?.strip_suffix('`'))
            .collect();
        assert_eq!(names.len(), 11);
        for n in names {
            assert!(follows_convention(n), "{n}");
            assert!(problem(n).is_none(), "{n}");
        }
        for n in ["Y1S2_Calendar.ics", "AY2526_AcademicCalendar.pdf", "Degree_ProgressReport.pdf"] {
            assert!(follows_convention(n), "{n}");
        }
        for n in ["CS2100_TQ03_tut03qns.pdf", "midterm.pdf", "CS2106_midterm.pdf", "cs2106_Final.pdf"] {
            assert!(!follows_convention(n), "{n}");
        }
    }

    #[test]
    fn titles_become_pascal_case() {
        assert_eq!(pascal("tutorial #3 solutions"), "Tutorial03Solutions");
        assert_eq!(pascal("Lecture 10"), "Lecture10");
        assert_eq!(pascal("Tutorial3"), "Tutorial03");
        assert_eq!(pascal("process-abstraction in unix"), "ProcessAbstractionInUnix");
        assert_eq!(pascal("Final2425S1Solutions"), "Final2425S1Solutions");
        assert_eq!(build("CS3230", "lab 4", ".pdf"), "CS3230_Lab04.pdf");
        assert_eq!(guess("cs3230 tutorial 3 (questions).pdf"), (Some("CS3230".into()), "Tutorial03Questions".into()));
        assert_eq!(guess("lec01a.pdf"), (None, "Lec01a".into()));
    }

    #[test]
    fn suggestions() {
        assert_eq!(
            suggest("CS3230_Tutorial03Solutions.pdf"),
            tags(&[("scope", "module"), ("module", "CS3230"), ("activity", "tutorial"), ("number", "03"), ("role", "solution")])
        );
        assert_eq!(
            suggest("CS2106_Final2425S1Solutions.pdf"),
            tags(&[("scope", "module"), ("module", "CS2106"), ("activity", "exam"), ("assessment", "final"), ("session", "2425S1"), ("role", "solution")])
        );
        assert_eq!(
            suggest("ST2334_Midterm2526S1SampleA.pdf"),
            tags(&[("scope", "module"), ("module", "ST2334"), ("activity", "exam"), ("assessment", "midterm"), ("session", "2526S1"), ("source", "practice"), ("role", "question")])
        );
        let script = suggest("CS2106_Midterm2526S1Script.pdf");
        assert_eq!(script["role"], ["record", "work"].map(String::from).into());
        assert_eq!(script["source"], ["actual".to_owned()].into());
        let sister = suggest("CS2040S_IT5003Final2526S1.pdf");
        assert_eq!(sister["assessment"], ["final".to_owned()].into());
        assert_eq!(suggest("Y3S2_Calendar.ics"), tags(&[("scope", "semester"), ("role", "info")]));
        assert_eq!(suggest("CS2106_FinalCheatsheet.pdf")["role"], ["cheatsheet".to_owned()].into());
        assert!(suggest("random file.pdf").is_empty());
        assert!(!suggest("CS2106_Lecture03ProcessAbstraction.pdf").contains_key("assessment"));
    }

    #[test]
    fn bad_names() {
        for n in ["", " ", ".pdf", "a/b", "a:b", "CON", "nul.txt", "LPT1", "a.", "a ", ".hidden"] {
            assert!(problem(n).is_some(), "{n:?}");
        }
        assert!(problem("CS3230_Lab04.pdf").is_none());
        assert!(problem("Console.md").is_none());
    }
}
