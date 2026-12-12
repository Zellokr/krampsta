//! The keys of the elements that tests and scripts look for.

pub const OPEN_EXPORT: &str = "open-export";
pub const EXPORT: &str = "export";
pub const EXPORT_FILTER: &str = "export-filter";
pub const EXPORT_ERROR: &str = "export-error";
pub const EXPORT_CANCEL: &str = "export-cancel";
pub const EXPORT_START: &str = "export-start";

/// The row of the photo `id` in the export dialog.
pub fn export_row(id: u32) -> String {
    format!("export-row-{id}")
}

/// The name in that row.
pub fn export_name(id: u32) -> String {
    format!("export-name-{id}")
}

/// The size of the file, in that row.
pub fn export_size(id: u32) -> String {
    format!("export-size-{id}")
}
