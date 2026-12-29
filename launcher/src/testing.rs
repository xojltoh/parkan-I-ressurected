//! Miniature game folders for tests.

use crate::import::{self, Source};
use crate::layout::Layout;
use anyhow::Result;
use std::fs;
use tempfile::TempDir;

pub struct Fixture {
    dir: TempDir,
    pub layout: Layout,
}

impl Fixture {
    /// English and Russian source folders; `layout` is not created yet.
    pub fn new() -> Result<Self> {
        let dir = tempfile::tempdir()?;
        let layout = Layout::new(dir.path().join("game"));
        let fixture = Self { dir, layout };
        for (id, language, voice, manual) in [
            ("en", "english", "SPVOICE.LIB", "MANUAL.pdf"),
            ("ru", "russian", "SPVOICR.LIB", "manual.PDF"),
        ] {
            let root = fixture.source(id).dir;
            fs::create_dir_all(root.join("MUSIC"))?;
            for (rel, text) in [
                ("PARKAN.EXE", format!("exe {id}")),
                (voice, format!("voice {id}")),
                (manual, format!("manual {id}")),
                ("BIN.LIB", "bin".to_owned()),
                ("MUSIC/Track02.ogg", "ogg".to_owned()),
                ("GAME1.SAV", format!("save {id}")),
                ("unins000.exe", format!("uninstaller {id}")),
                ("goggame-1.info", format!(r#"{{"language": "{language}"}}"#)),
            ] {
                fs::write(root.join(rel), text)?;
            }
        }
        Ok(fixture)
    }

    /// A managed installation with `en` active and `ru` stashed.
    pub fn imported() -> Result<Self> {
        let fixture = Self::new()?;
        import::create(&fixture.layout.root, &[fixture.source("en"), fixture.source("ru")])?;
        Ok(fixture)
    }

    pub fn source(&self, id: &str) -> Source {
        Source {
            locale: id.to_owned(),
            dir: self.dir.path().canonicalize().expect("temporary folder exists").join(id),
        }
    }
}

pub fn read(layout: &Layout, rel: &str) -> Result<String> {
    Ok(fs::read_to_string(layout.file(rel)?)?)
}
