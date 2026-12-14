//! What the tries say together: one row for each task, label, model and effort, with how many
//! were right and the median of what they took.

use std::fmt::Write as _;

use crate::run::Outcome;

/// The results in `text`, one JSON object a line. `Err`: the line that can't be read, and why.
pub fn read(text: &str) -> Result<Vec<Outcome>, String> {
    text.lines()
        .enumerate()
        .filter(|(_, line)| !line.trim().is_empty())
        .map(|(i, line)| serde_json::from_str(line).map_err(|e| format!("line {}: {e}", i + 1)))
        .collect()
}

/// A Markdown table of `outcomes`, its rows in the order their tries first come.
pub fn table(outcomes: &[Outcome]) -> String {
    let mut groups: Vec<(&Outcome, Vec<&Outcome>)> = Vec::new();
    for o in outcomes {
        match groups.iter_mut().find(|(first, _)| key(first) == key(o)) {
            Some((_, group)) => group.push(o),
            None => groups.push((o, vec![o])),
        }
    }
    let mut out = String::from(
        "| Task | Label | Model | Right | Seconds | Requests | Input | Cached | Output | Largest | Calls | Errors | Reads | Repeated | Summaries |\n\
         |---|---|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|--:|\n",
    );
    for (first, group) in &groups {
        let effort = first.who.effort.as_deref().map_or_else(String::new, |e| format!(" ({e})"));
        let right = group.iter().filter(|o| o.right).count();
        let of = |figure: fn(&Outcome) -> u64| median(group.iter().map(|o| figure(o)).collect());
        // Writing to a `String` can't fail.
        let _ = writeln!(
            out,
            "| {} | {} | {}{effort} | {right}/{} | {} | {} | {} | {} % | {} | {} | {} | {} | {} | {} | {} |",
            first.task,
            first.who.label,
            first.who.model,
            group.len(),
            of(|o| o.seconds),
            of(|o| o.requests as u64),
            of(|o| o.input),
            of(|o| (o.cached * 100).checked_div(o.input).unwrap_or(0)),
            of(|o| o.output),
            of(|o| o.largest_request),
            of(|o| o.metrics.calls() as u64),
            of(|o| o.metrics.tool_errors as u64),
            of(|o| o.metrics.reads as u64),
            of(|o| o.metrics.repeated_reads as u64),
            of(|o| o.metrics.compactions as u64),
        );
    }
    out.push_str(
        "\n| Task | Label | Provider | Model | Tokens | Min | Max | Uncached input | Calls | Commands |\n\
         |---|---|---|---|--:|--:|--:|--:|--:|--:|\n",
    );
    let mut quality = String::new();
    let mut scores = String::new();
    for (first, group) in groups {
        let who = &first.who;
        let effort = who.effort.as_deref().map_or_else(String::new, |e| format!(" ({e})"));
        let calls =
            |name: &str| median(group.iter().map(|o| o.metrics.tools.get(name).copied().unwrap_or(0) as u64).collect());
        let totals: Vec<_> = group.iter().map(|o| o.input.saturating_add(o.output)).collect();
        let min = totals.iter().copied().min().unwrap_or_default();
        let max = totals.iter().copied().max().unwrap_or_default();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {}{effort} | {} | {min} | {max} | {} | {} | {} |",
            first.task,
            who.label,
            who.provider,
            who.model,
            median(totals),
            median(group.iter().map(|o| o.input.saturating_sub(o.cached)).collect()),
            median(group.iter().map(|o| o.metrics.tools.values().map(|n| *n as u64).sum()).collect()),
            calls("run_command"),
        );
        let mut counts = std::collections::BTreeMap::new();
        for (field, correct) in group.iter().flat_map(|o| &o.fields) {
            let (hits, total) = counts.entry(field).or_insert((0usize, 0usize));
            *hits += usize::from(*correct);
            *total += 1;
        }
        if !counts.is_empty() {
            let replies = group.iter().filter(|o| !o.fields.is_empty());
            let n = replies.clone().count();
            let strict = replies.clone().filter(|o| o.right).count();
            let facts = replies.clone().filter(|o| o.fields.values().all(|v| *v)).count();
            let measured = replies.filter_map(|o| o.format_ok);
            let known = measured.clone().count();
            let format =
                if known == 0 { "N/A".to_owned() } else { format!("{}/{known}", measured.filter(|ok| *ok).count()) };
            let _ = writeln!(
                quality,
                "| {} | {} | {} | {}{effort} | {facts}/{n} | {format} | {strict}/{n} |",
                first.task, who.label, who.provider, who.model,
            );
        }
        for (field, (hits, total)) in counts {
            let _ = writeln!(
                scores,
                "| {} | {} | {} | {}{effort} | {field} | {hits}/{total} |",
                first.task, who.label, who.provider, who.model,
            );
        }
    }
    if !scores.is_empty() {
        out.push_str(
            "\n| Task | Label | Provider | Model | All facts | Format | Strict |\n|---|---|---|---|--:|--:|--:|\n",
        );
        out.push_str(&quality);
        out.push_str("\n| Task | Label | Provider | Model | Field | Right |\n|---|---|---|---|---|--:|\n");
        out.push_str(&scores);
    }
    out
}

/// What makes two tries the same thing tried twice.
fn key(o: &Outcome) -> (&str, &str, &str, &str, Option<&str>) {
    (&o.task, &o.who.label, &o.who.provider, &o.who.model, o.who.effort.as_deref())
}

/// The middle one, the lower of two.
fn median(mut figures: Vec<u64>) -> u64 {
    figures.sort_unstable();
    figures.get(figures.len().saturating_sub(1) / 2).copied().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_median_is_one_of_the_figures() {
        assert_eq!(median(vec![]), 0);
        assert_eq!(median(vec![7]), 7);
        assert_eq!(median(vec![9, 1]), 1);
        assert_eq!(median(vec![9, 1, 5]), 5);
    }
}
