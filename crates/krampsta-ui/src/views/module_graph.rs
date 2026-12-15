//! The module graph's drawing (`module_graph.rs`): its Mermaid flowchart laid out once for each
//! source and width, in a zoom-and-pan canvas.

use std::cell::RefCell;
use std::hash::{DefaultHasher, Hash, Hasher};

use rune::{Color, El, col, oklch, text};
use rune_kit::markdown::MarkdownStyle;
use rune_kit::{Canvas, Kit, Spinner};

use crate::files::Listing;
use crate::keys;
use crate::map_replay::SEARCH_FILES;
use crate::module_graph::{Drawn, Palette, source};
use crate::repo_map::Activity;
use crate::state::KrampstaApp;
use crate::views::repo_map::activity_color;

/// The canvas's size before its first layout is measured.
const FIRST_SIZE: [f32; 2] = [800.0, 520.0];

/// A laid-out drawing: Mermaid's layout costs too much to run every frame.
struct Laid {
    key: u64,
    el: El,
    size: [f32; 2],
    surface: Color,
}

thread_local! {
    static LAID: RefCell<Option<Laid>> = const { RefCell::new(None) };
}

/// The graph, or why there is none yet; and a line on what it shows.
pub fn body(s: &KrampstaApp, k: &Kit) -> (El, Option<String>) {
    let modules = &s.repo_map.modules;
    match &modules.listing {
        Listing::Failed(why) => (note(&format!("The modules can't be read: {why}"), k), None),
        // Read again (a file changed on disk), the graph stays until the new one lands.
        Listing::Stale | Listing::Loading if modules.graph.files.is_empty() => {
            (col().w_full().grow(1.0).items_center().justify_center().child(Spinner::new().build(k)), None)
        }
        Listing::Ready if modules.graph.files.is_empty() => {
            (note("No source file here uses another (Rust, JavaScript, TypeScript and Python are read).", k), None)
        }
        Listing::Ready | Listing::Stale | Listing::Loading => {
            let marks = s.map_marks();
            let (order, wide) = s.graph_order();
            let order: Vec<&str> = order.iter().map(String::as_str).collect();
            let palette = Palette {
                surface: k.c.bg_base,
                text: k.c.text_strong,
                path: oklch(0.68, 0.17, 300.0),
                activity: Activity::ALL.map(|a| activity_color(a, k)),
            };
            let pane = rune::memo::layout_size(keys::MODULE_GRAPH).unwrap_or(FIRST_SIZE);
            let drawn = source(&modules.graph, &marks, &order, &palette, pane[0] >= pane[1]);
            let showing = if s.repo_map.replay.is_some() {
                Showing::Replay
            } else if s.current().is_some() {
                Showing::Session
            } else {
                Showing::Nothing
            };
            let line = summary(&drawn, modules.graph.truncated, showing, wide);
            (canvas(s, &drawn, k), Some(line))
        }
    }
}

fn note(what: &str, k: &Kit) -> El {
    col()
        .w_full()
        .grow(1.0)
        .items_center()
        .justify_center()
        .child(text(what.to_owned()).font(k.ty.small).color(k.c.text_muted).wrap().key(keys::MODULE_GRAPH_NOTE))
}

/// Whose path the graph lights.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Showing {
    /// A replay, up to its step.
    Replay,
    /// The selected session.
    Session,
    Nothing,
}

/// `wide`: searches on the path that found too many files to draw.
fn summary(drawn: &Drawn, truncated: bool, showing: Showing, wide: usize) -> String {
    let mut line = if drawn.shown < drawn.total {
        format!("{} of {} linked files, around what the agents touched", drawn.shown, drawn.total)
    } else {
        format!("{} linked files", drawn.total)
    };
    // Nothing lit: say why, so a grey graph doesn't read as a broken one. A session that only ran
    // commands, fetched pages or searched without a path has no file on its path.
    match (drawn.visited, showing) {
        (0, Showing::Replay) => line.push_str(" · no source file on the session's path yet"),
        (0, Showing::Session) => line.push_str(" · the session read or changed no source file shown here"),
        (0, Showing::Nothing) => {}
        (n, _) => line.push_str(&format!(" · {n} on the session's path")),
    }
    match wide {
        0 => {}
        1 => line.push_str(&format!(" · a search that found over {SEARCH_FILES} files isn't drawn")),
        n => line.push_str(&format!(" · {n} searches that found over {SEARCH_FILES} files aren't drawn")),
    }
    if truncated {
        line.push_str(" · not every source was read");
    }
    line
}

fn canvas(s: &KrampstaApp, drawn: &Drawn, k: &Kit) -> El {
    let pane = rune::memo::layout_size(keys::MODULE_GRAPH).unwrap_or(FIRST_SIZE);
    let mut hasher = DefaultHasher::new();
    drawn.source.hash(&mut hasher);
    k.dark.hash(&mut hasher);
    let key = hasher.finish();
    let laid = LAID.with_borrow_mut(|laid| {
        if laid.as_ref().is_none_or(|l| l.key != key) {
            let style = MarkdownStyle::from_kit(k);
            *laid = rune_kit::mermaid::drawing(&drawn.source, &style, pane[0].max(320.0)).map(|d| Laid {
                key,
                el: d.el,
                size: d.size,
                surface: d.surface,
            });
        }
        laid.as_ref().map(|l| (l.el.clone(), l.size, l.surface))
    });
    let Some((el, size, surface)) = laid else { return note("This graph can't be drawn.", k) };
    Canvas::new(|s: &mut KrampstaApp| &mut s.repo_map.modules.zoom, size, el)
        .key(keys::MODULE_GRAPH)
        .label("Module graph")
        .padding(16.0)
        .min_scale(0.1)
        .max_scale(8.0)
        .build(&s.repo_map.modules.zoom, pane)
        .on_wheel(|s: &mut KrampstaApp, e: rune::WheelEvent, tx: &mut rune::Tx| {
            s.repo_map.modules.zoom.handle_wheel(crate::views::diagram::sideways(e), tx)
        })
        .fill(surface)
        .grow(1.0)
        .min_h(0.0)
        .radius(k.radius.md)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn with_nothing_lit_the_line_says_why() {
        let drawn = |visited| Drawn { source: String::new(), shown: 48, total: 207, visited };
        let around = "48 of 207 linked files, around what the agents touched";
        // What the user saw: a session that only ran commands, its graph grey and unexplained.
        assert_eq!(
            summary(&drawn(0), false, Showing::Session, 0),
            format!("{around} · the session read or changed no source file shown here")
        );
        assert_eq!(
            summary(&drawn(0), false, Showing::Replay, 0),
            format!("{around} · no source file on the session's path yet")
        );
        assert_eq!(summary(&drawn(0), false, Showing::Nothing, 0), around);
        assert_eq!(
            summary(&drawn(2), false, Showing::Replay, 1),
            format!("{around} · 2 on the session's path · a search that found over 5 files isn't drawn")
        );
        assert_eq!(
            summary(&drawn(3), true, Showing::Session, 0),
            format!("{around} · 3 on the session's path · not every source was read")
        );
    }
}
