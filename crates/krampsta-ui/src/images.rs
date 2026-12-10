//! Images in the conversation: a PNG pasted into the composer, and the ones user messages carry
//! (saved with the history as base64). Decoding and shrinking them runs on a thread of its own,
//! never in `view` or `poll`; what it makes lands in [`KrampstaApp::pump`], in the session's
//! `SessionView`: the draft's attachments, or a message's thumbnails.
//!
//! A draft takes up to [`MAX_ATTACHMENTS`] images, numbered in the order they came (#1, #2…)
//! so the text can name them; the engines send each after its number (`replay::numbered`).

use std::sync::{Arc, OnceLock, mpsc};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use image::{DynamicImage, ImageDecoder as _, codecs::png::PngDecoder};
use krampsta_agent::Notifier;
use krampsta_core::{Message, MessageId, RunId, Session, SessionId};
use rune::{ClipboardImage, Pixels, TextEdit};

use crate::state::KrampstaApp;

/// The largest PNG a message may carry.
pub const MAX_PNG_BYTES: usize = 5 * 1024 * 1024;
/// The most pixels it may have.
pub const MAX_PIXELS: u64 = 24_000_000;
/// The box a message's thumbnail fits in, in pixels.
const THUMB: (u32, u32) = (320, 240);
/// The most images one message carries.
pub const MAX_ATTACHMENTS: usize = 8;

const TOO_LARGE: &str = "The image is too large (5 MiB as PNG and 24 megapixels at most).";
const TOO_MANY: &str = "A message takes 8 images at most.";
const UNREADABLE: &str = "The clipboard image couldn't be read.";

/// An image attached to the unsent draft: the PNG it sends, and its thumbnail.
#[derive(Clone)]
pub struct DraftImage {
    pub png: Arc<str>,
    pub thumb: Pixels,
}

impl std::fmt::Debug for DraftImage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DraftImage").field("base64_bytes", &self.png.len()).field("thumb", &self.thumb).finish()
    }
}

/// A message's image, as the transcript shows it.
#[derive(Clone, Debug)]
pub enum MessageImage {
    Loading,
    Ready(Pixels),
    Unreadable,
}

/// The draft sent with images, kept until its run ends: if it fails, they go back to the
/// composer to try again.
#[derive(Debug)]
pub(crate) struct SentImage {
    pub run: RunId,
    pub text: String,
    pub images: Vec<DraftImage>,
}

enum Job {
    Draft {
        session: SessionId,
        image: ClipboardImage,
    },
    /// An image file dropped on the composer: read, and turned into a PNG if it isn't one.
    DraftFile {
        session: SessionId,
        path: std::path::PathBuf,
    },
    /// A text file attached by its path (`attach.rs`).
    TextFile {
        session: SessionId,
        path: std::path::PathBuf,
    },
    Message {
        session: SessionId,
        message: MessageId,
        index: usize,
        png: Arc<str>,
    },
    /// An image's two versions to compare (`shot_compare.rs`).
    Compare {
        ask: u64,
        versions: krampsta_agent::FileVersions,
    },
}

enum Done {
    Draft { session: SessionId, image: Result<DraftImage, &'static str> },
    Message { session: SessionId, message: MessageId, index: usize, thumb: Option<Pixels> },
    Text { session: SessionId, paste: Result<crate::pastes::Paste, String> },
    Compare { ask: u64, result: Result<crate::shot_compare::Versions, String> },
}

/// The decoding thread, started by the first image.
#[derive(Default)]
pub(crate) struct Images {
    worker: Option<Worker>,
    notify: Arc<OnceLock<Notifier>>,
    /// Rune's cache for the images replies show (`md_media.rs`), made at setup.
    pub(crate) cache: Option<std::rc::Rc<rune::ImageCache>>,
    /// Images a headless scene waited for, held so they stay decoded.
    pub(crate) held: Vec<rune::Image>,
}

struct Worker {
    // Unbounded: the UI thread must never wait to queue, and each image is queued once
    // (a paste, or a message as its session lands).
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Done>,
}

impl Images {
    pub fn set_notifier(&self, notify: Notifier) {
        let _ = self.notify.set(notify);
    }

    fn queue(&mut self, job: Job) -> Result<(), &'static str> {
        let worker = match &mut self.worker {
            Some(worker) => worker,
            None => self.worker.insert(spawn(self.notify.clone()).map_err(|_| "Images can't be read right now.")?),
        };
        worker.jobs.send(job).map_err(|_| "Images can't be read right now.")
    }

    /// Decodes an image's two versions to compare, off the UI thread.
    pub(crate) fn queue_compare(
        &mut self,
        ask: u64,
        versions: krampsta_agent::FileVersions,
    ) -> Result<(), &'static str> {
        self.queue(Job::Compare { ask, versions })
    }

    fn take_done(&mut self) -> Option<Done> {
        self.worker.as_ref()?.done.try_recv().ok()
    }
}

fn spawn(notify: Arc<OnceLock<Notifier>>) -> std::io::Result<Worker> {
    let (jobs, inbox) = mpsc::channel::<Job>();
    let (outbox, done) = mpsc::channel::<Done>();
    std::thread::Builder::new().name("krampsta-images".into()).spawn(move || {
        for job in inbox {
            let result = match job {
                Job::Draft { session, image } => Done::Draft { session, image: draft(&image) },
                Job::DraftFile { session, path } => Done::Draft { session, image: draft_file(&path) },
                Job::TextFile { session, path } => Done::Text { session, paste: crate::attach::read_text(&path) },
                Job::Message { session, message, index, png } => {
                    Done::Message { session, message, index, thumb: thumbnail(&png) }
                }
                Job::Compare { ask, versions } => Done::Compare { ask, result: crate::shot_compare::decode(&versions) },
            };
            if outbox.send(result).is_err() {
                return;
            }
            if let Some(notify) = notify.get() {
                notify();
            }
        }
    })?;
    Ok(Worker { jobs, done })
}

/// Checks a pasted image's size from its header, before anything decodes it.
fn check_size(image: &ClipboardImage) -> Result<(), &'static str> {
    let (width, height) = image.size();
    if image.png().len() > MAX_PNG_BYTES || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(TOO_LARGE);
    }
    Ok(())
}

fn draft(image: &ClipboardImage) -> Result<DraftImage, &'static str> {
    check_size(image)?;
    let thumb = decode(image.png()).ok_or(UNREADABLE)?;
    Ok(DraftImage { png: STANDARD.encode(image.png()).into(), thumb })
}

/// An image file as a draft attachment: a PNG as it is, a JPEG re-encoded as PNG, within the
/// same limits as a paste.
fn draft_file(path: &std::path::Path) -> Result<DraftImage, &'static str> {
    const UNREADABLE_FILE: &str = "The dropped image couldn't be read (PNG or JPEG only).";
    let size = std::fs::metadata(path).map_err(|_| UNREADABLE_FILE)?.len();
    if size > MAX_PNG_BYTES as u64 {
        return Err(TOO_LARGE);
    }
    let bytes = std::fs::read(path).map_err(|_| UNREADABLE_FILE)?;
    let png = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        bytes
    } else {
        let image =
            image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg).map_err(|_| UNREADABLE_FILE)?;
        if u64::from(image.width()) * u64::from(image.height()) > MAX_PIXELS {
            return Err(TOO_LARGE);
        }
        let mut png = Vec::new();
        image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|_| UNREADABLE_FILE)?;
        png
    };
    if png.len() > MAX_PNG_BYTES {
        return Err(TOO_LARGE);
    }
    let thumb = decode(&png).ok_or(UNREADABLE_FILE)?;
    Ok(DraftImage { png: STANDARD.encode(&png).into(), thumb })
}

/// A saved message's PNG (base64) as a thumbnail, within the same limits as a paste.
pub fn thumbnail(png: &str) -> Option<Pixels> {
    if png.len() > MAX_PNG_BYTES.div_ceil(3) * 4 {
        return None;
    }
    decode(&STANDARD.decode(png).ok()?)
}

/// Decodes a PNG and shrinks it to fit [`THUMB`], checking its size before allocating pixels.
fn decode(png: &[u8]) -> Option<Pixels> {
    if png.len() > MAX_PNG_BYTES {
        return None;
    }
    let decoder = PngDecoder::new(std::io::Cursor::new(png)).ok()?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > MAX_PIXELS {
        return None;
    }
    let image = DynamicImage::from_decoder(decoder).ok()?;
    let fits = width <= THUMB.0 && height <= THUMB.1;
    let thumb = if fits { image } else { image.thumbnail(THUMB.0, THUMB.1) }.into_rgba8();
    let pixels = Pixels::new();
    pixels.set(thumb.width(), thumb.height(), thumb.into_raw());
    Some(pixels)
}

impl KrampstaApp {
    /// Lets the image thread wake the window when an image is ready.
    pub(crate) fn set_images_notifier(&self, notify: Notifier) {
        self.images.set_notifier(notify);
    }

    /// Attaches a pasted image to `session`'s draft once it is read, in the background.
    pub(crate) fn attach_image(&mut self, session: SessionId, image: ClipboardImage) {
        if let Err(e) = check_size(&image) {
            self.notice = Some(e.into());
            return;
        }
        self.queue_attachment(session, Job::Draft { session, image });
    }

    /// Attaches the image file at `path` to `session`'s draft once it is read, in the background.
    pub(crate) fn attach_image_file(&mut self, session: SessionId, path: std::path::PathBuf) {
        self.queue_attachment(session, Job::DraftFile { session, path });
    }

    /// Queues an image for `session`'s draft, unless it already holds as many as a message takes.
    fn queue_attachment(&mut self, session: SessionId, job: Job) {
        let view = self.view_mut(session);
        if view.attachments.len() + view.attaching >= MAX_ATTACHMENTS {
            self.notice = Some(TOO_MANY.into());
            return;
        }
        match self.images.queue(job) {
            Ok(()) => {
                self.view_mut(session).attaching += 1;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e.into()),
        }
    }

    /// Reads a text file for `session`'s draft (`attach.rs`); until it lands, the draft waits.
    pub(crate) fn queue_text_file(&mut self, session: SessionId, path: std::path::PathBuf) {
        match self.images.queue(Job::TextFile { session, path }) {
            Ok(()) => {
                self.view_mut(session).attaching += 1;
                self.notice = None;
            }
            Err(e) => self.notice = Some(e.into()),
        }
    }

    /// Takes image `index` (from 0) off `session`'s draft; the ones after it move up a number.
    pub(crate) fn remove_attachment(&mut self, session: SessionId, index: usize) {
        let view = self.view_mut(session);
        if index < view.attachments.len() {
            view.attachments.remove(index);
        }
        self.notice = None;
    }

    /// Whether `session`'s provider can read images: only then are the attachments sent.
    pub(crate) fn check_attachments(&self, session: SessionId) -> Result<Vec<Arc<str>>, String> {
        let Some(view) = self.views.get(&session) else { return Ok(Vec::new()) };
        if view.attaching > 0 {
            return Err("An attachment is still being read.".into());
        }
        if !view.attachments.is_empty() && !self.engine.takes_images() {
            let provider = self.engine.provider_label();
            return Err(format!("{provider} can't read images. Choose one that can, or remove the images."));
        }
        Ok(view.attachments.iter().map(|image| image.png.clone()).collect())
    }

    /// After a send with images: the message shows the draft's thumbnails, and the draft is
    /// kept until the run ends.
    pub(crate) fn sent_attachment(&mut self, session: SessionId, run: RunId, message: MessageId, text: String) {
        let view = self.view_mut(session);
        if view.attachments.is_empty() {
            return;
        }
        let images = std::mem::take(&mut view.attachments);
        view.images.insert(message, images.iter().map(|image| MessageImage::Ready(image.thumb.clone())).collect());
        view.sent = Some(SentImage { run, text, images });
    }

    /// When `run` ends: a failed one gives its text and images back to an empty composer.
    /// Returns whether it did.
    pub(crate) fn finish_image_send(&mut self, session: SessionId, run: RunId, failed: bool) -> bool {
        let Some(view) = self.views.get_mut(&session) else { return false };
        if !view.sent.as_ref().is_some_and(|sent| sent.run == run) {
            return false;
        }
        let Some(sent) = view.sent.take() else { return false };
        if failed && view.attachments.is_empty() && view.attaching == 0 && view.draft.text.is_empty() {
            let focused = view.draft.focused;
            view.draft = TextEdit::new(&sent.text);
            view.draft.focused = focused;
            view.attachments = sent.images;
            return true;
        }
        false
    }

    /// Starts reading the images of sessions that just arrived (from the history).
    pub(crate) fn read_images(&mut self, session: &Session) {
        for m in session.messages.iter().filter(|m| !m.images.is_empty()) {
            self.read_message_images(session.id, m);
        }
    }

    fn read_message_images(&mut self, session: SessionId, m: &Message) {
        let states = m
            .images
            .iter()
            .enumerate()
            .map(|(index, png)| {
                let job = Job::Message { session, message: m.id, index, png: png.clone() };
                match self.images.queue(job) {
                    Ok(()) => MessageImage::Loading,
                    Err(_) => MessageImage::Unreadable,
                }
            })
            .collect();
        self.view_mut(session).images.insert(m.id, states);
    }

    /// Lands what the image thread finished. True if anything did.
    pub(crate) fn land_images(&mut self) -> bool {
        let mut changed = false;
        while let Some(done) = self.images.take_done() {
            changed = true;
            match done {
                Done::Draft { session, image } => {
                    let view = self.view_mut(session);
                    // Only what the draft queued lands in it.
                    let Some(left) = view.attaching.checked_sub(1) else { continue };
                    view.attaching = left;
                    match image {
                        Ok(image) => view.attachments.push(image),
                        Err(e) => self.notice = Some(e.into()),
                    }
                }
                Done::Text { session, paste } => {
                    let view = self.view_mut(session);
                    let Some(left) = view.attaching.checked_sub(1) else { continue };
                    view.attaching = left;
                    match paste {
                        Ok(paste) => view.pasted.push(paste),
                        Err(e) => self.notice = Some(e),
                    }
                }
                Done::Message { session, message, index, thumb } => {
                    let slot = self.views.get_mut(&session).and_then(|v| v.images.get_mut(&message)?.get_mut(index));
                    if let Some(slot) = slot {
                        *slot = thumb.map_or(MessageImage::Unreadable, MessageImage::Ready);
                    }
                }
                Done::Compare { ask, result } => self.land_compare(ask, result),
            }
        }
        changed
    }

    /// A message's images in the transcript, in order.
    pub fn message_images(&self, session: SessionId, message: MessageId) -> &[MessageImage] {
        self.views.get(&session).and_then(|v| v.images.get(&message)).map_or(&[], Vec::as_slice)
    }

    /// Shows a message's images at once, decoded here (scenes).
    fn show_images_now(&mut self, session: SessionId, message: MessageId, pngs: &[Arc<str>]) {
        let states =
            pngs.iter().map(|png| thumbnail(png).map_or(MessageImage::Unreadable, MessageImage::Ready)).collect();
        self.view_mut(session).images.insert(message, states);
    }
}

/// The `image` scene: a conversation that began with two screenshots, numbered, and two more
/// pasted into the draft.
pub(crate) fn scene(s: &mut KrampstaApp) {
    use krampsta_core::AgentEvent;

    let (Some(cut), Some(fits)) = (sample_png(5), sample_png(4)) else { return };
    let encoded: Vec<Arc<str>> = [&cut, &fits].map(|png| STANDARD.encode(png).into()).to_vec();
    let session = s.new_session();
    let run = RunId(10_001);
    let Some(x) = s.sessions.iter_mut().find(|x| x.id == session) else { return };
    let Ok(message) = x.submit_with_images("Why is the last button cut off in #1 but not in #2?", encoded.clone(), run)
    else {
        return;
    };
    let reply = "In #1 the toolbar holds five buttons in a row of fixed width, so the last one overflows; \
                 #2 has four, which fit. Let the row shrink its buttons.";
    for event in
        [AgentEvent::Started { run }, AgentEvent::TextDelta { run, text: reply.into() }, AgentEvent::Completed { run }]
    {
        x.apply(&event);
    }
    s.show_images_now(session, message, &encoded);
    let drafts = [cut, fits].into_iter().filter_map(|png| draft(&ClipboardImage::from_png(png)?).ok());
    s.view_mut(session).attachments = drafts.collect();
}

/// A made-up screenshot: a window with a toolbar of `buttons` buttons; past four, the last one is
/// cut off.
fn sample_png(buttons: u32) -> Option<Vec<u8>> {
    let (width, height) = (480, 300);
    let mut img = image::RgbaImage::from_pixel(width, height, image::Rgba([24, 26, 32, 255]));
    let mut fill = |x0: u32, y0: u32, w: u32, h: u32, c: [u8; 4]| {
        for y in y0..(y0 + h).min(height) {
            for x in x0..(x0 + w).min(width) {
                img.put_pixel(x, y, image::Rgba(c));
            }
        }
    };
    fill(0, 0, width, 36, [38, 41, 50, 255]);
    for i in 0..buttons {
        fill(16 + i * 100, 8, 84, 20, [72, 110, 220, 255]);
    }
    fill(16, 60, 300, 12, [70, 74, 86, 255]);
    fill(16, 84, 420, 12, [58, 62, 72, 255]);
    fill(16, 108, 360, 12, [58, 62, 72, 255]);
    fill(16, 150, 448, 130, [32, 35, 43, 255]);
    let mut out = Vec::new();

    img.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).ok()?;
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::from_pixel(width, height, image::Rgba([200, 40, 160, 255]))
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn a_large_image_shrinks_to_fit_its_thumbnail_and_a_small_one_keeps_its_size() {
        let big = thumbnail(&STANDARD.encode(png(1000, 500))).unwrap();
        assert_eq!(big.size(), (320, 160));
        let small = thumbnail(&STANDARD.encode(png(4, 3))).unwrap();
        assert_eq!(small.size(), (4, 3));
    }

    #[test]
    fn what_isnt_a_png_is_unreadable() {
        assert!(thumbnail("not base64!").is_none());
        assert!(thumbnail(&STANDARD.encode(b"\x89PNG but not really")).is_none());
    }

    #[test]
    fn an_image_is_only_sent_to_a_provider_that_reads_images() {
        use krampsta_agent::{MockCatalog, MockConfig};

        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let session = app.selected;
        let image = draft(&ClipboardImage::from_png(png(8, 8)).unwrap()).unwrap();
        app.view_mut(session).attachments.push(image);
        for p in &mut app.engine.providers {
            p.images = false;
        }
        let refused = app.send().unwrap_err().to_string();
        assert!(refused.contains("can't read images"), "{refused}");
        assert!(app.session(session).unwrap().messages.is_empty(), "nothing was sent");
        assert_eq!(app.views[&session].attachments.len(), 1, "the image stays in the draft");
    }

    #[test]
    fn a_draft_takes_eight_images_and_removing_one_moves_the_rest_up() {
        use krampsta_agent::{MockCatalog, MockConfig};

        let mut app = KrampstaApp::new(Arc::new(MockCatalog::new(MockConfig::instant())));
        let session = app.selected;
        let images: Vec<_> = (1..=3).map(|n| draft(&ClipboardImage::from_png(png(n, n)).unwrap()).unwrap()).collect();
        app.view_mut(session).attachments = images.clone();
        app.remove_attachment(session, 0);
        let sizes: Vec<_> = app.views[&session].attachments.iter().map(|i| i.thumb.size()).collect();
        assert_eq!(sizes, [(2, 2), (3, 3)], "#2 is #1 now");

        app.view_mut(session).attachments = vec![images[0].clone(); MAX_ATTACHMENTS];
        app.attach_image(session, ClipboardImage::from_png(png(4, 4)).unwrap());
        assert_eq!(app.notice.as_deref(), Some(TOO_MANY));
        assert_eq!(app.views[&session].attaching, 0, "nothing more is read");
    }

    #[test]
    fn a_pasted_image_is_checked_by_its_header_before_decoding() {
        // Only the header: 30 megapixels never get allocated.
        let header = [&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &6000u32.to_be_bytes(), &5000u32.to_be_bytes()].concat();
        let image = ClipboardImage::from_png(header).unwrap();
        assert_eq!(check_size(&image), Err(TOO_LARGE));
        let image = ClipboardImage::from_png(png(8, 8)).unwrap();
        let draft = draft(&image).unwrap();
        assert_eq!(STANDARD.decode(draft.png.as_bytes()).unwrap(), image.png());
    }

    #[test]
    fn a_dropped_jpeg_becomes_a_png_attachment() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("photo.jpg");
        image::RgbImage::from_pixel(64, 48, image::Rgb([200, 40, 40])).save(&path).unwrap();
        let attached = draft_file(&path).unwrap();
        let png = STANDARD.decode(attached.png.as_bytes()).unwrap();
        assert!(png.starts_with(b"\x89PNG"), "sent as PNG, as providers take it");
        assert_eq!(attached.thumb.size(), (64, 48));
        std::fs::write(dir.path().join("fake.jpg"), b"not a picture").unwrap();
        assert!(draft_file(&dir.path().join("fake.jpg")).is_err());
    }
}
