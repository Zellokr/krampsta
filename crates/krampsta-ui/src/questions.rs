//! Questions the agent asks the person (`ask_user`): the queue (several runs may ask at once,
//! one dialog at a time) and the dialog that answers the first, with its options and a field
//! for an answer of their own.

use std::collections::VecDeque;

use krampsta_agent::ask::Reply;
use krampsta_core::{RunId, Session, SessionId, ToolCallId};
use rune::{El, TextEdit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, Dialog, Kit, TextInput};

use crate::keys;
use crate::state::KrampstaApp;

/// A question that waits, and where its reply goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Questioning {
    pub run: RunId,
    pub call: ToolCallId,
    pub question: String,
    pub options: Vec<String>,
}

/// The questions waiting, the first in the dialog, and the answer being written to it.
#[derive(Debug)]
pub struct Questions {
    pub waiting: VecDeque<Questioning>,
    pub draft: TextEdit,
}

impl Default for Questions {
    fn default() -> Self {
        Questions { waiting: VecDeque::new(), draft: TextEdit::new("") }
    }
}

impl KrampstaApp {
    /// `pump`: `session`'s run asks the person something.
    pub(crate) fn question_from(&mut self, session: SessionId, q: Questioning) {
        self.questions.waiting.push_back(q);
        self.needs_attention(session);
    }

    /// Replies to the question the dialog shows, and moves on to the next one waiting.
    pub fn reply(&mut self, reply: Reply) {
        if let Some(q) = self.questions.waiting.pop_front() {
            self.questions.draft = TextEdit::new("");
            // False when the run already ended: nothing waits, nothing to do.
            match self.remote_of_run(q.run) {
                Some(session) => {
                    self.remote_act(session, krampsta_agent::RemoteAct::Reply { run: q.run, call: q.call, reply });
                }
                None => {
                    self.agent.reply(q.run, &q.call, reply);
                }
            }
        }
    }

    /// Replies with what the person wrote, if anything.
    pub fn reply_written(&mut self) {
        let answer = self.questions.draft.text.trim().to_owned();
        if !answer.is_empty() {
            self.reply(Reply::Answer(answer));
        }
    }

    /// A run ended (or was stopped): its questions no longer wait.
    pub(crate) fn forget_questions(&mut self, run: RunId) {
        if self.questions.waiting.front().is_some_and(|q| q.run == run) {
            self.questions.draft = TextEdit::new("");
        }
        self.questions.waiting.retain(|q| q.run != run);
    }

    /// Whether `x`'s run waits for the person to answer a question.
    pub fn questioned_in(&self, x: &Session) -> bool {
        x.active_run().is_some_and(|run| self.questions.waiting.iter().any(|q| q.run == run))
    }
}

/// The dialog for the first question waiting, if any. Closing it skips the question.
pub fn dialog(s: &KrampstaApp, k: &Kit, layer: &mut Vec<El>) {
    // One dialog at a time: a permission asked first goes first (in "Agents", answered on its card).
    let Some(q) = s.questions.waiting.front().filter(|_| s.approvals.is_empty() || s.agents_shown()) else { return };
    let more = match s.questions.waiting.len() {
        1 => None,
        n => Some(format!("{} more waiting", n - 1)),
    };
    let mut body = col().w_full().gap(14.0).px(16.0).pb(18.0).child(
        text(q.question.clone())
            .key(keys::QUESTION_TEXT)
            .font(k.ty.ui)
            .color(k.c.text_base)
            .wrap()
            .selectable(true)
            .selection_color(k.selection()),
    );
    if !q.options.is_empty() {
        let options = q.options.iter().enumerate().map(|(i, option)| {
            let answer = option.clone();
            Button::new(option.clone())
                .variant(if i == 0 { ButtonVariant::Contrast } else { ButtonVariant::Outline })
                .control_size(ControlSize::Regular)
                .on_press(move |s: &mut KrampstaApp| s.reply(Reply::Answer(answer.clone())))
                .build(k)
                .key(keys::question_option(i))
        });
        body = body.child(col().w_full().gap(6.0).children(options));
    }
    let field = TextInput::new(&s.questions.draft)
        .placeholder(if q.options.is_empty() { "Your answer…" } else { "Or write your own answer…" })
        .label("Your answer")
        .width(None)
        .on_edit(|s: &mut KrampstaApp| &mut s.questions.draft)
        .on_submit(|s: &mut KrampstaApp, _: &mut Tx| s.reply_written())
        .build(k)
        .key(keys::QUESTION_FIELD);
    body = body.child(field);
    let mut actions = row().w_full().gap(8.0).items_center();
    if let Some(more) = more {
        actions = actions.child(text(more).font(k.ty.small).color(k.c.text_muted));
    }
    actions = actions
        .child(el().grow(1.0))
        .child(
            Button::new("Skip")
                .variant(ButtonVariant::Neutral)
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut KrampstaApp| s.reply(Reply::Skipped))
                .build(k)
                .key(keys::QUESTION_SKIP),
        )
        .child(
            Button::new("Send")
                .variant(ButtonVariant::Outline)
                .control_size(ControlSize::Regular)
                .on_press(|s: &mut KrampstaApp| s.reply_written())
                .build(k)
                .key(keys::QUESTION_SEND),
        );
    Dialog::new(keys::QUESTION, "The agent asks")
        .open(true)
        .fit()
        .width(520.0)
        .child(body.child(actions))
        .on_close(|s: &mut KrampstaApp| s.reply(Reply::Skipped))
        .build(k, layer);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use krampsta_agent::{
        Access, AgentEngine, AgentError, BoxFuture, Call, EngineCatalog, MockCatalog, Provider, RunContext, RunRequest,
        Selection, ToolOutput, ToolSpec, Toolbox,
    };
    use krampsta_core::{AgentStatus, ToolCall};

    use super::*;

    /// Asks which language to use, then writes back what came of it.
    struct AsksUser;

    impl AgentEngine for AsksUser {
        fn name(&self) -> &str {
            "asks-user"
        }
        fn run(self: Arc<Self>, _: RunRequest, ctx: RunContext) -> BoxFuture<'static, Result<(), AgentError>> {
            Box::pin(async move {
                let arguments = serde_json::json!({"question": "Which language?", "options": ["Rust", "Go"]});
                let call = ToolCall {
                    id: ToolCallId("q".into()),
                    name: krampsta_agent::ask::TOOL.into(),
                    arguments: arguments.to_string(),
                };
                let result = ctx.run_tool(call).await?;
                ctx.text(result.output);
                Ok(())
            })
        }
    }

    struct Catalog;

    impl EngineCatalog for Catalog {
        fn providers(&self) -> Vec<Provider> {
            MockCatalog::default().providers()
        }
        fn initial(&self) -> Selection {
            MockCatalog::default().initial()
        }
        fn engine(&self, _: &str, _: &str) -> Result<Arc<dyn AgentEngine>, AgentError> {
            Ok(Arc::new(AsksUser))
        }
        fn models(&self, p: &str) -> BoxFuture<'static, Result<Vec<String>, AgentError>> {
            MockCatalog::default().models(p)
        }
    }

    struct NoTools;

    impl Toolbox for NoTools {
        fn specs(&self) -> Arc<[ToolSpec]> {
            Arc::from([])
        }
        fn check(&self, _: &str, _: &str) -> Access {
            Access::Deny("no".into())
        }
        fn run(&self, _: &str, _: &str, _: &Call<'_>) -> Result<ToolOutput, String> {
            Err("no".into())
        }
    }

    fn asked() -> KrampstaApp {
        let mut app = KrampstaApp::new(Arc::new(Catalog)).with_tools(Arc::new(NoTools));
        app.new_session();
        app.set_draft("make a tool");
        app.send().unwrap();
        pump_until(&mut app, |a| !a.questions.waiting.is_empty());
        app
    }

    fn pump_until(app: &mut KrampstaApp, done: impl Fn(&KrampstaApp) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(app) {
            assert!(Instant::now() < deadline, "timed out");
            app.pump();
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn finished_with(app: &mut KrampstaApp) -> String {
        pump_until(app, |a| a.current().is_some_and(|s| s.status == AgentStatus::Completed));
        app.current().and_then(|s| s.messages.last()).map(|m| m.content.clone()).unwrap_or_default()
    }

    #[test]
    fn the_dialog_shows_the_question_and_an_option_answers_it() {
        let mut app = asked();
        let q = app.questions.waiting.front().unwrap();
        assert_eq!((q.question.as_str(), q.options.len()), ("Which language?", 2));
        assert!(app.current().is_some_and(|x| app.questioned_in(x) && app.waits_for_you(x)));
        app.reply(Reply::Answer("Go".into()));
        assert!(app.questions.waiting.is_empty());
        assert_eq!(finished_with(&mut app), "The user answered: Go");
    }

    #[test]
    fn a_written_answer_goes_and_a_blank_one_does_not() {
        let mut app = asked();
        app.questions.draft = TextEdit::new("   ");
        app.reply_written();
        assert_eq!(app.questions.waiting.len(), 1, "nothing to send");
        app.questions.draft = TextEdit::new(" Zig, please ");
        app.reply_written();
        assert!(app.questions.draft.text.is_empty(), "the field empties for the next question");
        assert_eq!(finished_with(&mut app), "The user answered: Zig, please");
    }

    #[test]
    fn stopping_the_run_takes_its_question_away() {
        let mut app = asked();
        app.questions.draft = TextEdit::new("half written");
        app.cancel();
        pump_until(&mut app, |a| a.current().is_some_and(|s| s.status == AgentStatus::Cancelled));
        assert!(app.questions.waiting.is_empty(), "nothing waits for an answer any more");
        assert!(app.questions.draft.text.is_empty());
    }
}
