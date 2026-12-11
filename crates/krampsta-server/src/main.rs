//! `krampsta-server run` keeps the account's sessions and runs their agents; `krampsta-server
//! stdio` connects to it (starting it if needed) for `ssh`. See `docs/remote.md`.

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use krampsta_agent::EngineCatalog;

const USAGE: &str = "\
krampsta-server: Krampsta's agents on this machine, for the app on another.

Usage:
  krampsta-server run [--data DIR]     keep the sessions and run their agents
  krampsta-server stdio [--data DIR]   connect to it (starting it if needed), for ssh
  krampsta-server --version

DIR: where the sessions and the server's address are kept (by default, the
account's data folder, under krampsta/server).";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = match args.iter().position(|a| a == "--data") {
        Some(at) => match args.get(at + 1) {
            Some(dir) => Some(PathBuf::from(dir)),
            None => return usage("--data needs a folder"),
        },
        None => None,
    };
    let Some(dir) = data.or_else(krampsta_server::default_dir) else {
        return usage("this system has no data folder: give one with --data");
    };
    match args.first().map(String::as_str) {
        Some("run") => run(dir),
        Some("stdio") => match krampsta_server::bridge::run(&dir) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                krampsta_server::bridge::fail(&e);
                ExitCode::FAILURE
            }
        },
        Some("--version") => {
            println!("krampsta-server {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("--help" | "-h") => {
            println!("{USAGE}");
            ExitCode::SUCCESS
        }
        _ => usage("say run or stdio"),
    }
}

fn run(dir: PathBuf) -> ExitCode {
    if let Err(e) = std::fs::create_dir_all(&dir).and_then(|()| krampsta_server::log::to_folder(&dir)) {
        eprintln!("krampsta-server: {} can't be used: {e}", dir.display());
        return ExitCode::FAILURE;
    }
    // One server per folder: a second one would fight the first over its history.
    if krampsta_server::bridge::connect(&dir).is_some() {
        krampsta_server::log::say(format_args!("one is already running for {}", dir.display()));
        return ExitCode::SUCCESS;
    }
    let store = match krampsta_store::FileStore::open(dir.join("history")) {
        Ok(store) => Arc::new(store),
        Err(e) => {
            krampsta_server::log::say(&e);
            return ExitCode::FAILURE;
        }
    };
    let catalog: Arc<dyn EngineCatalog> = match krampsta_providers::Catalog::from_env() {
        Ok(catalog) => Arc::new(catalog),
        Err(e) => {
            krampsta_server::log::say(&e);
            return ExitCode::FAILURE;
        }
    };
    krampsta_server::log::say(format_args!("{} on {}", env!("CARGO_PKG_VERSION"), dir.display()));
    match krampsta_server::serve(&dir, catalog, store, Arc::new(krampsta_tools::WorkspaceOpener)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            krampsta_server::log::say(format_args!("it can't listen: {e}"));
            ExitCode::FAILURE
        }
    }
}

fn usage(problem: &str) -> ExitCode {
    eprintln!("krampsta-server: {problem}\n\n{USAGE}");
    ExitCode::FAILURE
}
