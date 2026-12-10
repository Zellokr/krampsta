//! Comparing an image's two versions, the last commit's and the folder's (a screenshot a change
//! redrew): a slider over them, or their differences lit by a shader on the GPU. Git reads the
//! bytes (`GitAsk::Versions`), the image thread decodes them and counts what changed, and
//! `views/shot_compare.rs` draws the dialog.

use std::sync::Arc;

use image::{DynamicImage, ImageReader, imageops::FilterType};
use krampsta_agent::{FileVersions, GitAsk, GitDone};
use rune::Pixels;

use crate::state::KrampstaApp;

/// The largest an image is shown: bigger ones are shrunk to fit, before anything compares them.
const SHOWN_MAX: (u32, u32) = (1600, 1200);
/// How far apart, from 0 to 1 in any channel, two pixels must be to count as changed: below it
/// is the noise of a resave.
pub const THRESHOLD: f32 = 0.04;

/// The files a comparison opens: images the decoder reads.
pub fn comparable(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg"].iter().any(|ext| lower.ends_with(ext))
}

/// How the two versions show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompareMode {
    /// The new version over the old, cut where the slider is.
    #[default]
    Slider,
    /// Both side by side, dimmed, with what differs lit.
    Differences,
}

/// The two versions, decoded; `None` for one the file doesn't have.
#[derive(Clone)]
pub struct Versions {
    pub before: Option<Pixels>,
    pub after: Option<Pixels>,
    /// The share of pixels that differ, when both exist.
    pub differ: Option<f32>,
}

/// Where a comparison is.
#[derive(Clone)]
pub enum Shown {
    Loading,
    Failed(String),
    Ready(Versions),
}

/// A comparison open over the window.
#[derive(Clone)]
pub struct Compare {
    pub path: String,
    /// The request its versions answer.
    pub ask: u64,
    pub shown: Shown,
    pub mode: CompareMode,
    /// Where the slider cuts: the old version left of it, the new right; 0 shows all new.
    pub split: f32,
}

/// Decodes both versions and counts what differs (on the image thread).
pub(crate) fn decode(versions: &FileVersions) -> Result<Versions, String> {
    let read = |bytes: &Option<Arc<[u8]>>| -> Result<Option<DynamicImage>, String> {
        let Some(bytes) = bytes else { return Ok(None) };
        let reader = ImageReader::new(std::io::Cursor::new(&bytes[..]))
            .with_guessed_format()
            .map_err(|e| format!("couldn't read the image: {e}"))?;
        let mut reader = reader;
        reader.limits(limits());
        let image = reader.decode().map_err(|e| format!("couldn't read the image: {e}"))?;
        let fits = image.width() <= SHOWN_MAX.0 && image.height() <= SHOWN_MAX.1;
        Ok(Some(if fits { image } else { image.thumbnail(SHOWN_MAX.0, SHOWN_MAX.1) }))
    };
    let (before, after) = (read(&versions.before)?, read(&versions.after)?);
    let differ = match (&before, &after) {
        (Some(b), Some(a)) => Some(differ(b, a)),
        _ => None,
    };
    let pixels = |image: Option<DynamicImage>| {
        image.map(|image| {
            let rgba = image.into_rgba8();
            Pixels::from_rgba(rgba.width(), rgba.height(), rgba.into_raw())
        })
    };
    Ok(Versions { before: pixels(before), after: pixels(after), differ })
}

/// What the decoder may allocate: no more pixels than a pasted image may have.
fn limits() -> image::Limits {
    let mut limits = image::Limits::default();
    let side = (crate::images::MAX_PIXELS as f64).sqrt() as u32 * 2;
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(crate::images::MAX_PIXELS * 4);
    limits
}

/// The share of pixels that differ by more than [`THRESHOLD`], comparing `after` stretched to
/// `before`'s size (as the dialog shows them).
pub fn differ(before: &DynamicImage, after: &DynamicImage) -> f32 {
    let b = before.to_rgba8();
    let a = if (after.width(), after.height()) == (b.width(), b.height()) {
        after.to_rgba8()
    } else {
        after.resize_exact(b.width(), b.height(), FilterType::Triangle).to_rgba8()
    };
    let limit = (THRESHOLD * 255.0) as u8;
    let changed = b
        .pixels()
        .zip(a.pixels())
        .filter(|(p, q)| p.0.iter().zip(q.0.iter()).any(|(x, y)| x.abs_diff(*y) > limit))
        .count();
    changed as f32 / (b.width() as f32 * b.height() as f32).max(1.0)
}

impl KrampstaApp {
    /// Opens a comparison of `path`'s two versions, asking Git for them.
    pub fn compare_versions(&mut self, path: &str) {
        let ask = self.next_ask();
        let shown = match self.agent.git(self.tools.clone(), ask, GitAsk::Versions(path.to_owned())) {
            Ok(()) => Shown::Loading,
            Err(e) => Shown::Failed(e.to_string()),
        };
        self.compare = Some(Compare { path: path.to_owned(), ask, shown, mode: CompareMode::default(), split: 0.5 });
    }

    pub fn close_compare(&mut self) {
        self.compare = None;
    }

    pub fn set_compare_mode(&mut self, mode: CompareMode) {
        if let Some(c) = &mut self.compare {
            c.mode = mode;
        }
    }

    pub fn set_compare_split(&mut self, split: f32) {
        if let Some(c) = &mut self.compare {
            c.split = split.clamp(0.0, 1.0);
        }
    }

    /// Takes Git's answer for the open comparison, if `ask` is its: sends the bytes to the image
    /// thread to decode. True if it was.
    pub(crate) fn land_versions(&mut self, ask: u64, result: &Result<GitDone, String>) -> bool {
        let Some(c) = self.compare.as_mut().filter(|c| c.ask == ask) else { return false };
        match result {
            Ok(GitDone::Versions(_, versions)) => {
                if let Err(e) = self.images.queue_compare(ask, versions.clone()) {
                    c.shown = Shown::Failed(e.into());
                }
            }
            Ok(_) => c.shown = Shown::Failed("Git answered something else.".into()),
            Err(why) => c.shown = Shown::Failed(why.clone()),
        }
        true
    }

    /// Lands the decoded versions of the open comparison, if `ask` is still its.
    pub(crate) fn land_compare(&mut self, ask: u64, result: Result<Versions, String>) {
        if let Some(c) = self.compare.as_mut().filter(|c| c.ask == ask) {
            c.shown = match result {
                Ok(versions) => Shown::Ready(versions),
                Err(why) => Shown::Failed(why),
            };
        }
    }
}

/// Two drawings of a screen, the second with a button moved and recoloured: what a change
/// to the interface leaves (scenes and tests).
pub fn sample() -> (DynamicImage, DynamicImage) {
    let (w, h) = (480, 300);
    let draw = |button: (u32, u32), colour: [u8; 4]| {
        image::RgbaImage::from_fn(w, h, |x, y| {
            let header = y < 36;
            let card = (24..456).contains(&x) && (60..270).contains(&y);
            let line = card && (84..92).contains(&y) && x < 300 || card && (104..110).contains(&y) && x < 380;
            let on_button = (button.0..button.0 + 120).contains(&x) && (button.1..button.1 + 36).contains(&y);
            image::Rgba(if on_button {
                colour
            } else if line {
                [150, 156, 170, 255]
            } else if header {
                [32, 34, 40, 255]
            } else if card {
                [44, 47, 56, 255]
            } else {
                [22, 23, 27, 255]
            })
        })
    };
    let before = draw((48, 210), [70, 110, 220, 255]);
    let after = draw((312, 210), [60, 170, 110, 255]);
    (DynamicImage::ImageRgba8(before), DynamicImage::ImageRgba8(after))
}

/// The `shot-compare` scene: `git`, comparing a screenshot the change redrew.
pub(crate) fn scene(s: &mut KrampstaApp) {
    crate::git::scene(s);
    let png = |image: &DynamicImage| -> Option<Arc<[u8]>> {
        let mut bytes = Vec::new();
        image.write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Png).ok()?;
        Some(bytes.into())
    };
    let (before, after) = sample();
    let versions = FileVersions { before: png(&before), after: png(&after) };
    s.compare_versions("assets/logo.png");
    if let Some(c) = &mut s.compare {
        // No folder answers here: its "no project folder" must not land over the versions.
        c.ask = u64::MAX;
        c.shown = decode(&versions).map_or_else(Shown::Failed, Shown::Ready);
    }
    s.set_compare_split(0.5);
}

/// The `shot-compare-differences` scene: `shot-compare`, showing what differs.
pub(crate) fn scene_differences(s: &mut KrampstaApp) {
    scene(s);
    s.set_compare_mode(CompareMode::Differences);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_images_open_and_the_share_that_differs_counts_the_moved_button() {
        assert!(comparable("assets/Shot.PNG") && comparable("a.jpeg"));
        assert!(!comparable("data.bin"));
        let (before, after) = sample();
        assert_eq!(differ(&before, &before), 0.0, "the same image");
        // Two 120×36 buttons' worth of 480×300 changed: where it was and where it went.
        let share = differ(&before, &after);
        assert!((share - 2.0 * 120.0 * 36.0 / (480.0 * 300.0)).abs() < 0.001, "{share}");
    }

    #[test]
    fn both_versions_decode_and_a_new_image_has_only_one() {
        let (before, _) = sample();
        let mut png = Vec::new();
        before.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let png: Arc<[u8]> = png.into();
        let both = decode(&FileVersions { before: Some(png.clone()), after: Some(png.clone()) }).unwrap();
        assert_eq!(both.differ, Some(0.0));
        assert_eq!(both.after.unwrap().size(), (480, 300));
        let new = decode(&FileVersions { before: None, after: Some(png) }).unwrap();
        assert!(new.before.is_none() && new.differ.is_none());
        assert!(decode(&FileVersions { before: Some(Arc::from(&b"not an image"[..])), after: None }).is_err());
    }
}
