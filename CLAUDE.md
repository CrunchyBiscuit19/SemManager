# SemManager

Reference for categorizing the user's NUS files in `G:\My Drive\NUS`.
Derived from Y1S1 to Y3S1 (about 4,000 files, 25 modules), December 2026.

This folder also holds SemManager, the Rust app that applies these categories (section 8).

**Layout from Y3S2 onwards:** every file sits directly in its semester folder. Tags do the organizing.
- A folder the user makes by hand counts as one item. Its contents are not tagged.
- A git repo is stored as a link only and cloned to `Desktop\NUSRepos`.
- Y1S1 to Y3S1 keep their old layouts and have no saved tags.

**Tags** are saved in `.semmanager.json` in each semester folder. Change them through the app. If the file must be edited
directly, reread it first, change only the items concerned, and keep fields you don't recognize.

## Core idea

Categories are tags on independent axes. A file can hold several values on one axis.
Never force one label, and never duplicate a file to give it a second category.

Every file gets a **scope** and at least one **role**. Module files also get at least one **activity**.
The other fields are filled in only when they apply.

## 1. Scope: how much does the file cover?

| Scope | Covers | Examples |
|---|---|---|
| `degree` | More than one academic year | Curriculum, academic plan declaration, degree progress report, `Modules.gsheet` |
| `semester` | A whole semester, or the academic year around it | Timetable, `nusmods_calendar.ics`, `nusmods_planner.json`, CourseReg schedule, academic calendar, bill, contacts, Examplify briefing |
| `module` | One module | Everything else |

- Semester files are the "meta" files. They belong to no module.
- An academic calendar covers both semesters of its year, so it gets both.
- Judge by content, not folder. `Y3S1\Misc\EdurecGraduationReport.pdf` is `degree`. `Y2S2\_misc\cfg1002_*.pdf`
  is module CFG1002. `Y3S1\Misc\Untitled.md` is a CS3241 note.
- A syllabus or lesson plan is about one module, so it is `module` + `general` + `info`, not `semester`.

## 2. Activity: which part of the module?

| Activity | Covers |
|---|---|
| `lecture` | Slides, weekly topics, readings |
| `tutorial` | Tutorials, recitations, worksheets |
| `lab` | Lab sessions |
| `assignment` | Graded take-home work: problem sets, essays, reflections, CAs, projects |
| `exam` | Quizzes, midterms, finals, practicals |
| `general` | The module as a whole: syllabus, textbook |

Tag the activity a file came from, plus any it is used for. Its home is where it came from.
Semester files may have an activity too (Examplify briefing: `semester` + `exam`).

## 3. Role: what is it to the user?

| Role | Covers |
|---|---|
| `material` | Given to learn from or build on: slides, readings, datasets, starter code, sample programs |
| `reference` | Looked up, not read through: textbooks, formula sheets, lookup tables, manuals |
| `brief` | States what an assignment or lab requires |
| `question` | Tutorial sheets and exam papers |
| `solution` | An answer key, whoever wrote it |
| `work` | The user's own attempts, code, submissions and exam scripts |
| `notes` | Explanations and summaries |
| `cheatsheet` | Condensed for use in an exam |
| `info` | Syllabus, schedule, timetable, exam instructions |
| `record` | Proof that something happened: receipts, feedback, marked scripts, bills |
| `support` | Only serves other files: images, scripts, installers |

## 4. Assignments and labs: brief versus work

| File | Role |
|---|---|
| Instructions, specification, rubric | `brief` |
| Provided skeleton code, dataset, sample program | `material` |
| The user's drafts, code, workings | `work` |
| The version handed in | `work`, status `submitted` |
| Model answers | `solution` |
| Receipt, TEAMMATES proof, feedback | `record` |

- A fill-in worksheet is a `brief` while blank and `work` once filled in, even if its name still looks like the brief.
  `HSA1000\Assignment01FieldObservationExercise.docx` and the `CS2106_LXX_AnswerBook.docx` files are filled in.
- The user's student number, NUSNET ID or name in a filename usually means `work`. `receipt_...` means `record`.
- Code is not automatically `work`. The CS3241 assignment zips are provided skeletons and samples, so `material`.

## 5. Exam papers

Every paper, solution and script records three things beyond its role.

**Assessment:** `quiz`, `midterm`, `final` or `practical`, numbered if needed.

**Session:** the academic year and semester the paper was set for, such as `2425S1`.

**Source**, one or more of:

| Source | Meaning |
|---|---|
| `practice` | Given out as preparation: sample, mock or practice paper |
| `past` | A real exam that other people sat: an earlier session, or a sister or predecessor module |
| `actual` | The assessment the user sat |

Source combined with role gives the separation the user asked for:

| | `question` | `solution` |
|---|---|---|
| `practice` | Practice paper | Practice paper solution |
| `past` | Past year paper | Past year paper solution |
| `actual` | Actual paper (rarely released) | Actual paper solution (only if released) |

- **Practice papers are often reused past papers, but not always.** Reused: `practice` + `past`, one file.
  Written fresh: `practice` only. Never infer one from the other.
- `actual` never combines with `practice` or `past` for the same user.
- A question and its solution in one file is `question` + `solution`.
- The user's marked script is `work` + `record`, source `actual`. It is not a `question` or a `solution`.
- Class statistics or an examiner's report on the actual paper is `record`, source `actual`.
- Exam venue, format and rules are `info`, with no source.

### Deciding the source

Read the title page. Filenames are not reliable enough.

1. Labelled sample, mock or practice, or handed out as such: `practice`.
2. A real paper from an earlier session or another module: `past`. If step 1 also holds, use both.
3. The user's own module and session, and not labelled as practice: `actual`.
4. Still unclear: leave the source unset and ask.

A matching session does not prove `actual`, because practice papers carry the current session too.

| User semester | Session |
|---|---|
| Y1S1, Y1S2 | 2425S1, 2425S2 |
| Y2S1, Y2S2 | 2526S1, 2526S2 |
| Y3S1, Y3S2 | 2627S1, 2627S2 |

### Verified examples

Each was opened, not judged by name.

| File | Result |
|---|---|
| ST2334 `midterm-2526-Sem1-sampleA.pdf` | `practice` question. Carries the user's own session but is a sample |
| CS2030S `pa2-mock.pdf` | `practice` question, same reason |
| CS2100 `CS2100_EP01_MidtermsSample1.pdf` | `practice` + `past` question. Named "Sample", but it is the AY2023/24 S2 midterm |
| CS3230 `midterm_practice_AY202425S2_qns.pdf` | `practice` + `past` question |
| CS2030S `pe2-pracA.pdf` | `past` question. "prac" means practical, not practice |
| CS2040S `IT5003-2025-26-S1-final.pdf` | `past` question. Same session, but a sister module |
| CS3241 `EX26FallAns.pdf` | `past` solution. The name suggests 2026, but the title page says AY2025/26 |
| CS3241 `MT2025 with sample ans.pdf` | `past` question + solution |
| CS3210 `tutorial10_2425s1_examqn.pdf` | `past` question, activity `tutorial` + `exam` |
| ST2334 `midterm-2510-sol.pdf` | `actual` solution. 2510 means October 2025 |
| CS2106 `midterm_reference_solution-1.pdf` | `actual` solution |
| CS2030S `2425-s1-midterm-ans.pdf` | `actual` solution |
| CS3210 `MT\midterm_questions.pdf` | `actual` question |
| CS2106 `midterm.pdf` | `actual` script (`work` + `record`), not a paper |
| CS2100 `CS2100_ES01_MidtermsReport.pdf` | `actual` `record` (class statistics), not a solution |
| CS3230 `FinalExam.pdf` | `info`, not a paper |

## 6. Optional details

- **Semester and module:** `Y2S1`, `CS2106`. The module is the one the user took, even if a paper has another code.
- **Number:** `01`, `W05`. Several are allowed. CS2100 `HP_AppA.pdf` serves labs 04 and 05.
- **Topic:** such as graphs or caching. Links files whose lecture, tutorial and week numbers differ. Several allowed.
- **Author:** `staff`, `me`, or a named person (tutor, senior, classmate).
- **Status:** `current`, `draft`, `submitted`, `old`. Replaces folders like `archive`, `Staging`, `crap`, `legacy` and
  the `_old` suffix.

## 7. Filenames

```
<CourseCode>_<Title>.<ext>
```

The name says which course and what is inside. It does not list the tags.
This is the user's most common existing style (`CS2106_C03_ProcessAbstractionInUnix.pdf`) without the letter code.

- **CourseCode:** the module the user took, in capitals with its suffix: `CS2040S`.
- **Title:** a short description in PascalCase, using only letters and digits. One underscore per name, after the code.
- **Numbered items** start with the kind and a two-digit number, then the topic if there is one:
  `Lecture03ProcessAbstraction`, `Tutorial03`, `Lab04`, `Assignment01`.
- **Add a word only when needed to tell files apart.** The original has none. Others end in what they are:
  `Slides`, `Notes`, `Solutions`, `Attempt`, `Submission`, `Script`, `Receipt`. Always `Solutions`, never `Ans`, `Sol`
  or `Answers`.
- **Exam papers** start with the assessment, then the session: `Final2425S1`. Samples add their label:
  `Midterm2526S1SampleA`. A paper from another module keeps that code in the title: `IT5003Final2526S1`.
- **Same content, different format:** same name, different extension.
- **Versions:** no `old`, `new`, `final1` or `(1)`. Status is a tag.
- **No course code:** semester files use the semester (`Y1S2_Calendar.ics`), year-wide files the academic year
  (`AY2526_AcademicCalendar.pdf`), degree files `Degree` (`Degree_ProgressReport.pdf`).

| Existing name | New name |
|---|---|
| `CS2106_C03_ProcessAbstractionInUnix.pdf` | `CS2106_Lecture03ProcessAbstractionInUnix.pdf` |
| `CS2106_N03_ProcessAbstractionInUnix.md` | `CS2106_Lecture03ProcessAbstractionInUnixNotes.md` |
| `CS2100_TQ03_tut03qns.pdf` | `CS2100_Tutorial03.pdf` |
| `CS2100_TS03_tut03ans.pdf` | `CS2100_Tutorial03Solutions.pdf` |
| `MA1522_AQ01_Assignment01Questions.pdf` | `MA1522_Assignment01.pdf` |
| `MA1522_AQ01_Assignment01Workings.pdf` | `MA1522_Assignment01Attempt.pdf` |
| `CS2106_2425S1_FinalsAns.pdf` | `CS2106_Final2425S1Solutions.pdf` |
| `CS2100_EP01_MidtermsSample1.pdf` | `CS2100_Midterm2324S2.pdf` |
| CS2106 `midterm.pdf` | `CS2106_Midterm2526S1Script.pdf` |
| `ST2334_EC02_FinalsCheatsheet.pdf` | `ST2334_FinalCheatsheet.pdf` |
| `CS2100_EM01_MIPSGreenSheet.pdf` | `CS2100_MIPSGreenSheet.pdf` |

**Leave these names alone:** code and project files, datasets, images linked from notes, installers, and submissions
whose name the module dictates. Renaming can break them.

## 8. The app

Rust with egui. `cargo test` runs everything, including the window (without a screen). `cargo build --release` makes
`target\release\semmanager.exe`.

| File | Purpose |
|---|---|
| `src/model.rs` | Categories and values from sections 1 to 6. Keep both in step |
| `src/naming.rs` | Section 7: building names, and suggesting tags from them. A test reads the table there |
| `src/query.rs` | The filter language. The query text is the only state; checkboxes and the AND/OR switch edit it |
| `src/store.rs` | Reads and writes `.semmanager.json`, with a backup on the computer |
| `src/scan.rs` | Compares the folder with the meta file: new, renamed and missing items |
| `src/ops.rs` | Move, copy, rename, Recycle Bin |
| `src/repos.rs` | Links, clones and status, through the `git` command |
| `src/github.rs` | Creates repos on GitHub with the sign-in Git already has |
| `src/obsidian.rs` | Registers the vault and builds `obsidian://` links |
| `src/settings.rs` | Per-computer settings in `%APPDATA%\SemManager` |
| `src/app.rs`, `src/ui/` | State and actions; drawing |

Rules the code must keep:
- Never overwrite a file, and never replace a damaged or missing meta file without asking.
- Every change to the tags goes through `Store::update`, which rereads the file first.
- Tags of a missing file stay until the user removes them, because Drive may still be syncing.
- Never commit, push or delete a clone. Never save or show sign-in details.
- Edit Obsidian's vault list only while Obsidian is closed. It overwrites the file while running.
- A folder is managed only after the user agrees.

To try the app without touching real settings, set `SEMMANAGER_HOME` to an empty folder. Vault registration still uses the
real Obsidian list, so don't press "Open in Obsidian" there.

## Traps in the existing files

- The old letter codes (`Misc\DirectoryFilesConvention.txt`) mix activity with role and changed meaning over time.
  `L` is lab in CS2100 and CS2106 but lecture in CS2109S, CS3230 and CS3241. `C` is slides in ST2334 but own notes in
  CS2040S. `W` is admin in Y1S2, weekly slides in EL1101E and a week folder in CS3230. `EM` is reference sheets in
  CS2100 but past papers in MA1521. Read codes per module.
- Numbers can be wrong. `CS3230\Staging\A11.pdf` is the model answer to Assignment 6.
- `Untitled`, `new 1`, `Doc1`, `text` and similar names say nothing. Open the file.
