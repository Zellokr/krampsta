//! Darkroom: pick photos, export them.

pub mod export;
pub mod keys;
pub mod state;
pub mod view;

use rune::AppSpec;

pub use state::{App, Export, Photo};
pub use view::view;

/// How the window opens.
pub const SIZE: (f32, f32) = (1000.0, 720.0);
/// The smallest it can get.
pub const MIN_SIZE: (f32, f32) = (480.0, 360.0);

/// A name for `--scene` and how the app gets there.
type Scene = (&'static str, fn(&mut App));

/// What `--scene` can draw.
const SCENES: &[Scene] = &[
    ("export", |s| s.open_export()),
    ("export-failed", |s| {
        s.open_export();
        s.export_failed("There is no room left on the disk: the photos need 214 MB and only 80 MB are free.");
    }),
];

pub fn spec() -> AppSpec<App> {
    AppSpec { min_size: Some(MIN_SIZE), scenes: SCENES, ..AppSpec::new("Darkroom", SIZE, App::sample, view) }
}
