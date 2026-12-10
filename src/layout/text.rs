//! Text reconstruction: glyph lines -> styled text, line joining and
//! dehyphenation, and the small pattern matchers the layout passes share.

use super::geometry::{G, Line};
use crate::ir::Inline;
use std::collections::HashSet;
use unicode_normalization::UnicodeNormalization;

fn expand(ch: char, out: &mut String) {
    match ch {
        '\u{fb00}' => out.push_str("ff"),
        '\u{fb01}' => out.push_str("fi"),
        '\u{fb02}' => out.push_str("fl"),
        '\u{fb03}' => out.push_str("ffi"),
        '\u{fb04}' => out.push_str("ffl"),
        '\u{fb05}' | '\u{fb06}' => out.push_str("st"),
        // Arabic and Hebrew letters stored in the shape they are drawn in.
        '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}' => {
            use unicode_normalization::UnicodeNormalization;
            out.extend(std::iter::once(ch).nfkc());
        }
        // Characters XML 1.0 cannot carry.
        '\u{fffe}' | '\u{ffff}' => {}
        c if c.is_control() => {}
        c => out.push(c),
    }
}

/// Should a space be inserted before `g`, which follows `p` on a line?
fn gap_is_space(p: &G, g: &G) -> bool {
    if g.space_before {
        return true;
    }
    let size = p.size.max(g.size);
    g.x - p.right() > 0.2 * size
}

/// Styled text of one line. `plain_weight` drops bold (used for headings).
pub fn line_inlines(line: &Line) -> Vec<Inline> {
    fn weight(i: &Inline) -> u8 {
        // Spaces go to the plainer of two neighbouring runs, never into a
        // superscript or subscript.
        (i.sup || i.sub) as u8 * 4 + i.mono as u8 * 2 + (i.bold || i.italic) as u8
    }
    let mut out: Vec<Inline> = Vec::new();
    let mut prev: Option<&G> = None;
    for g in &line.gs {
        let mut run = Inline {
            text: String::new(),
            bold: g.bold,
            italic: g.italic,
            mono: g.mono,
            sup: g.sup,
            sub: g.sub,
            note: (g.note > 0).then(|| format!("fn{}", g.note)),
        };
        let space = prev.is_some_and(|p| gap_is_space(p, g));
        match out.last_mut() {
            Some(last) if last.same_style(&run) => {
                if space && !last.text.ends_with(' ') {
                    last.text.push(' ');
                }
                expand(g.ch, &mut last.text);
            }
            Some(last) => {
                if space {
                    if weight(last) <= weight(&run) {
                        if !last.text.ends_with(' ') {
                            last.text.push(' ');
                        }
                    } else {
                        run.text.push(' ');
                    }
                }
                expand(g.ch, &mut run.text);
                out.push(run);
            }
            None => {
                expand(g.ch, &mut run.text);
                out.push(run);
            }
        }
        prev = Some(g);
    }
    out.retain(|i| !i.text.is_empty());
    out
}

pub fn line_text(line: &Line) -> String {
    line_inlines(line).iter().map(|i| i.text.as_str()).collect()
}

/// Text of a monospaced line with its inner spacing rebuilt from positions.
pub fn mono_line_text(line: &Line, left: f32) -> String {
    let cw = line
        .gs
        .first()
        .map(|g| if g.w > 0.0 { g.w } else { 0.6 * g.size })
        .unwrap_or(6.0)
        .max(0.5);
    let mut s = String::new();
    let indent = ((line.x0 - left) / cw).round().clamp(0.0, 200.0) as usize;
    s.extend(std::iter::repeat_n(' ', indent));
    let mut prev: Option<&G> = None;
    for g in &line.gs {
        if let Some(p) = prev {
            let n = ((g.x - p.right()) / cw).round() as i32;
            let n = if n < 1 && g.space_before {
                1
            } else {
                n.clamp(0, 200)
            };
            s.extend(std::iter::repeat_n(' ', n as usize));
        }
        expand(g.ch, &mut s);
        prev = Some(g);
    }
    s
}

/// Width of the first word of a line (what would have had to fit on the
/// previous line for the two to belong to different paragraphs).
pub fn first_word_width(line: &Line) -> f32 {
    let mut end = line.x0;
    let mut prev: Option<&G> = None;
    for g in &line.gs {
        if let Some(p) = prev {
            if gap_is_space(p, g) {
                break;
            }
        }
        end = g.right();
        prev = Some(g);
    }
    end - line.x0
}

fn is_hyphen(c: char) -> bool {
    matches!(c, '-' | '\u{2010}' | '\u{ad}')
}

/// Words seen inside lines, used to decide how to rejoin hyphenated words.
#[derive(Default)]
pub struct Vocabulary {
    words: HashSet<String>,
}

impl Vocabulary {
    /// Record a line. The last token is skipped when the line ends in a
    /// hyphen, because that is exactly the ambiguous case.
    pub fn add_line(&mut self, text: &str) {
        let t = text.trim_end();
        let ends_hyphen = t.chars().last().is_some_and(is_hyphen);
        let tokens: Vec<&str> = t
            .split(|c: char| !(c.is_alphanumeric() || c == '-' || c == '\'' || c == '\u{2019}'))
            .collect();
        let n = tokens.len();
        for (i, tok) in tokens.into_iter().enumerate() {
            let tok = tok.trim_matches(|c| c == '-' || c == '\'' || c == '\u{2019}');
            if tok.is_empty() || (ends_hyphen && i + 1 == n) {
                continue;
            }
            self.words.insert(tok.to_lowercase());
        }
    }
    fn has(&self, w: &str) -> bool {
        self.words.contains(&w.to_lowercase())
    }
}

fn last_word(s: &str) -> &str {
    let t = s.trim_end_matches(is_hyphen);
    let start = t
        .char_indices()
        .rev()
        .find(|(_, c)| !(c.is_alphanumeric() || *c == '-'))
        .map(|(i, c)| i + c.len_utf8())
        .unwrap_or(0);
    &t[start..]
}

fn first_word(s: &str) -> &str {
    let end = s
        .char_indices()
        .find(|(_, c)| !(c.is_alphanumeric() || *c == '-'))
        .map(|(i, _)| i)
        .unwrap_or(s.len());
    &s[..end]
}

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Join {
    /// Ordinary line break: one space.
    Space,
    /// Hyphenated word: drop the hyphen, no space.
    DropHyphen,
    /// Real compound broken at its hyphen: keep the hyphen, no space.
    KeepHyphen,
    /// Scripts written without spaces (Chinese, Japanese): join directly.
    Direct,
}

use super::lang::spaceless as spaceless_script;

/// How do `prev` (end of one line) and `next` (start of the following) join?
pub fn join_kind(prev: &str, next: &str, vocab: &Vocabulary) -> Join {
    let p = prev.trim_end();
    let Some(last) = p.chars().last() else {
        return Join::Space;
    };
    if !is_hyphen(last) {
        let direct = spaceless_script(last) && next.chars().next().is_some_and(spaceless_script);
        return if direct { Join::Direct } else { Join::Space };
    }
    let before = p[..p.len() - last.len_utf8()].chars().last();
    let Some(first) = next.chars().next() else {
        return Join::Space;
    };
    if !before.is_some_and(|c| c.is_alphabetic()) || !first.is_alphabetic() {
        // "pages 3-" / "- item": not a hyphenated word.
        return if before.is_some_and(|c| c.is_alphanumeric()) && first.is_alphanumeric() {
            Join::KeepHyphen
        } else {
            Join::Space
        };
    }
    if last == '\u{ad}' {
        return Join::DropHyphen;
    }
    let a = last_word(p);
    let b = first_word(next);
    let joined = format!("{a}{b}");
    let hyphenated = format!("{a}-{b}");
    if vocab.has(&hyphenated) {
        return Join::KeepHyphen;
    }
    if vocab.has(&joined) {
        return Join::DropHyphen;
    }
    if first.is_uppercase() {
        // "Jean-" / "Paul", "Baden-" / "Württemberg".
        return Join::KeepHyphen;
    }
    Join::DropHyphen
}

fn push_merged(out: &mut Vec<Inline>, i: Inline) {
    match out.last_mut() {
        Some(last) if last.same_style(&i) => last.text.push_str(&i.text),
        _ => out.push(i),
    }
}

/// Join the lines of one paragraph into flowing text.
pub fn join_lines(lines: &[Vec<Inline>], vocab: &Vocabulary) -> Vec<Inline> {
    let mut out: Vec<Inline> = Vec::new();
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if !out.is_empty() {
            let prev: String = out.iter().map(|i| i.text.as_str()).collect();
            let next: String = line.iter().map(|i| i.text.as_str()).collect();
            match join_kind(&prev, &next, vocab) {
                Join::Space => {
                    let last = out.last_mut().unwrap();
                    if !last.text.ends_with(' ') {
                        last.text.push(' ');
                    }
                }
                Join::DropHyphen => {
                    // Remove trailing spaces and the hyphen itself.
                    while let Some(last) = out.last_mut() {
                        let t = last.text.trim_end().to_string();
                        if t.is_empty() {
                            out.pop();
                            continue;
                        }
                        let mut t = t;
                        t.pop();
                        last.text = t;
                        if last.text.is_empty() {
                            out.pop();
                        }
                        break;
                    }
                }
                Join::KeepHyphen | Join::Direct => {
                    if let Some(last) = out.last_mut() {
                        last.text = last.text.trim_end().to_string();
                    }
                }
            }
        }
        for i in line {
            push_merged(&mut out, i.clone());
        }
    }
    finish(out)
}

/// Final clean-up of a run list: stray soft hyphens, whitespace, NFC.
pub fn finish(mut out: Vec<Inline>) -> Vec<Inline> {
    for i in out.iter_mut() {
        let cleaned: String = i.text.chars().filter(|c| *c != '\u{ad}').collect();
        let mut s = String::with_capacity(cleaned.len());
        let mut last_space = false;
        for c in cleaned.chars() {
            let sp = c == ' ' || c == '\t';
            if sp && last_space {
                continue;
            }
            s.push(if sp { ' ' } else { c });
            last_space = sp;
        }
        i.text = s.nfc().collect();
    }
    if let Some(f) = out.first_mut() {
        f.text = f.text.trim_start().to_string();
    }
    if let Some(l) = out.last_mut() {
        l.text = l.text.trim_end().to_string();
    }
    out.retain(|i| !i.text.is_empty());
    let mut merged: Vec<Inline> = Vec::new();
    for i in out {
        push_merged(&mut merged, i);
    }
    merged
}

// ---------------------------------------------------------------------------
// Patterns
// ---------------------------------------------------------------------------

const BULLETS: &[char] = &[
    '\u{2022}', '\u{25e6}', '\u{25aa}', '\u{25ab}', '\u{25a0}', '\u{25a1}', '\u{25cf}', '\u{25cb}',
    '\u{2023}', '\u{2043}', '\u{2219}', '\u{b7}', '\u{27a2}', '\u{2794}', '\u{2192}', '\u{25b6}',
    '\u{25b8}', '\u{2713}',
];

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Label {
    Bullet,
    Number(u32),
}

/// A list label at the start of `text`, with the byte length to strip.
pub fn list_label(text: &str) -> Option<(Label, usize)> {
    let mut chars = text.char_indices();
    let (_, c) = chars.next()?;
    if BULLETS.contains(&c)
        || ((c == '-' || c == '\u{2013}' || c == '*') && text[c.len_utf8()..].starts_with(' '))
    {
        let rest = &text[c.len_utf8()..];
        if rest.is_empty() {
            return None;
        }
        let ws = rest.len() - rest.trim_start().len();
        if ws == 0 && !BULLETS.contains(&c) {
            return None;
        }
        return Some((Label::Bullet, c.len_utf8() + ws));
    }
    let open = c == '(';
    let digits_start = if open { 1 } else { 0 };
    let digits: String = text[digits_start..]
        .chars()
        .take_while(|c| c.is_ascii_digit())
        .collect();
    if digits.is_empty() || digits.len() > 3 {
        return None;
    }
    let after = &text[digits_start + digits.len()..];
    let mut it = after.chars();
    let closer = it.next()?;
    if !(closer == '.' || closer == ')') || (open && closer != ')') {
        return None;
    }
    let rest = &after[1..];
    if !rest.starts_with(' ') {
        return None;
    }
    let ws = rest.len() - rest.trim_start().len();
    Some((
        Label::Number(digits.parse().ok()?),
        digits_start + digits.len() + 1 + ws,
    ))
}

/// Remove the first `n` bytes of text from a run list.
pub fn strip_prefix(mut inlines: Vec<Inline>, mut n: usize) -> Vec<Inline> {
    while n > 0 && !inlines.is_empty() {
        let len = inlines[0].text.len();
        if len <= n {
            n -= len;
            inlines.remove(0);
        } else {
            inlines[0].text = inlines[0].text[n..].to_string();
            n = 0;
        }
    }
    inlines
}

/// Small Roman numerals as used for front-matter page numbers (i .. lxxxix).
fn is_roman(s: &str) -> bool {
    let s = s.to_ascii_lowercase();
    if s.is_empty() || s.len() > 8 || !s.chars().all(|c| "ivxl".contains(c)) {
        return false;
    }
    (1..90u32).any(|n| {
        let mut out = String::new();
        let mut n = n;
        for (v, r) in [
            (50, "l"),
            (40, "xl"),
            (10, "x"),
            (9, "ix"),
            (5, "v"),
            (4, "iv"),
            (1, "i"),
        ] {
            while n >= v {
                out.push_str(r);
                n -= v;
            }
        }
        out == s
    })
}

/// Is this line nothing but a page number ("12", "- 12 -", "Page 3 of 9", "xiv")?
pub fn is_page_number(text: &str) -> bool {
    let t = text.trim().to_lowercase();
    let t = t.trim_matches(|c: char| {
        c == '-' || c == '\u{2013}' || c == '\u{2014}' || c == '|' || c.is_whitespace()
    });
    if t.is_empty() || t.len() > 24 {
        return false;
    }
    let words: Vec<&str> = t.split_whitespace().collect();
    let numeric = |w: &str| !w.is_empty() && w.len() <= 5 && w.chars().all(|c| c.is_ascii_digit());
    match words.as_slice() {
        [w] => numeric(w) || is_roman(w),
        [p, w] => matches!(*p, "page" | "seite" | "p." | "s." | "pagina" | "página") && numeric(w),
        [a, sep, b] => numeric(a) && matches!(*sep, "/" | "of" | "von" | "de") && numeric(b),
        [p, a, sep, b] => {
            matches!(*p, "page" | "seite")
                && numeric(a)
                && matches!(*sep, "/" | "of" | "von")
                && numeric(b)
        }
        _ => false,
    }
}

/// Key used to recognise the same running header on different pages.
pub fn furniture_key(text: &str) -> String {
    let mut s = String::new();
    let mut last_digit = false;
    for c in text.trim().chars() {
        if c.is_ascii_digit() {
            if !last_digit {
                s.push('#');
            }
            last_digit = true;
        } else {
            last_digit = false;
            if !c.is_whitespace() {
                s.extend(c.to_lowercase());
            }
        }
    }
    s
}

/// Letters and digits only, lower-cased: for matching bookmark titles to headings.
pub fn match_key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn ends_sentence(text: &str) -> bool {
    let t = text
        .trim_end()
        .trim_end_matches(['"', '\'', '\u{201d}', '\u{2019}', '\u{bb}', ')', ']']);
    t.chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | ':' | '\u{2026}'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vocab(lines: &[&str]) -> Vocabulary {
        let mut v = Vocabulary::default();
        for l in lines {
            v.add_line(l);
        }
        v
    }

    #[test]
    fn hyphen_joins() {
        let v = vocab(&["a well-known fact", "the conversion works"]);
        assert_eq!(join_kind("the con-", "version of", &v), Join::DropHyphen);
        assert_eq!(join_kind("a well-", "known fact", &v), Join::KeepHyphen);
        assert_eq!(join_kind("unknown hy-", "phenation", &v), Join::DropHyphen);
        assert_eq!(join_kind("Jean-", "Paul said", &v), Join::KeepHyphen);
        assert_eq!(join_kind("no hyphen", "here", &v), Join::Space);
        assert_eq!(join_kind("pages 3-", "5 are", &v), Join::KeepHyphen);
        assert_eq!(join_kind("a dash -", "then text", &v), Join::Space);
        assert_eq!(join_kind("soft\u{ad}", "hyphen", &v), Join::DropHyphen);
        assert_eq!(
            join_kind("\u{6e2f}\u{53e3}", "\u{5f88}\u{5b89}\u{9759}", &v),
            Join::Direct
        );
        assert_eq!(join_kind("\u{6e2f}\u{53e3}", "harbour", &v), Join::Space);
    }

    #[test]
    fn vocabulary_ignores_line_final_fragment() {
        let v = vocab(&["the con-"]);
        assert!(!v.has("con"));
        assert!(v.has("the"));
    }

    #[test]
    fn joins_lines_with_styles() {
        let v = Vocabulary::default();
        let bold = Inline {
            text: "impor-".into(),
            bold: true,
            ..Default::default()
        };
        let bold2 = Inline {
            text: "tant".into(),
            bold: true,
            ..Default::default()
        };
        let out = join_lines(
            &[
                vec![Inline::plain("An "), bold],
                vec![bold2, Inline::plain(" point.")],
            ],
            &v,
        );
        let text: String = out.iter().map(|i| i.text.as_str()).collect();
        assert_eq!(text, "An important point.");
        assert_eq!(out.len(), 3);
        assert!(out[1].bold && out[1].text == "important");
    }

    #[test]
    fn labels() {
        assert_eq!(list_label("\u{2022} item"), Some((Label::Bullet, 4)));
        assert_eq!(list_label("- item"), Some((Label::Bullet, 2)));
        assert_eq!(list_label("-item"), None);
        assert_eq!(list_label("12. item"), Some((Label::Number(12), 4)));
        assert_eq!(list_label("(3) item"), Some((Label::Number(3), 4)));
        assert_eq!(list_label("3) item"), Some((Label::Number(3), 3)));
        assert_eq!(list_label("1999. A year"), None);
        assert_eq!(list_label("3.5 percent"), None);
        assert_eq!(list_label("Plain"), None);
    }

    #[test]
    fn page_numbers() {
        for s in [
            "12",
            "- 12 -",
            "\u{2013} 3 \u{2013}",
            "Page 3",
            "Seite 12",
            "3 / 9",
            "Page 3 of 9",
            "xiv",
            "IV",
        ] {
            assert!(is_page_number(s), "{s}");
        }
        for s in [
            "",
            "Chapter 3",
            "12 apples",
            "1999 was a year",
            "mild",
            "mix",
            "ill",
            "3.5",
        ] {
            assert!(!is_page_number(s), "{s}");
        }
    }

    #[test]
    fn furniture_keys_ignore_numbers() {
        assert_eq!(furniture_key("My Book  12"), furniture_key("My Book 7"));
        assert_ne!(furniture_key("Chapter One"), furniture_key("Chapter Two"));
    }

    #[test]
    fn sentence_ends() {
        assert!(ends_sentence("He left."));
        assert!(ends_sentence("\u{201c}Really?\u{201d}"));
        assert!(!ends_sentence("and then"));
        assert!(!ends_sentence("a comma,"));
    }

    #[test]
    fn finish_normalises() {
        let out = finish(vec![Inline::plain("  a\u{ad}b   c\u{308} ")]);
        assert_eq!(out[0].text, "ab c\u{308}".nfc().collect::<String>());
    }
}
