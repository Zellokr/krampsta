//! Earlier turns' tool traffic as it goes back to the model.
//!
//! A turn's calls and results live in its assistant message ([`Message::tool_calls`],
//! [`Message::tool_results`]); [`turn`] puts them back between its text, in the order they came.
//! Sending them again lets the model build on what it already read instead of reading it all
//! again; how much of each goes back depends on the turn's age ([`ages`]): recent turns keep up
//! to [`RECENT_OUTPUT_MAX`] bytes of each result, older ones a line or so ([`OLD_OUTPUT_MAX`]),
//! which says what was looked at and that it can be looked at again, and the oldest only their
//! text.
//!
//! Ages move in blocks of [`TURN_BLOCK`] turns, not one turn at a time, for the providers' prompt
//! caches: a cache only serves a request whose start matches an earlier one's byte for byte, so
//! shortening the turn that just got old would make every request pay again for everything
//! after it. Within a block, earlier turns go as they went before; only the turn that just
//! ended is shortened once (its results went whole while it ran). A recent turn spends at most
//! [`RECENT_TURN_MAX`] on results, so one busy turn can't push the conversation out of
//! [`HISTORY_BUDGET`], past which the engines drop whole turns.
//!
//! A [`MessageRole::Summary`] stands for everything before it ([`start`]): the host writes one
//! when the conversation nears the budget (`compact.rs`), and the engines send it, as
//! instructions headed by [`SUMMARY_HEADER`], instead of the messages it covers.

use std::borrow::Cow;

use krampsta_core::{Message, MessageRole, Part, ToolCall};

/// Soft byte budget for what one request sends, not a tokenizer or a model context limit.
pub const HISTORY_BUDGET: usize = 128 * 1024;

/// Heads a summary as the engines send it.
pub const SUMMARY_HEADER: &str = "Summary of the conversation so far (the messages it sums up aren't shown to you; \
the user still sees them):";

/// A user message's images, each with the label that goes before it when there are several
/// ("Image #1"), so a "#2" in the text points at one of them. A single image goes unlabelled.
pub fn numbered(images: &[std::sync::Arc<str>]) -> impl Iterator<Item = (Option<String>, &str)> {
    let label = images.len() > 1;
    images.iter().enumerate().map(move |(i, png)| (label.then(|| format!("Image #{}", i + 1)), png.as_ref()))
}

/// Turns grow old together, this many at a time: between blocks, the earlier turns go back
/// unchanged and the providers' caches keep serving them.
pub const TURN_BLOCK: usize = 4;
/// Blocks before the recent turns whose calls still go back, shortened.
pub const OLD_BLOCKS: usize = 2;

/// Turns before the current one whose results go back nearly whole.
pub const RECENT_TURNS: usize = 2;
/// The most of one result a recent turn sends again.
pub const RECENT_OUTPUT_MAX: usize = 8 * 1024;
/// The most of all its results a recent turn sends again; the calls past it go as old ones.
pub const RECENT_TURN_MAX: usize = 32 * 1024;
/// Turns before the current one that send their calls at all; older ones send only their text.
pub const FORGET_AFTER: usize = 8;
/// The most of one result an older turn sends again.
pub const OLD_OUTPUT_MAX: usize = 400;
/// An older turn's arguments past this (an `edit_file`'s text, say) go as a note instead.
pub const OLD_ARGUMENTS_MAX: usize = 1024;

/// One call of an earlier turn and what it returned, both shortened for its age.
#[derive(Debug, PartialEq, Eq)]
pub struct Replayed<'a> {
    pub call: &'a ToolCall,
    /// Always JSON, as providers require.
    pub arguments: Cow<'a, str>,
    pub output: Cow<'a, str>,
    pub is_error: bool,
}

/// Where the conversation the model is sent starts: the last summary, which stands for what
/// came before it, or the first message. System messages before it still go.
pub fn start(history: &[Message]) -> usize {
    history.iter().rposition(|m| m.role == MessageRole::Summary).unwrap_or(0)
}

/// About how many bytes `history` takes as the engines send it (from [`start`], earlier calls
/// shortened by age), before their JSON framing.
pub fn estimated_bytes(history: &[Message]) -> usize {
    estimated_pieces(history).map(|(_, bytes)| bytes).sum()
}

/// What [`estimated_bytes`] counts, piece by piece: each message that goes, then each call of
/// its that goes back, as it goes back (shortened when old), with its size in bytes.
pub fn estimated_pieces(history: &[Message]) -> impl Iterator<Item = (Piece<'_>, usize)> {
    let from = start(history);
    history
        .iter()
        .zip(ages(history))
        .enumerate()
        .filter(move |(index, (m, _))| *index >= from || m.role == MessageRole::System)
        .flat_map(|(_, (m, age))| {
            let replayed = (m.role == MessageRole::Assistant).then(|| calls(m, age)).into_iter().flatten();
            let calls = replayed.map(|r| {
                let bytes = 96 + r.call.name.len() + r.arguments.len() + r.output.len();
                (Piece::Call(r.call), bytes)
            });
            std::iter::once((Piece::Message(m), 48 + m.content.len())).chain(calls)
        })
}

/// A piece of the conversation as it is sent ([`estimated_pieces`]).
#[derive(Clone, Copy, Debug)]
pub enum Piece<'a> {
    /// A message's own text.
    Message(&'a Message),
    /// A call and what it returned.
    Call(&'a ToolCall),
}

/// How old each message of `history` is, as [`calls`] reads it: 0 for the current prompt and
/// what follows it, then, in blocks of [`TURN_BLOCK`] turns counted from [`start`], recent (at most
/// [`RECENT_TURNS`]), old (past it: shortened), or forgotten (past [`FORGET_AFTER`]: text only).
/// The earlier turns are recent until [`TURN_BLOCK`] of them have ended; then they all turn old at
/// once, and [`OLD_BLOCKS`] blocks later forgotten.
pub fn ages(history: &[Message]) -> Vec<usize> {
    ages_after(history, 0)
}

/// [`ages`] as the next prompt will find them: once one more message of the user's follows
/// `history`.
pub fn next_ages(history: &[Message]) -> Vec<usize> {
    ages_after(history, 1)
}

/// [`ages`], with `prompts` more turns after `history`.
fn ages_after(history: &[Message], prompts: usize) -> Vec<usize> {
    const RECENT: usize = 1;
    const OLD: usize = RECENT_TURNS + 1;
    const FORGOTTEN: usize = FORGET_AFTER + 1;
    let from = start(history);
    let users = history[from..].iter().filter(|m| m.role == MessageRole::User).count() + prompts;
    // The turns before the current one that have grown old, a whole block at a time.
    let ended = users.saturating_sub(1);
    let recent_from = ended / TURN_BLOCK * TURN_BLOCK;
    let old_from = recent_from.saturating_sub(OLD_BLOCKS * TURN_BLOCK);
    let mut turn = 0;
    let mut seen_user = false;
    history
        .iter()
        .enumerate()
        .map(|(index, message)| {
            if index < from {
                return FORGOTTEN;
            }
            if message.role == MessageRole::User {
                turn += usize::from(seen_user);
                seen_user = true;
            }
            match turn {
                t if t + 1 >= users => 0,
                t if t >= recent_from => RECENT,
                t if t >= old_from => OLD,
                _ => FORGOTTEN,
            }
        })
        .collect()
}

/// The calls `message` made that finished, in order, with what each returned. A call with no
/// result (its run was stopped) is left out: providers expect every call they see answered.
pub fn calls(message: &Message, age: usize) -> impl Iterator<Item = Replayed<'_>> {
    let calls = if age > FORGET_AFTER { &[][..] } else { &message.tool_calls[..] };
    let mut recent_left = if age <= RECENT_TURNS { RECENT_TURN_MAX } else { 0 };
    calls.iter().filter_map(move |call| {
        let result = message.result_for(call)?;
        let size = result.output.len().min(RECENT_OUTPUT_MAX);
        let (arguments, output) = if size <= recent_left {
            recent_left -= size;
            (Cow::Borrowed(call.arguments.as_str()), shorten(&result.output, RECENT_OUTPUT_MAX))
        } else {
            (shorten_arguments(&call.arguments), shorten(&result.output, OLD_OUTPUT_MAX))
        };
        Some(Replayed { call, arguments, output, is_error: result.is_error })
    })
}

/// One step of an earlier turn as it goes back: what the model wrote, or a call it made.
#[derive(Debug, PartialEq, Eq)]
pub enum Step<'a> {
    Text(Cow<'a, str>),
    Call(Replayed<'a>),
}

/// An earlier assistant turn in the order it happened: its text cut where each call came
/// ([`Message::parts`]), with the calls that go back ([`calls`]) between. Text with no call left
/// between it (calls too old, or stopped) goes as one; blank text not at all. A message that
/// doesn't know where its calls came sends them first, as it shows them.
pub fn turn(message: &Message, age: usize) -> Vec<Step<'_>> {
    let mut replayed = calls(message, age).peekable();
    let mut steps: Vec<Step<'_>> = Vec::new();
    for part in message.parts(message.content.len()) {
        match part {
            Part::Text(text) => match steps.last_mut() {
                Some(Step::Text(before)) => before.to_mut().push_str(text),
                _ => steps.push(Step::Text(Cow::Borrowed(text))),
            },
            Part::Calls(group) => {
                for call in group {
                    if let Some(r) = replayed.next_if(|r| r.call.id == call.id) {
                        steps.push(Step::Call(r));
                    }
                }
            }
        }
    }
    steps
}

/// Whether an earlier assistant message, `age` turns back, has anything to send again.
pub fn has_content(message: &Message, age: usize) -> bool {
    !message.content.is_empty()
        || (age <= FORGET_AFTER && message.tool_calls.iter().any(|call| message.result_for(call).is_some()))
}

/// `text` up to about `max` bytes, cut at a line where one is near, with a note saying how much
/// was left out.
fn shorten(text: &str, max: usize) -> Cow<'_, str> {
    if text.len() <= max {
        return Cow::Borrowed(text);
    }
    let mut cut = max;
    while !text.is_char_boundary(cut) {
        cut -= 1;
    }
    let head = &text[..cut];
    let head = match head.rfind('\n') {
        Some(line) if line >= cut / 2 => &head[..line],
        _ => head,
    };
    let left_out = text.len() - head.len();
    Cow::Owned(format!(
        "{head}\n[{left_out} more bytes from an earlier turn left out; run the tool again if you need them]"
    ))
}

fn shorten_arguments(arguments: &str) -> Cow<'_, str> {
    if arguments.len() <= OLD_ARGUMENTS_MAX {
        return Cow::Borrowed(arguments);
    }
    let note = format!("{} bytes of arguments from an earlier turn left out", arguments.len());
    Cow::Owned(serde_json::json!({ "left_out": note }).to_string())
}

#[cfg(test)]
mod tests {
    use krampsta_core::{MessageId, RunId, ToolCallId, ToolResult};

    use super::*;

    fn answered(id: u64, calls: &[(&str, &str, Option<&str>)]) -> Message {
        let mut message = Message::assistant(MessageId(id), RunId(id));
        for (call, arguments, output) in calls {
            let call_id = ToolCallId((*call).into());
            message.tool_calls.push(ToolCall {
                id: call_id.clone(),
                name: "read_file".into(),
                arguments: (*arguments).into(),
            });
            if let Some(output) = output {
                message.tool_results.push(ToolResult {
                    call_id,
                    output: (*output).into(),
                    is_error: false,
                    image: None,
                });
            }
        }
        message
    }

    #[test]
    fn ages_count_the_user_turns_that_came_after() {
        let history = [
            Message::user(MessageId(1), "a"),
            answered(2, &[]),
            Message::user(MessageId(3), "b"),
            answered(4, &[]),
            Message::user(MessageId(5), "now"),
        ];
        assert_eq!(ages(&history), [1, 1, 1, 1, 0], "the first block: all recent");
        assert_eq!(next_ages(&history[..4]), ages(&history)[..4], "what the next prompt will find");
    }

    /// What each earlier turn of a conversation with `turns` prompts sends again.
    fn sent(turns: u64) -> Vec<Vec<String>> {
        let mut history = Vec::new();
        for t in 0..turns {
            history.push(Message::user(MessageId(t * 2), format!("ask {t}")));
            if t + 1 < turns {
                history.push(answered(t * 2 + 1, &[("a", "{}", Some(&"x".repeat(2000)))]));
            }
        }
        let ages = ages(&history);
        history
            .iter()
            .zip(ages)
            .filter(|(m, _)| m.role == MessageRole::Assistant)
            .map(|(m, age)| turn(m, age).iter().map(|s| format!("{s:?}")).collect())
            .collect()
    }

    #[test]
    fn earlier_turns_go_back_unchanged_until_a_block_of_them_grows_old() {
        // Within a block, each prompt resends the turns before it as they went (the cache keeps
        // serving them); only the block's end shortens them, all at once.
        let mut rewrites = Vec::new();
        for turns in 2..=24 {
            let (before, now) = (sent(turns - 1), sent(turns));
            let kept = before.iter().zip(&now).take_while(|(a, b)| a == b).count();
            if kept < before.len() {
                rewrites.push(turns - 1);
            }
        }
        assert_eq!(rewrites, [4, 8, 12, 16, 20], "once every {TURN_BLOCK} turns");
        let last = sent(24);
        assert!(last[0].iter().all(|s| !s.contains("Call")), "the oldest go as text only");
        assert!(last[last.len() - 1][0].contains(&"x".repeat(2000)), "the last ended turn goes whole");
    }

    #[test]
    fn unanswered_calls_are_left_out_and_order_is_kept() {
        let message = answered(1, &[("a", "{}", Some("one")), ("b", "{}", None), ("c", "{}", Some("three"))]);
        let replayed: Vec<_> = calls(&message, 1).map(|r| (r.call.id.0.as_str(), r.output)).collect();
        assert_eq!(replayed, [("a", Cow::Borrowed("one")), ("c", Cow::Borrowed("three"))]);
        assert!(has_content(&message, 1));
        assert!(!has_content(&answered(2, &[("x", "{}", None)]), 1));
        assert!(!has_content(&message, FORGET_AFTER + 1), "too old: only text, and it has none");
    }

    /// "Reading.", call a, "Stopped one.", call b (never answered), "Done.".
    fn written_between_calls() -> Message {
        let mut message = answered(1, &[("a", "{}", Some("one")), ("b", "{}", None)]);
        message.content = "Reading.Stopped one.Done.".into();
        message.tool_text_at = vec![8, 20];
        message
    }

    fn shape<'a>(steps: &'a [Step<'a>]) -> Vec<&'a str> {
        steps
            .iter()
            .map(|s| match s {
                Step::Text(text) => text.as_ref(),
                Step::Call(r) => r.call.id.0.as_str(),
            })
            .collect()
    }

    #[test]
    fn a_turn_goes_back_in_the_order_it_happened() {
        let message = written_between_calls();
        // b was never answered, so the text on either side of it goes as one.
        assert_eq!(shape(&turn(&message, 1)), ["Reading.", "a", "Stopped one.Done."]);
        // Too old to send calls: only its text, whole.
        assert_eq!(shape(&turn(&message, FORGET_AFTER + 1)), ["Reading.Stopped one.Done."]);
    }

    #[test]
    fn a_turn_saved_without_places_sends_its_calls_first() {
        let mut message = written_between_calls();
        message.tool_text_at.clear();
        assert_eq!(shape(&turn(&message, 1)), ["a", "Reading.Stopped one.Done."]);
    }

    #[test]
    fn recent_turns_keep_more_than_old_ones() {
        let long = "line\n".repeat(4 * 1024);
        let big_arguments = format!("{{\"text\":\"{}\"}}", "x".repeat(4 * 1024));
        let message = answered(1, &[("a", &big_arguments, Some(&long))]);

        let recent = calls(&message, RECENT_TURNS).next().unwrap();
        assert_eq!(recent.arguments, big_arguments);
        assert!(recent.output.len() < RECENT_OUTPUT_MAX + 128 && recent.output.len() > RECENT_OUTPUT_MAX / 2);
        assert!(recent.output.ends_with("run the tool again if you need them]"));
        assert!(recent.output.starts_with("line\nline\n"));

        let old = calls(&message, RECENT_TURNS + 1).next().unwrap();
        assert!(old.output.len() < OLD_OUTPUT_MAX + 128, "{}", old.output.len());
        let note: serde_json::Value = serde_json::from_str(&old.arguments).unwrap();
        assert!(note["left_out"].as_str().unwrap().starts_with(&big_arguments.len().to_string()));
    }

    #[test]
    fn a_busy_recent_turn_sends_its_first_results_whole_and_the_rest_short() {
        let output = "y".repeat(RECENT_OUTPUT_MAX);
        let many: Vec<_> = (0..10).map(|n| (format!("c{n}"), output.clone())).collect();
        let spec: Vec<_> = many.iter().map(|(id, out)| (id.as_str(), "{}", Some(out.as_str()))).collect();
        let message = answered(1, &spec);
        let sizes: Vec<usize> = calls(&message, 1).map(|r| r.output.len()).collect();
        assert_eq!(sizes[..4], [RECENT_OUTPUT_MAX; 4]);
        assert!(sizes[4..].iter().all(|&size| size < OLD_OUTPUT_MAX + 128), "{sizes:?}");
        assert!(sizes.iter().sum::<usize>() < RECENT_TURN_MAX + 6 * (OLD_OUTPUT_MAX + 128));
    }

    #[test]
    fn a_summary_hides_what_came_before_it_from_the_estimate() {
        let mut history = vec![
            Message::new(MessageId(1), MessageRole::System, "rules"),
            Message::user(MessageId(2), "x".repeat(10_000)),
            Message::new(MessageId(3), MessageRole::Summary, "short"),
            Message::user(MessageId(4), "now"),
        ];
        assert_eq!(start(&history), 2);
        let summed = estimated_bytes(&history);
        assert!(summed < 300, "{summed}");
        history.remove(2);
        assert_eq!(start(&history), 0);
        assert!(estimated_bytes(&history) > 10_000);
    }

    #[test]
    fn short_text_is_borrowed_and_cuts_respect_characters() {
        assert!(matches!(shorten("short", 10), Cow::Borrowed("short")));
        let text = "ñ".repeat(100);
        let cut = shorten(&text, 51);
        assert!(cut.starts_with(&"ñ".repeat(25)));
        assert!(cut.contains("[150 more bytes"));
    }
}
