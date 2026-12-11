//! An `ask_user` call in the transcript: the question the agent asked, the options it gave and
//! the person's answer, drawn from the call and its result (so saved history shows the same).

use krampsta_agent::ask::{Question, Reply};
use krampsta_core::{ToolCall, ToolResult};
use rune::{El, col, el, icon, row, text};
use rune_kit::{Kit, Spinner};

use crate::components::icons;
use crate::keys;
use crate::theme;

pub fn view(call: &ToolCall, question: &Question, result: Option<&ToolResult>, k: &Kit) -> El {
    let (status, answer) = match result {
        None => (
            Spinner::new().size(12.0).color(theme::accent(k.dark)).build(k),
            text("Waiting for your answer").font(k.ty.small).color(k.c.text_muted),
        ),
        Some(r) => {
            let answer = match Reply::answer_in(&r.output) {
                Some(a) => text(a.to_owned()).font(k.ty.ui_medium).color(k.c.text_base).wrap(),
                // Skipped, or the run stopped under it.
                None if r.is_error => text("Not answered").font(k.ty.small).color(k.c.text_faint),
                None => text("Skipped").font(k.ty.small).color(k.c.text_faint),
            };
            (icon(&icons::CHECK, 14.0).color(k.c.icon_muted), answer)
        }
    };
    let header = row()
        .key(keys::tool(&call.id))
        .role("group")
        .label("Question for you")
        .w_full()
        .h(40.0)
        .px(12.0)
        .gap(8.0)
        .items_center()
        .child(icon(&icons::COMMENT, 14.0).color(k.c.icon_muted))
        .child(text("Question").font(k.ty.ui_medium).color(k.c.text_base))
        .child(el().grow(1.0))
        .child(status);
    let mut body = col()
        .key(keys::question_card(&call.id))
        .w_full()
        .gap(8.0)
        .px(12.0)
        .pb(12.0)
        .child(text(question.question.clone()).font(k.ty.ui).color(k.c.text_base).wrap().selectable(true));
    if !question.options.is_empty() {
        let options = question.options.join(" · ");
        body = body.child(text(options).font(k.ty.small).color(k.c.text_muted).wrap());
    }
    body = body.child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(icon(&icons::ARROW_RIGHT, 12.0).color(k.c.icon_weaker))
            .child(answer.shrink()),
    );
    col().w_full().radius(k.radius.md).fill(k.c.layer_01).border(1.0, k.c.border_weak).child(header).child(body)
}
