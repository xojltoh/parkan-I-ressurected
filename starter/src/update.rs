//! Looks for a new version while the window is already there.

use crate::install::Versions;
use crate::play;
use crate::release::{Release, Source, Version, newer};
use crate::settings;
use anyhow::{Result, ensure};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

/// Releases that were read, for days without a network.
const CACHE: &str = "releases.json";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Looking,
    Latest,
    Loading {
        version: Version,
        done: u64,
        size: u64,
    },
    /// The launcher of the new version is there, but not open yet.
    Ready(PathBuf),
    /// It is open, and this one is not needed any more.
    Replaced,
    Failed(String),
}

pub struct State {
    pub status: Status,
    pub releases: Vec<Release>,
}

/// What the other thread has found so far.
#[derive(Clone)]
pub struct Update(Arc<Mutex<State>>);

impl Update {
    /// `wake` is called whenever something has changed.
    pub fn start(user: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let update = Self::new(&user);
        let other = update.clone();
        thread::spawn(move || {
            let result = other.look(&user, &Source::github(), &wake);
            other.finish(result.and_then(|status| match status {
                Status::Ready(program) => {
                    ensure!(play::launcher(&program), "the new version does not start");
                    Ok(Status::Replaced)
                }
                status => Ok(status),
            }));
            wake();
        });
        update
    }

    pub fn new(user: &Path) -> Self {
        // It is only read again when it is damaged.
        let releases = settings::read(user, CACHE).ok().flatten().unwrap_or_default();
        Self(Arc::new(Mutex::new(State { status: Status::Looking, releases })))
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn finish(&self, result: Result<Status>) {
        self.state().status = result.unwrap_or_else(|error| Status::Failed(format!("{error:#}")));
    }

    fn look(&self, user: &Path, source: &Source, wake: &impl Fn()) -> Result<Status> {
        let releases = source.releases()?;
        settings::write(user, CACHE, &releases)?;
        let package = newer(&releases, Version::own());
        self.state().releases = releases;
        wake();
        let Some(package) = package else { return Ok(Status::Latest) };
        let mut shown = None;
        let program = Versions::new(user).install(source, &package, |done| {
            // Not for each piece.
            let percent = done * 100 / package.size.max(1);
            if shown != Some(percent) {
                shown = Some(percent);
                let (version, size) = (package.version, package.size);
                self.state().status = Status::Loading { version, done, size };
                wake();
            }
        })?;
        Ok(Status::Ready(program))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_network_the_old_news_stay() -> Result<()> {
        let user = tempfile::tempdir()?;
        let news = r#"[{ "tag_name": "v0.1.0", "body": "Old news" }]"#;
        std::fs::write(user.path().join(CACHE), news)?;
        let update = Update::new(user.path());
        // Nobody listens there.
        let result = update.look(user.path(), &Source::local("http://127.0.0.1:1"), &|| {});
        update.finish(result);
        let state = update.state();
        assert!(matches!(state.status, Status::Failed(_)), "{:?}", state.status);
        assert_eq!(state.releases[0].body.as_deref(), Some("Old news"));
        Ok(())
    }
}
