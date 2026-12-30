//! What is new, as written for a release: a little of Markdown, as text.

#[derive(Debug, PartialEq, Eq)]
pub enum Line {
    Heading(String),
    Item(String),
    Text(String),
}

/// The part in a language, if the notes have a title for each; else all.
pub fn lines(notes: &str, is_russian: bool) -> Vec<Line> {
    let title = if is_russian { "# Русский" } else { "# English" };
    let mut parts = notes.lines().skip_while(|line| line.trim_end() != title).peekable();
    if parts.next().is_some() {
        read(parts.take_while(|line| !line.starts_with("# ")))
    } else {
        read(notes.lines())
    }
}

fn read<'a>(notes: impl Iterator<Item = &'a str>) -> Vec<Line> {
    let mut lines: Vec<Line> = Vec::new();
    // Whether the next line belongs to the same paragraph.
    let mut is_open = false;
    for line in notes {
        let line = line.trim();
        let heading = line.trim_start_matches('#');
        let item = ["- ", "* ", "+ "].iter().find_map(|mark| line.strip_prefix(mark));
        if line.is_empty() {
            is_open = false;
        } else if heading.len() < line.len() && heading.starts_with(' ') {
            lines.push(Line::Heading(plain(heading.trim())));
            is_open = false;
        } else if let Some(item) = item {
            lines.push(Line::Item(plain(item)));
            is_open = true;
        } else if let Some(Line::Item(last) | Line::Text(last)) =
            lines.last_mut().filter(|_| is_open)
        {
            last.push(' ');
            last.push_str(&plain(line));
        } else {
            lines.push(Line::Text(plain(line)));
            is_open = true;
        }
    }
    lines
}

/// Without emphasis; of links and pictures only the text stays.
fn plain(line: &str) -> String {
    let mut text = line.replace("**", "").replace('`', "");
    while let Some(middle) = text.find("](") {
        let Some(start) = text[..middle].rfind('[') else { break };
        let Some(end) = text[middle..].find(')') else { break };
        let label = text[start + 1..middle].to_owned();
        let start = if text[..start].ends_with('!') { start - 1 } else { start };
        text.replace_range(start..=middle + end, &label);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_read() {
        let text =
            "## Guns\n\nThe **gun**\nshoots, see [this](https://x.y/z).\n- One\n  more\n- Two\n";
        let heading = |text: &str| Line::Heading(text.to_owned());
        let item = |text: &str| Line::Item(text.to_owned());
        let expected = [
            heading("Guns"),
            Line::Text("The gun shoots, see this.".to_owned()),
            item("One more"),
            item("Two"),
        ];
        assert_eq!(lines(text, true), expected);
        assert_eq!(plain("![x](y) ](z) [a"), "x ](z) [a");
    }

    #[test]
    fn each_language_has_its_part() {
        let text = "# Русский\n\nПушка\n\n# English\n\n## New\n\nGun\n";
        assert_eq!(lines(text, true), [Line::Text("Пушка".to_owned())]);
        let english = [Line::Heading("New".to_owned()), Line::Text("Gun".to_owned())];
        assert_eq!(lines(text, false), english);
    }
}
