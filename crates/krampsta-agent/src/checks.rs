//! The report of `run_checks`, the tool that checks a project step by step (format, lint,
//! tests…): written by the tool ([`Report::render`]) as the text the model reads, and read back
//! by the app ([`Report::parse`]) to show each step as a row. One format, so the two can't drift.
//!
//! ```text
//! Checks: 1 passed, 1 failed, 1 skipped (8.5 s)
//! Plan: full, from .krampsta/checks.json
//! ✓ fmt: passed in 0.4 s, no output: `cargo fmt --all -- --check`
//! ✗ clippy: failed in 8.1 s (exit code 101): `cargo clippy -- -D warnings`
//!     error: unused variable: `x`
//!       --> src/main.rs:3:9
//! – test: skipped: `cargo test`
//! ```

use std::fmt::Write as _;

pub const TOOL: &str = "run_checks";

/// How one step ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Passed,
    /// Why, in a few words (`exit code 101`, `timed out after 600 s`).
    Failed(String),
    /// An earlier step failed (or the run was stopped) before it ran.
    Skipped,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    pub name: String,
    pub command: String,
    pub status: Status,
    /// How long it ran, in milliseconds; 0 when skipped.
    pub millis: u64,
    /// The lines of its output that say what is wrong (errors, warnings, their places, failed
    /// tests), or its last lines when none look like that. Empty when it passed cleanly.
    pub diagnostics: Vec<String>,
    /// The id `command_output` reads its whole output by; none when it didn't run or printed nothing.
    pub output: Option<u32>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Report {
    /// Where the steps came from, in words (`full, from .krampsta/checks.json`); empty when unsaid.
    pub plan: String,
    pub steps: Vec<Step>,
}

const PASSED: char = '✓';
const FAILED: char = '✗';
const SKIPPED: char = '–';
const DIAGNOSTIC_INDENT: &str = "    ";
const PLAN: &str = "Plan: ";
/// After how a step ended: the id of its kept output.
const OUTPUT: &str = ", output ";
/// After how a step that ran ended, when it printed nothing (so none was kept).
const NO_OUTPUT: &str = ", no output";

/// `1234` ms as `1.2 s`, under a minute; `2 min 5 s` past it.
pub fn duration(millis: u64) -> String {
    if millis < 60_000 {
        format!("{:.1} s", millis as f64 / 1000.0)
    } else {
        format!("{} min {} s", millis / 60_000, millis % 60_000 / 1000)
    }
}

impl Report {
    pub fn count(&self, status: fn(&Status) -> bool) -> usize {
        self.steps.iter().filter(|s| status(&s.status)).count()
    }

    pub fn passed(&self) -> bool {
        self.steps.iter().all(|s| s.status == Status::Passed)
    }

    pub fn millis(&self) -> u64 {
        self.steps.iter().map(|s| s.millis).sum()
    }

    /// The text the model reads (and the app parses back).
    pub fn render(&self) -> String {
        let mut out = format!(
            "Checks: {} passed, {} failed, {} skipped ({})",
            self.count(|s| *s == Status::Passed),
            self.count(|s| matches!(s, Status::Failed(_))),
            self.count(|s| *s == Status::Skipped),
            duration(self.millis()),
        );
        if !self.plan.is_empty() {
            let _ = write!(out, "\n{PLAN}{}", self.plan);
        }
        for step in &self.steps {
            let (mark, how) = match &step.status {
                Status::Passed => (PASSED, format!("passed in {}", duration(step.millis))),
                Status::Failed(why) => (FAILED, format!("failed in {} ({why})", duration(step.millis))),
                Status::Skipped => (SKIPPED, "skipped".to_owned()),
            };
            // A step that ran says it printed nothing, so a missing id isn't read as a lost one.
            let how = match step.output {
                Some(id) => format!("{how}{OUTPUT}{id}"),
                None if step.status == Status::Skipped => how,
                None => format!("{how}{NO_OUTPUT}"),
            };
            // A name never holds ": " (the tool makes sure), so the line splits back cleanly.
            let _ = write!(out, "\n{mark} {}: {how}: `{}`", step.name, step.command);
            for line in &step.diagnostics {
                let _ = write!(out, "\n{DIAGNOSTIC_INDENT}{line}");
            }
        }
        out
    }

    /// A report [`render`](Self::render) wrote; `None` for any other text (a failure before the
    /// steps ran, say).
    pub fn parse(text: &str) -> Option<Report> {
        // A note may come first (the copy it ran in).
        let mut lines = text.lines().skip_while(|l| !l.starts_with("Checks: "));
        lines.next()?;
        let mut lines = lines.peekable();
        let plan = lines.next_if(|l| l.starts_with(PLAN)).map_or_else(String::new, |l| l[PLAN.len()..].to_owned());
        let mut steps: Vec<Step> = Vec::new();
        for line in lines {
            if let Some(diagnostic) = line.strip_prefix(DIAGNOSTIC_INDENT) {
                steps.last_mut()?.diagnostics.push(diagnostic.to_owned());
                continue;
            }
            // Text after the report (a note about the kept output) ends it.
            let Some(step) = parse_step(line) else { break };
            steps.push(step);
        }
        (!steps.is_empty()).then_some(Report { plan, steps })
    }
}

fn parse_step(line: &str) -> Option<Step> {
    let mut chars = line.chars();
    let mark = chars.next()?;
    let rest = chars.as_str().strip_prefix(' ')?;
    let (name, rest) = rest.split_once(": ")?;
    let (how, command) = rest.rsplit_once(": `")?;
    let command = command.strip_suffix('`')?;
    let (how, output) = match (how.strip_suffix(NO_OUTPUT), how.rsplit_once(OUTPUT)) {
        (Some(how), _) => (how, None),
        (None, Some((how, id))) => (how, Some(id.parse().ok()?)),
        (None, None) => (how, None),
    };
    let after = |prefix: &str| how.strip_prefix(prefix);
    let (status, millis) = match mark {
        PASSED => (Status::Passed, parse_duration(after("passed in ")?)?),
        FAILED => {
            let (took, why) = after("failed in ")?.split_once(" (")?;
            (Status::Failed(why.strip_suffix(')')?.to_owned()), parse_duration(took)?)
        }
        SKIPPED if how == "skipped" => (Status::Skipped, 0),
        _ => return None,
    };
    Some(Step { name: name.to_owned(), command: command.to_owned(), status, millis, diagnostics: Vec::new(), output })
}

/// What [`duration`] wrote, back to milliseconds (to its precision).
fn parse_duration(text: &str) -> Option<u64> {
    if let Some((minutes, seconds)) = text.split_once(" min ") {
        let seconds: u64 = seconds.strip_suffix(" s")?.parse().ok()?;
        return Some(minutes.parse::<u64>().ok()? * 60_000 + seconds * 1000);
    }
    let seconds: f64 = text.strip_suffix(" s")?.parse().ok()?;
    Some((seconds * 1000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Report {
        Report {
            plan: "full, from .krampsta/checks.json".into(),
            steps: vec![
                Step {
                    name: "fmt".into(),
                    command: "cargo fmt --all -- --check".into(),
                    status: Status::Passed,
                    millis: 400,
                    diagnostics: Vec::new(),
                    output: Some(3),
                },
                Step {
                    name: "clippy".into(),
                    command: "cargo clippy -- -D warnings: all".into(),
                    status: Status::Failed("exit code 101".into()),
                    millis: 125_000,
                    diagnostics: vec!["error: unused variable: `x`".into(), "  --> src/main.rs:3:9".into()],
                    output: Some(4),
                },
                Step {
                    name: "test".into(),
                    command: "cargo test".into(),
                    status: Status::Skipped,
                    millis: 0,
                    diagnostics: Vec::new(),
                    output: None,
                },
            ],
        }
    }

    #[test]
    fn a_report_reads_back_as_it_was_written() {
        let report = sample();
        let text = report.render();
        assert!(text.starts_with("Checks: 1 passed, 1 failed, 1 skipped (2 min 5 s)"), "{text}");
        assert!(text.contains(
            "\n✗ clippy: failed in 2 min 5 s (exit code 101), output 4: `cargo clippy -- -D warnings: all`\n"
        ));
        assert_eq!(Report::parse(&text), Some(report));
        let copy = format!("Running on a temporary copy with 2 pending file(s), not the project on disk.\n{text}");
        assert_eq!(Report::parse(&copy), Some(sample()), "a note before the report");
        let unsaid = Report { plan: String::new(), ..sample() };
        assert_eq!(Report::parse(&unsaid.render()), Some(unsaid));
        assert!(!sample().passed());
    }

    #[test]
    fn a_step_that_ran_and_printed_nothing_says_so() {
        let mut report = sample();
        report.steps[0].output = None;
        let text = report.render();
        assert!(text.contains("\n✓ fmt: passed in 0.4 s, no output: `cargo fmt --all -- --check`"), "{text}");
        assert!(text.contains("\n– test: skipped: `cargo test`"), "a skipped step didn't run: {text}");
        assert_eq!(Report::parse(&text), Some(report));
    }

    #[test]
    fn other_text_is_no_report_and_a_note_after_one_ends_it() {
        assert_eq!(Report::parse("there is no Cargo.toml"), None);
        assert_eq!(Report::parse("Checks: 0 passed"), None);
        let text = format!("{}\n\n(The whole output of clippy is kept: command_output id 3.)", sample().render());
        assert_eq!(Report::parse(&text), Some(sample()));
    }

    #[test]
    fn durations_read_as_people_say_them() {
        assert_eq!(duration(400), "0.4 s");
        assert_eq!(duration(59_940), "59.9 s");
        assert_eq!(duration(61_000), "1 min 1 s");
    }
}
