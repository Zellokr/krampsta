//! A `run_checks` call that ended with a report, as a card: how many steps passed and how long
//! they took, then each step as a row (its mark, name, command and duration), a failed one with
//! the lines that say what is wrong. The report is read back with `krampsta_agent::checks`, once
//! per result (cached), not on every frame.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use krampsta_agent::checks::{self, Report, Status};
use krampsta_core::{ToolCall, ToolCallId, ToolResult};
use rune::{El, col, el, icon, row, text};
use rune_kit::Kit;

use crate::components::icons;
use crate::keys;

/// Diagnostic lines a failed step shows; the card's output has the rest.
const DIAGNOSTIC_LINES: usize = 12;

/// A result's length, and the report read from it (none: it isn't one).
type Cached = (usize, Option<Rc<Report>>);

thread_local! {
    /// Each call's report, by the length of the output it was read from.
    static REPORTS: RefCell<HashMap<ToolCallId, Cached>> = RefCell::default();
}

/// The report in `result`, if it is one.
pub fn report(call: &ToolCall, result: &ToolResult) -> Option<Rc<Report>> {
    REPORTS.with(|reports| {
        let mut reports = reports.borrow_mut();
        if let Some((len, report)) = reports.get(&call.id)
            && *len == result.output.len()
        {
            return report.clone();
        }
        let report = Report::parse(&result.output).map(Rc::new);
        reports.insert(call.id.clone(), (result.output.len(), report.clone()));
        report
    })
}

/// The card's header and its steps; `header` is the usual one, which folds the output.
pub fn view(call: &ToolCall, report: &Report, header: El, k: &Kit) -> El {
    let passed = report.count(|s| *s == Status::Passed);
    let border = if report.passed() { k.c.border_weak } else { k.c.danger.icon };
    let summary = row()
        .w_full()
        .px(12.0)
        .pb(6.0)
        .gap(8.0)
        .items_center()
        .child(
            text(format!("{passed} of {} passed", report.steps.len()))
                .font(k.ty.small_medium)
                .color(if report.passed() { k.c.text_muted } else { k.c.danger.icon }),
        )
        .child(text(checks::duration(report.millis())).font(k.ty.small).color(k.c.text_faint));
    // Where the steps came from: a plan the project declares, or only what detection guessed.
    let summary = match report.plan.as_str() {
        "" => summary,
        plan => summary.child(
            text(format!("· {plan}"))
                .key(keys::checks_plan(&call.id))
                .font(k.ty.small)
                .color(k.c.text_faint)
                .truncate()
                .shrink()
                .min_w(0.0),
        ),
    };
    let steps = col()
        .key(keys::checks(&call.id))
        .w_full()
        .gap(6.0)
        .px(12.0)
        .pb(12.0)
        .children(report.steps.iter().enumerate().map(|(i, step)| step_row(call, i, step, k)));
    col().w_full().radius(k.radius.md).fill(k.c.layer_01).border(1.0, border).child(header).child(summary).child(steps)
}

fn step_row(call: &ToolCall, index: usize, step: &checks::Step, k: &Kit) -> El {
    let (mark, ink) = match &step.status {
        Status::Passed => (icon(&icons::CIRCLE_CHECK, 14.0).color(k.c.icon_muted), k.c.text_base),
        Status::Failed(_) => (icon(&icons::CIRCLE_X, 14.0).color(k.c.danger.icon), k.c.text_base),
        Status::Skipped => (icon(&icons::DASH, 14.0).color(k.c.icon_weaker), k.c.text_faint),
    };
    let when = match &step.status {
        Status::Passed => checks::duration(step.millis),
        Status::Failed(why) => format!("{why} · {}", checks::duration(step.millis)),
        Status::Skipped => "skipped".to_owned(),
    };
    let line = row()
        .w_full()
        .gap(8.0)
        .items_center()
        .child(mark)
        .child(text(step.name.clone()).font(k.ty.ui_medium).color(ink))
        .child(text(step.command.clone()).font(k.ty.mono).color(k.c.text_faint).truncate().shrink().min_w(0.0))
        .child(el().grow(1.0))
        .child(text(when).font(k.ty.small).color(k.c.text_muted));
    let mut block = col().key(keys::check_step(&call.id, index)).w_full().gap(4.0).child(line);
    if !step.diagnostics.is_empty() {
        let shown = step.diagnostics.len().min(DIAGNOSTIC_LINES);
        let mut lines = step.diagnostics[..shown].join("\n");
        if step.diagnostics.len() > shown {
            lines.push_str(&format!("\n… {} more", step.diagnostics.len() - shown));
        }
        let color = if matches!(step.status, Status::Failed(_)) { k.c.danger.icon } else { k.c.warning.icon };
        let pane = col()
            .grow(1.0)
            .min_w(0.0)
            .px(10.0)
            .py(6.0)
            .radius(k.radius.sm)
            .fill(k.c.layer_02)
            .child(text(lines).font(k.ty.mono).color(color).wrap_anywhere().selectable(true));
        // Under the step's name, past its mark.
        block = block.child(row().w_full().child(el().w(22.0)).child(pane));
    }
    block
}
