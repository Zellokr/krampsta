//! The right panel's "Terminal" view: a row of tabs (one per shell, and a button for a new one)
//! over the shown shell's screen, one line of monospaced text per row, coloured run by run, with
//! the cursor as a block. The screen takes the keyboard once clicked and the wheel scrolls back.
//! State comes from `terminal.rs`.

use krampsta_agent::{TermColor, TermRun};
use rune::text::Span;
use rune::{Color, Drag, El, Family, TextStyle, Tx, WheelEvent, col, rich, row, text};
use rune_kit::{IconButton, IconButtonVariant, Kit};

use crate::components::empty::Empty;
use crate::components::icons;
use crate::keys;
use crate::state::KrampstaApp;

/// The faces a terminal is drawn with: a Nerd Font when one is installed (prompts such as
/// oh-my-posh and Starship draw their icons with its glyphs, as Windows Terminal shows them),
/// else the theme's mono.
const FAMILIES: &str = "0xProto Nerd Font Mono, CaskaydiaCove Nerd Font Mono, Cascadia Mono NF, Cascadia Code NF, \
     JetBrainsMono Nerd Font Mono, FiraCode Nerd Font Mono, Hack Nerd Font Mono, MesloLGS NF, MesloLGM Nerd Font Mono, \
     IBM Plex Mono";

/// Room around the screen, in points.
const PAD: f32 = 10.0;

/// What the header says: the shown shell's state, if it ended.
pub fn title(s: &KrampstaApp, k: &Kit) -> Option<El> {
    let ended = s.terminal.shown()?.screen.as_ref()?.ended.as_ref()?;
    Some(text(ended.as_str()).font(k.ty.small).color(k.c.text_muted).shrink().truncate())
}

/// The header's button: a new shell.
pub fn new_button(k: &Kit) -> El {
    IconButton::new(&icons::PLUS)
        .variant(IconButtonVariant::GhostMuted)
        .label("New terminal")
        .help("New terminal")
        .on_press(|s: &mut KrampstaApp| s.new_terminal())
        .build(k)
        .key(keys::TERMINAL_NEW)
}

pub fn body(s: &KrampstaApp, k: &Kit) -> El {
    let panel = &s.terminal;
    let problem = panel.problem.as_ref().map(|why| {
        row()
            .key(keys::TERMINAL_PROBLEM)
            .w_full()
            .px(12.0)
            .py(8.0)
            .child(text(why).font(k.ty.small).color(k.c.danger.fg).shrink().wrap())
    });
    let Some(shown) = panel.shown() else {
        let empty = Empty::new(&icons::TERMINAL, "No terminal open")
            .description("Open one with + to run commands in the project's folder.")
            .build(k);
        return col().w_full().grow(1.0).min_h(0.0).children(problem).child(
            col().key(keys::TERMINAL_EMPTY).w_full().grow(1.0).min_h(0.0).px(24.0).justify_center().child(empty),
        );
    };
    let tabs = (panel.tabs.len() > 1).then(|| {
        row().key(keys::TERMINAL_TABS).w_full().px(8.0).pt(6.0).gap(2.0).children(panel.tabs.iter().enumerate().map(
            |(i, tab)| {
                let close = IconButton::new(&icons::XMARK)
                    .variant(IconButtonVariant::GhostMuted)
                    .label("Close terminal")
                    .on_press(move |s: &mut KrampstaApp| s.close_terminal(i))
                    .build(k)
                    .key(keys::terminal_close(i));
                let line = row()
                    .key(keys::terminal_tab(i))
                    .role("tab")
                    .label(tab.name())
                    .shrink()
                    .min_w(0.0)
                    .pl(10.0)
                    .pr(2.0)
                    .py(2.0)
                    .gap(4.0)
                    .items_center()
                    .radius(k.radius.sm)
                    .hover(k.c.hover)
                    .on_press(move |s: &mut KrampstaApp| s.show_terminal_tab(i))
                    .child(text(tab.name()).font(k.ty.small).color(k.c.text_base).shrink().truncate())
                    .child(close);
                if i == panel.active { line.fill(k.c.layer_02) } else { line }
            },
        ))
    });
    let family = if panel.theme_font { Family::Mono } else { Family::Named(FAMILIES) };
    let font = TextStyle { family, ..k.ty.mono };
    let (cell_w, cell_h) = rune::text::measure("M", &[], font, None);
    let cell = [cell_w, cell_h.max(1.0)];
    let palette = &Palette::new(k);
    let screen = shown.screen.as_deref();
    let lines = screen.into_iter().flat_map(|screen| {
        screen.lines.iter().enumerate().map(move |(row_index, runs)| {
            let cursor = screen.cursor.filter(|(r, _)| usize::from(*r) == row_index).map(|(_, c)| usize::from(c));
            let (content, spans) = line(runs, cursor, palette);
            rich(content, spans).font(font).color(palette.fg).nowrap().h(cell[1]).w_full()
        })
    });
    let grid = col()
        .key(keys::TERMINAL_SCREEN)
        .role("log")
        .label("Terminal")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .clip_rounded(0.0)
        .px(PAD)
        .py(PAD)
        // The screen takes the keyboard once clicked, and the wheel.
        .focusable(true)
        .on_layout(move |s: &mut KrampstaApp, rect: [f32; 4]| {
            s.fit_terminal(rect[2] - 2.0 * PAD, rect[3] - 2.0 * PAD, cell);
        })
        .on_drag(move |s: &mut KrampstaApp, d: &mut Drag, _: &mut Tx| {
            s.terminal_pointer(d.phase, [d.x, d.y], d.clicks, PAD, cell);
        })
        .on_wheel(move |s: &mut KrampstaApp, ev: WheelEvent, _: &mut Tx| s.terminal_wheel(ev.dy, cell[1]))
        .on_key(|s: &mut KrampstaApp, ev, tx: &mut Tx| s.terminal_key(ev, tx))
        .children(lines);
    col().w_full().grow(1.0).min_h(0.0).children(tabs).children(problem).child(grid)
}

/// The text of one row and its styled ranges, with the cursor (at column `cursor`) as a block.
fn line(runs: &[TermRun], cursor: Option<usize>, palette: &Palette) -> (String, Vec<Span>) {
    let mut content = String::new();
    let mut spans = Vec::with_capacity(runs.len() + 1);
    let mut column = 0;
    let mut cursor_byte = None;
    for run in runs {
        let start = content.len();
        for c in run.text.chars() {
            if Some(column) == cursor {
                cursor_byte = Some(content.len());
            }
            content.push(c);
            column += 1;
        }
        if let Some(span) = palette.span(run, start, content.len()) {
            spans.push(span);
        }
    }
    if let Some(at) = cursor {
        if cursor_byte.is_none() {
            // Past the text: blanks up to it, and a blank under the block.
            content.extend(std::iter::repeat_n(' ', at.saturating_sub(column) + 1));
            cursor_byte = Some(content.len() - 1);
        }
        if let Some(at) = cursor_byte {
            let end = at + content[at..].chars().next().map_or(1, char::len_utf8);
            spans = split_for_cursor(spans, at, end);
            spans.push(Span { bg: Some(palette.cursor), bg_pad: 0.0, ..Span::new(at, end).color(palette.cursor_text) });
            spans.sort_by_key(|s| s.start);
        }
    }
    (content, spans)
}

/// `spans` without the bytes `at..end`, which the cursor's own span covers.
fn split_for_cursor(spans: Vec<Span>, at: usize, end: usize) -> Vec<Span> {
    let (at, end) = (at as u32, end as u32);
    let mut kept = Vec::with_capacity(spans.len() + 1);
    for span in spans {
        if span.end <= at || span.start >= end {
            kept.push(span);
            continue;
        }
        if span.start < at {
            kept.push(Span { end: at, ..span.clone() });
        }
        if span.end > end {
            kept.push(Span { start: end, ..span });
        }
    }
    kept
}

/// The terminal's colours under the theme.
struct Palette {
    fg: Color,
    bg: Color,
    selection: Color,
    cursor: Color,
    cursor_text: Color,
    ansi: [Color; 16],
}

impl Palette {
    fn new(k: &Kit) -> Palette {
        let base = k.c.bg_base;
        let dark = base.r + base.g + base.b < 1.5;
        // xterm-like hues, tuned for each side so every colour reads on the panel.
        let hex: [u32; 16] = if dark {
            [
                0x45475a, 0xf38ba8, 0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xcba6f7, 0x94e2d5, 0xbac2de, 0x585b70, 0xf38ba8,
                0xa6e3a1, 0xf9e2af, 0x89b4fa, 0xcba6f7, 0x94e2d5, 0xcdd6f4,
            ]
        } else {
            [
                0x5c5f77, 0xd20f39, 0x40a02b, 0xb06c00, 0x1e66f5, 0x8839ef, 0x13879a, 0x6c6f85, 0x7c7f93, 0xd20f39,
                0x40a02b, 0xb06c00, 0x1e66f5, 0x8839ef, 0x13879a, 0x4c4f69,
            ]
        };
        Palette {
            fg: k.c.text_base,
            bg: base,
            selection: k.selection(),
            cursor: k.c.text_base,
            cursor_text: base,
            ansi: hex.map(srgb),
        }
    }

    fn color(&self, color: TermColor, default: Color) -> Color {
        match color {
            TermColor::Default => default,
            TermColor::Ansi(i) => self.ansi[usize::from(i % 16)],
            TermColor::Rgb(r, g, b) => srgb(u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)),
        }
    }

    /// The span for `run`'s bytes `start..end`, or none if it looks like the default.
    fn span(&self, run: &TermRun, start: usize, end: usize) -> Option<Span> {
        let plain = (run.fg, run.bg) == (TermColor::Default, TermColor::Default)
            && !(run.bold || run.italic || run.underline || run.dim || run.inverse || run.selected);
        if start == end || plain {
            return None;
        }
        let mut fg = self.color(run.fg, self.fg);
        let mut back = (run.bg != TermColor::Default).then(|| self.color(run.bg, self.bg));
        if run.inverse {
            let under = self.color(run.bg, self.bg);
            back = Some(fg);
            fg = under;
        }
        if run.selected {
            back = Some(self.selection);
        }
        if run.dim {
            fg = fg.alpha(0.6);
        }
        let mut span = Span::new(start, end).color(fg);
        if run.bold {
            span = span.bold();
        }
        if run.italic {
            span = span.italic();
        }
        span.bg = back;
        span.bg_pad = 0.0;
        span.underline = run.underline.then_some(fg);
        Some(span)
    }
}

/// `0xRRGGBB` in sRGB as Rune's (linear) colour.
pub(crate) fn srgb(hex: u32) -> Color {
    let channel = |shift: u32| {
        let v = ((hex >> shift) & 0xff) as f32 / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    Color { r: channel(16), g: channel(8), b: channel(0), a: 1.0 }
}

#[cfg(test)]
fn plain(screen: &krampsta_agent::TermScreen) -> String {
    screen.lines.iter().map(|l| l.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;

    fn palette() -> Palette {
        Palette::new(crate::theme::kit(true))
    }

    #[test]
    fn plain_runs_need_no_span_and_colours_do() {
        let runs = [
            TermRun { text: "ok ".into(), ..TermRun::default() },
            TermRun { text: "fail".into(), fg: TermColor::Ansi(1), bold: true, ..TermRun::default() },
        ];
        let (content, spans) = line(&runs, None, &palette());
        assert_eq!(content, "ok fail");
        assert_eq!(spans.len(), 1);
        assert_eq!((spans[0].start, spans[0].end), (3, 7));
    }

    #[test]
    fn the_cursor_is_a_block_inside_or_past_the_text() {
        let runs = [TermRun { text: "abcd".into(), fg: TermColor::Ansi(2), ..TermRun::default() }];
        let (content, spans) = line(&runs, Some(1), &palette());
        assert_eq!(content, "abcd");
        let ranges: Vec<(u32, u32)> = spans.iter().map(|s| (s.start, s.end)).collect();
        assert_eq!(ranges, [(0, 1), (1, 2), (2, 4)], "the run splits around the cursor");
        let (content, spans) = line(&runs, Some(6), &palette());
        assert_eq!(content, "abcd   ");
        assert_eq!(spans.last().map(|s| (s.start, s.end)), Some((6, 7)));
    }

    #[test]
    fn a_sample_screen_reads_as_text() {
        let text = plain(&crate::terminal::sample_screen());
        assert!(text.contains("test result: FAILED"));
    }
}
