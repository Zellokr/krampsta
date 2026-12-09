//! The diagram viewer: a reply's Mermaid diagram opened larger, over the window, where it pans
//! (drag, or the wheel when it overflows) and zooms (Ctrl/⌘ + wheel, a pinch, `+`/`-`; `0` or a
//! double-click fits). In the transcript a diagram is laid out for the column and may not fit;
//! here it lays out for the window. The view is `views/diagram.rs`.

use rune_kit::ZoomPan;

use crate::state::KrampstaApp;

/// The viewer: open while it has a diagram's source, with how that one is zoomed and panned.
#[derive(Default)]
pub struct Viewer {
    pub(crate) source: Option<String>,
    pub(crate) zoom: ZoomPan,
}

impl KrampstaApp {
    /// Opens the viewer on the diagram `source`, fitted to the window.
    pub fn open_diagram(&mut self, source: &str) {
        self.menu = None;
        for view in self.views.values_mut() {
            view.draft.focused = false;
        }
        self.diagram = Viewer { source: Some(source.to_owned()), zoom: ZoomPan::new() };
    }

    /// Closes the viewer and gives the caret back to the composer.
    pub fn close_diagram(&mut self) {
        if self.diagram.source.take().is_some() {
            self.focus_composer(self.selected);
        }
    }

    /// The open viewer's source, if one is open.
    pub fn diagram_source(&self) -> Option<&str> {
        self.diagram.source.as_deref()
    }

    /// The open viewer's scale and whether it still fits the diagram (tests).
    pub fn diagram_zoom(&self) -> Option<(f32, bool)> {
        self.diagram.source.as_ref().map(|_| (self.diagram.zoom.scale(), self.diagram.zoom.fitted()))
    }

    /// The open viewer's pan, in points (tests).
    pub fn diagram_pan(&self) -> Option<[f32; 2]> {
        self.diagram.source.as_ref().map(|_| self.diagram.zoom.resolved().1)
    }
}
