//! Looks at a finished conversion for signs that it went wrong, so the
//! reader is told which books to check instead of finding out on page 80.

use crate::ir::{Block, Document};

/// How much an issue matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    /// Worth a look; most of the book is fine.
    Check,
    /// The book is probably not usable as it is.
    Poor,
}

/// Overall verdict on a converted book.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quality {
    Good,
    Check,
    Poor,
}

impl Quality {
    pub fn as_str(self) -> &'static str {
        match self {
            Quality::Good => "good",
            Quality::Check => "check",
            Quality::Poor => "poor",
        }
    }
}

/// One thing that did not convert cleanly.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Issue {
    /// Stable name of the kind of problem, e.g. `scan` or `spaces`.
    pub code: &'static str,
    pub severity: Severity,
    /// Plain-language description.
    pub message: String,
}

impl Issue {
    pub fn check(code: &'static str, message: impl Into<String>) -> Issue {
        Issue {
            code,
            severity: Severity::Check,
            message: message.into(),
        }
    }
    pub fn poor(code: &'static str, message: impl Into<String>) -> Issue {
        Issue {
            code,
            severity: Severity::Poor,
            message: message.into(),
        }
    }
}

pub fn quality(issues: &[Issue]) -> Quality {
    match issues.iter().map(|i| i.severity).max() {
        None => Quality::Good,
        Some(Severity::Check) => Quality::Check,
        Some(Severity::Poor) => Quality::Poor,
    }
}

/// What layout analysis knows about the source that the document no longer
/// shows.
#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub pages: usize,
    /// Letters and digits on the pages, page furniture not counted.
    pub source_letters: usize,
    /// Pages (counted from 1) with drawn shapes that are neither pictures
    /// nor tables.
    pub drawing_pages: Vec<usize>,
}

/// "3, 7 and 12", shortened after eight entries.
fn page_list(pages: &[usize]) -> String {
    let shown: Vec<String> = pages.iter().take(8).map(|p| p.to_string()).collect();
    let rest = pages.len().saturating_sub(shown.len());
    match (shown.len(), rest) {
        (_, r) if r > 0 => format!("{} and {r} more", shown.join(", ")),
        (1, _) => shown[0].clone(),
        (n, _) => format!("{} and {}", shown[..n - 1].join(", "), shown[n - 1]),
    }
}

/// Scripts written without spaces between words, where word statistics
/// say nothing.
fn unspaced(c: char) -> bool {
    matches!(c as u32,
        0x0e00..=0x0eff      // Thai, Lao
        | 0x0f00..=0x0fff    // Tibetan
        | 0x1000..=0x109f    // Myanmar
        | 0x1780..=0x17ff    // Khmer
        | 0x3000..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff
        | 0xff00..=0xffef | 0x20000..=0x2ffff)
}

fn is_math(c: char) -> bool {
    matches!(c as u32,
        0x2200..=0x22ff      // operators: sum, integral, element of
        | 0x27c0..=0x27ef | 0x2980..=0x2aff
        | 0x1d400..=0x1d7ff) // mathematical letters
        || matches!(c, '\u{b1}' | '\u{d7}' | '\u{f7}' | '\u{221a}')
}

/// Checks that only need the finished document and a few facts about the
/// source.
pub fn assess(doc: &Document, facts: &Facts) -> Vec<Issue> {
    let mut issues = Vec::new();

    let mut paragraphs: Vec<String> = Vec::new();
    let mut headings = 0usize;
    let mut all = String::new();
    for b in &doc.blocks {
        let t = b.text();
        match b {
            Block::Paragraph { .. } => paragraphs.push(t.clone()),
            Block::Heading { .. } => headings += 1,
            _ => {}
        }
        all.push_str(&t);
        all.push('\n');
    }
    for n in &doc.notes {
        for i in &n.inlines {
            all.push_str(&i.text);
        }
        all.push('\n');
    }
    let letters = all.chars().filter(|c| c.is_alphanumeric()).count();
    // --- characters that were decoded wrongly --------------------------------
    // Western accents and symbols standing between Chinese or Japanese
    // characters are never meant: they are what is left of a character
    // the PDF's font describes in a way that could not be read.
    let cs: Vec<char> = all.chars().collect();
    let east = |c: char| matches!(c as u32, 0x3040..=0x30ff | 0x3400..=0x9fff);
    let stray = cs
        .windows(3)
        .filter(|w| {
            matches!(w[1] as u32, 0xa1..=0xff | 0x2022)
                && (east(w[0]) || matches!(w[0] as u32, 0xa1..=0xff))
                && (east(w[2]) || matches!(w[2] as u32, 0xa1..=0xff | 0x20))
        })
        .count();
    if stray >= 2 && cs.iter().filter(|c| east(**c)).count() * 2 > letters {
        issues.push(Issue::check(
            "garbled",
            "Some characters could not be read correctly and show as stray symbols.",
        ));
    }

    if letters < 200 {
        // Too little text to judge; scans and empty files are reported
        // by layout analysis itself.
        return issues;
    }

    // --- text that went missing ---------------------------------------------
    if facts.source_letters >= 400 && letters * 100 < facts.source_letters * 85 {
        let lost = 100 - letters * 100 / facts.source_letters;
        let msg = format!("About {lost} % of the text on the pages did not make it into the book.");
        issues.push(if lost >= 50 {
            Issue::poor("missing-text", msg)
        } else {
            Issue::check("missing-text", msg)
        });
    }

    // --- words -----------------------------------------------------------------
    let words: Vec<&str> = all
        .split_whitespace()
        .filter(|w| w.chars().any(|c| c.is_alphabetic()) && !w.chars().any(unspaced))
        .collect();
    if words.len() >= 30 {
        let long = words
            .iter()
            .filter(|w| {
                w.chars().filter(|c| c.is_alphabetic()).count() > 30
                    && !w.contains(['/', '.', '_', '-', '@', '\\'])
            })
            .count();
        let mean = words.iter().map(|w| w.chars().count()).sum::<usize>() / words.len();
        if long * 50 > words.len() || mean > 15 {
            issues.push(Issue::check(
                "spaces",
                "Many words run together: the spaces between words could not be recovered everywhere.",
            ));
        }
        let single = words
            .iter()
            .filter(|w| w.chars().filter(|c| c.is_alphabetic()).count() == 1)
            .count();
        if single * 5 > words.len() * 2 {
            issues.push(Issue::check(
                "spaced-letters",
                "Many words are broken into single letters.",
            ));
        }
        // Fake bold drawn by printing every letter twice.
        let doubled = words
            .iter()
            .filter(|w| {
                let c: Vec<char> = w.chars().filter(|c| c.is_alphabetic()).collect();
                c.len() >= 6 && c.len() % 2 == 0 && c.chunks(2).all(|p| p[0] == p[1])
            })
            .count();
        if doubled >= 5 && doubled * 50 > words.len() {
            issues.push(Issue::check(
                "doubled",
                "Some text is doubled, letter by letter (the PDF draws it twice to make it bold).",
            ));
        }
    }

    // --- paragraphs --------------------------------------------------------------
    let prose: Vec<&String> = paragraphs
        .iter()
        .filter(|p| p.chars().any(|c| c.is_alphabetic()) && !p.chars().any(unspaced))
        .collect();
    if prose.len() >= 40 {
        let mut lengths: Vec<usize> = prose.iter().map(|p| p.chars().count()).collect();
        lengths.sort_unstable();
        let median = lengths[lengths.len() / 2];
        let open = prose
            .iter()
            .filter(|p| {
                !p.trim_end().ends_with([
                    '.', '!', '?', ':', ';', '"', '\u{201d}', '\u{bb}', ')', '\u{2026}',
                ])
            })
            .count();
        if median < 90 && open * 2 > prose.len() {
            issues.push(Issue::check(
                "paragraphs",
                "Most paragraphs are a single line that stops mid-sentence: lines may not have been joined into paragraphs.",
            ));
        }
    }

    // --- structure -----------------------------------------------------------------
    if headings == 0 && facts.pages >= 10 {
        issues.push(Issue::check(
            "no-headings",
            "No chapter headings were found, so the book has no contents list. You can mark headings in Review.",
        ));
    }

    // --- content that is not carried over ---------------------------------------------
    let math = all.chars().filter(|c| is_math(*c)).count();
    if math >= 25 && math * 400 > letters {
        issues.push(Issue::check(
            "formulas",
            "This PDF contains formulas. They are not reconstructed and may read out of order.",
        ));
    }
    if !facts.drawing_pages.is_empty() {
        let many = facts.drawing_pages.len() > 1;
        issues.push(Issue::check(
            "drawings",
            format!(
                "Page{} {} contain{} drawings (charts or diagrams) that are not carried over.",
                if many { "s" } else { "" },
                page_list(&facts.drawing_pages),
                if many { "" } else { "s" },
            ),
        ));
    }
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_lists_read_naturally() {
        assert_eq!(page_list(&[4]), "4");
        assert_eq!(page_list(&[4, 9]), "4 and 9");
        assert_eq!(page_list(&[1, 2, 3]), "1, 2 and 3");
        assert_eq!(
            page_list(&(1..=11).collect::<Vec<_>>()),
            "1, 2, 3, 4, 5, 6, 7, 8 and 3 more"
        );
    }

    #[test]
    fn the_worst_issue_decides() {
        assert_eq!(quality(&[]), Quality::Good);
        assert_eq!(quality(&[Issue::check("a", "")]), Quality::Check);
        assert_eq!(
            quality(&[Issue::check("a", ""), Issue::poor("b", "")]),
            Quality::Poor
        );
    }
}
