//! `krampsta-server`: Krampsta's agents on a machine with no window, followed from the app on
//! another (`docs/remote.md`). `run` owns the account's sessions ([`hub`]) and takes connections
//! on its own machine ([`endpoint`]); `stdio` is the [`bridge`] `ssh` runs to reach it.

pub mod bridge;
pub mod endpoint;
mod folders;
pub mod hub;
pub mod log;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::channel;

use krampsta_agent::{EngineCatalog, ProjectOpener, SessionStore};

/// The server's folder when none is given: its history and `endpoint.json`.
pub fn default_dir() -> Option<PathBuf> {
    dirs::data_local_dir().map(|d| d.join("krampsta").join("server"))
}

/// Runs the server of `dir` until it is killed: its hub on this thread, its endpoint beside.
pub fn serve(
    dir: &Path,
    catalog: Arc<dyn EngineCatalog>,
    store: Arc<dyn SessionStore>,
    opener: Arc<dyn ProjectOpener>,
) -> std::io::Result<()> {
    let (inputs, received) = channel();
    let hub = hub::Hub::new(catalog, store, opener, inputs.clone());
    endpoint::listen(dir, inputs)?;
    hub.run(&received);
    Ok(())
}
