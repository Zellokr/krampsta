//! A terminal's visible lines as styled runs ([`TermScreen`]): cells with the same look joined,
//! colours resolved to what the window needs (the theme's for the defaults and the 16 ANSI
//! colours, exact ones for the rest), trailing blanks dropped.

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor};
use krampsta_agent::{TermColor, TermRun, TermScreen};

/// What `term` shows now.
pub fn snapshot<T: EventListener>(term: &Term<T>, title: &str, ended: Option<&str>) -> TermScreen {
    let content = term.renderable_content();
    let (rows, cols) = (term.screen_lines(), term.columns());
    let offset = content.display_offset;
    let selection = content.selection;
    let mut lines: Vec<Vec<TermRun>> = vec![Vec::new(); rows];
    for indexed in content.display_iter {
        let row = indexed.point.line.0 + offset as i32;
        let Some(line) = usize::try_from(row).ok().and_then(|r| lines.get_mut(r)) else { continue };
        let cell = indexed.cell;
        if cell.flags.intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let look = TermRun {
            text: String::new(),
            fg: color(cell.fg),
            bg: color(cell.bg),
            bold: cell.flags.contains(Flags::BOLD),
            italic: cell.flags.contains(Flags::ITALIC),
            underline: cell.flags.intersects(Flags::ALL_UNDERLINES),
            dim: cell.flags.contains(Flags::DIM) || is_dim(cell.fg),
            inverse: cell.flags.contains(Flags::INVERSE),
            selected: selection.is_some_and(|range| range.contains(indexed.point)),
        };
        let c = if cell.flags.contains(Flags::HIDDEN) { ' ' } else { cell.c };
        match line.last_mut() {
            Some(run) if same_look(run, &look) => run.text.push(c),
            _ => line.push(TermRun { text: c.to_string(), ..look }),
        }
        if let (Some(zero_width), Some(run)) = (cell.zerowidth(), line.last_mut()) {
            run.text.extend(zero_width);
        }
    }
    for line in &mut lines {
        trim_end(line);
    }
    let shows = content.mode.contains(TermMode::SHOW_CURSOR);
    let cursor_row = content.cursor.point.line.0 + offset as i32;
    let cursor = (shows && ended.is_none())
        .then(|| Some((u16::try_from(cursor_row).ok()?, u16::try_from(content.cursor.point.column.0).ok()?)))
        .flatten()
        .filter(|(row, _)| usize::from(*row) < rows);
    TermScreen {
        lines,
        cursor,
        cols: u16::try_from(cols).unwrap_or(u16::MAX),
        rows: u16::try_from(rows).unwrap_or(u16::MAX),
        title: title.to_owned(),
        scrolled: offset,
        ended: ended.map(str::to_owned),
    }
}

fn same_look(a: &TermRun, b: &TermRun) -> bool {
    (a.fg, a.bg, a.bold, a.italic, a.underline, a.dim, a.inverse, a.selected)
        == (b.fg, b.bg, b.bold, b.italic, b.underline, b.dim, b.inverse, b.selected)
}

/// Drops the blanks at the end of a line that show nothing (default background, no underline).
fn trim_end(line: &mut Vec<TermRun>) {
    while let Some(run) = line.last_mut() {
        if run.bg != TermColor::Default || run.inverse || run.underline || run.selected {
            return;
        }
        let kept = run.text.trim_end_matches(' ').len();
        run.text.truncate(kept);
        if !run.text.is_empty() {
            return;
        }
        line.pop();
    }
}

fn is_dim(color: Color) -> bool {
    matches!(color, Color::Named(n) if (n as usize) >= NamedColor::DimBlack as usize && n != NamedColor::BrightForeground)
}

/// The window's colour for a cell's.
pub fn color(color: Color) -> TermColor {
    match color {
        Color::Spec(rgb) => TermColor::Rgb(rgb.r, rgb.g, rgb.b),
        Color::Indexed(i) if i < 16 => TermColor::Ansi(i),
        Color::Indexed(i) => cube(i),
        Color::Named(named) => {
            let index = named as usize;
            if index < 16 {
                // Black … BrightWhite are 0 … 15.
                TermColor::Ansi(index as u8)
            } else if (NamedColor::DimBlack as usize..=NamedColor::DimWhite as usize).contains(&index) {
                TermColor::Ansi((index - NamedColor::DimBlack as usize) as u8)
            } else {
                TermColor::Default
            }
        }
    }
}

/// The 256-colour cube and grey ramp (16 … 255).
fn cube(index: u8) -> TermColor {
    if index >= 232 {
        let v = 8 + (index - 232) * 10;
        return TermColor::Rgb(v, v, v);
    }
    let i = index - 16;
    let level = |v: u8| if v == 0 { 0 } else { 55 + v * 40 };
    TermColor::Rgb(level(i / 36), level((i / 6) % 6), level(i % 6))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use alacritty_terminal::event::VoidListener;
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::{Processor, StdSyncHandler};

    struct Size(usize, usize);

    impl Dimensions for Size {
        fn total_lines(&self) -> usize {
            self.1
        }
        fn screen_lines(&self) -> usize {
            self.1
        }
        fn columns(&self) -> usize {
            self.0
        }
    }

    fn fed(bytes: &[u8]) -> Term<VoidListener> {
        let mut term = Term::new(Config::default(), &Size(20, 4), VoidListener);
        let mut parser: Processor<StdSyncHandler> = Processor::new();
        parser.advance(&mut term, bytes);
        term
    }

    #[test]
    fn colours_and_styles_split_a_line_into_runs() {
        let term = fed(b"ok \x1b[1;31mfail\x1b[0m \x1b[38;5;208morange\x1b[0m");
        let screen = snapshot(&term, "", None);
        let line = &screen.lines[0];
        let texts: Vec<&str> = line.iter().map(|r| r.text.as_str()).collect();
        assert_eq!(texts, ["ok ", "fail", " ", "orange"]);
        assert_eq!((line[1].fg, line[1].bold), (TermColor::Ansi(1), true));
        assert_eq!(line[3].fg, TermColor::Rgb(255, 135, 0));
        assert_eq!((screen.cols, screen.rows), (20, 4));
        assert!(screen.lines[1].is_empty(), "blank lines carry nothing");
    }

    #[test]
    fn the_cursor_follows_the_text_and_hides_when_asked() {
        let screen = snapshot(&fed(b"ab\r\ncd"), "pwsh", None);
        assert_eq!(screen.cursor, Some((1, 2)));
        assert_eq!(screen.title, "pwsh");
        let hidden = snapshot(&fed(b"ab\x1b[?25l"), "", None);
        assert_eq!(hidden.cursor, None);
        let ended = snapshot(&fed(b"ab"), "", Some("exited"));
        assert_eq!((ended.cursor, ended.ended.as_deref()), (None, Some("exited")));
    }

    #[test]
    fn inverse_and_backgrounds_are_kept_to_the_end() {
        let screen = snapshot(&fed(b"\x1b[7m sel \x1b[0m\x1b[44m  \x1b[0m"), "", None);
        let line = &screen.lines[0];
        assert!(line[0].inverse);
        assert_eq!((line[1].bg, line[1].text.as_str()), (TermColor::Ansi(4), "  "), "a coloured blank stays");
    }
}
