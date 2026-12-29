//! The pilot's manual: `PARKANE.HLP` in English, `PARKANR.HLP` in Russian.

use crate::font::decode;
use anyhow::{Result, ensure};

const MAX_PAGES: usize = 1000;

/// One screen of the manual.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    /// Entry of `HELP.LIB`, which knows its place on the screen.
    pub picture: Option<String>,
    pub lines: Vec<Vec<Run>>,
}

/// Text of one color: 0 is plain, 1 a term, 2 a warning.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub color: u8,
    pub text: String,
}

/// A line with `~` ends a page, one with `%` names a picture, and `$` with a
/// digit changes the color.
pub fn parse(data: &[u8]) -> Result<Vec<Page>> {
    let text = decode(data);
    let mut pages = Vec::new();
    let mut page = Page::default();
    let mut color = 0;
    for line in text.lines() {
        if line.starts_with('~') {
            color = 0;
            pages.push(std::mem::take(&mut page));
        } else if let Some(name) = line.strip_prefix('%') {
            page.picture = Some(name.trim().to_owned());
        } else {
            page.lines.push(runs(line, &mut color));
        }
    }
    pages.push(page);
    pages.retain(|page| page.picture.is_some() || page.lines.iter().any(|line| !line.is_empty()));
    ensure!((1..=MAX_PAGES).contains(&pages.len()), "{} pages", pages.len());
    Ok(pages)
}

fn runs(line: &str, color: &mut u8) -> Vec<Run> {
    let mut runs = Vec::new();
    for (i, mut text) in line.trim_end().split('$').enumerate() {
        if i > 0 {
            let digit = text.chars().next().and_then(|digit| digit.to_digit(10));
            if let Some(digit) = digit {
                *color = u8::try_from(digit).unwrap_or_default();
                text = &text[1..];
            }
        }
        if !text.is_empty() {
            runs.push(Run { color: *color, text: text.to_owned() });
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_pages_with_colors_and_pictures() -> Result<()> {
        let pages = parse(b"~\r\n\r\n  $1Fire$0 now\r\n~\r\n%H_MAIN.NGB\r\n$2Stop\r\n!\r\n~\r\n")?;
        assert_eq!(pages.len(), 2);
        let run = |color, text: &str| Run { color, text: text.to_owned() };
        assert_eq!(pages[0].lines[1], [run(0, "  "), run(1, "Fire"), run(0, " now")]);
        assert_eq!(pages[1].picture.as_deref(), Some("H_MAIN.NGB"));
        // A color goes on until the next one.
        assert_eq!(pages[1].lines, [vec![run(2, "Stop")], vec![run(2, "!")]]);
        Ok(())
    }

    #[test]
    fn rejects_a_file_without_text() {
        assert!(parse(b"~\r\n~\r\n").is_err());
    }
}
