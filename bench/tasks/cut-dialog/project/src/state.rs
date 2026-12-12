//! What the app knows and does, apart from how it looks.

use rune::TextEdit;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Photo {
    pub id: u32,
    pub name: String,
    pub kilobytes: u32,
    pub chosen: bool,
}

/// The export dialog, while it is open.
#[derive(Debug, Default)]
pub struct Export {
    /// What is typed to find a photo.
    pub filter: TextEdit,
    /// The active row, counted among those that match.
    pub active: usize,
    /// Why the last try didn't work.
    pub error: Option<String>,
}

#[derive(Debug, Default)]
pub struct App {
    pub photos: Vec<Photo>,
    pub export: Option<Export>,
    /// Photos exported so far.
    pub exported: usize,
    /// Takes what is typed as the dialog closes, which shows nowhere.
    pub(crate) spare: TextEdit,
}

impl App {
    /// An app with photos named `names`, all of them chosen.
    pub fn with_photos(names: &[&str]) -> App {
        let photo = |(i, name): (usize, &&str)| {
            let id = u32::try_from(i).unwrap_or(u32::MAX);
            Photo { id, name: (*name).to_owned(), kilobytes: 2400 + id * 617 % 5000, chosen: true }
        };
        App { photos: names.iter().enumerate().map(photo).collect(), ..App::default() }
    }

    pub fn sample() -> App {
        App::with_photos(&[
            "Arrival.jpg",
            "Boats at the pier.jpg",
            "Breakfast.jpg",
            "Cathedral, north door.jpg",
            "Clouds over the bay, seen from the upper deck of the ferry a little before the storm reached us.jpg",
            "Fish market.jpg",
            "Harbour at night.jpg",
            "Lighthouse.jpg",
            "Old town.jpg",
            "Sunset.jpg",
            "The long stairs.jpg",
            "Tram 28.jpg",
        ])
    }

    pub fn open_export(&mut self) {
        self.export = Some(Export::default());
    }

    pub fn close_export(&mut self) {
        self.export = None;
    }

    pub fn export_failed(&mut self, why: &str) {
        if let Some(export) = &mut self.export {
            export.error = Some(why.to_owned());
        }
    }

    /// The photos whose name has what is typed, in their order.
    pub fn matching(&self) -> Vec<&Photo> {
        let filter = self.export.as_ref().map(|e| e.filter.text.to_lowercase()).unwrap_or_default();
        self.photos.iter().filter(|p| p.name.to_lowercase().contains(&filter)).collect()
    }

    /// Goes `by` rows down (up, if negative), round from one end to the other.
    pub fn move_active(&mut self, by: isize) {
        let rows = self.matching().len();
        if let Some(export) = &mut self.export
            && rows > 0
        {
            export.active = (export.active.min(rows - 1) + rows).saturating_add_signed(by) % rows;
        }
    }

    /// The photo of the active row.
    pub fn active(&self) -> Option<u32> {
        let active = self.export.as_ref()?.active;
        self.matching().get(active).map(|p| p.id)
    }

    /// Chooses the photo `id`, or leaves it out.
    pub fn toggle(&mut self, id: u32) {
        if let Some(photo) = self.photos.iter_mut().find(|p| p.id == id) {
            photo.chosen = !photo.chosen;
        }
    }

    pub fn start_export(&mut self) {
        self.exported += self.photos.iter().filter(|p| p.chosen).count();
        self.export = None;
    }
}
