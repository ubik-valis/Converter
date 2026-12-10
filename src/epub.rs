//! EPUB 3 writer (with an NCX so EPUB 2 readers still get a contents list).

use crate::ir::{Block, Document, Inline, TocEntry};
use crate::zip::ZipWriter;
use std::collections::HashMap;
use std::fmt::Write as _;

/// Escape text for XML and drop characters XML 1.0 cannot represent.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' | '\n' | '\r' => o.push(c),
            c if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' => {}
            c => o.push(c),
        }
    }
    o
}

pub(crate) fn inlines(list: &[Inline]) -> String {
    render(list, None)
}

/// Inline markup. With `notes`, footnote markers become links and the ids
/// of the notes they point at are added to it.
fn render(list: &[Inline], mut notes: Option<&mut Vec<String>>) -> String {
    let mut o = String::new();
    for i in list {
        let mut open = String::new();
        let mut close = String::new();
        for (on, tag) in [
            (i.bold, "b"),
            (i.italic, "i"),
            (i.mono, "code"),
            (i.sup, "sup"),
            (i.sub, "sub"),
        ] {
            if on {
                let _ = write!(open, "<{tag}>");
                close.insert_str(0, &format!("</{tag}>"));
            }
        }
        if let (Some(id), Some(seen)) = (&i.note, notes.as_deref_mut()) {
            // Only the first marker of a note is the target of its backlink.
            let back = if seen.contains(id) {
                String::new()
            } else {
                seen.push(id.clone());
                format!(" id=\"ref-{}\"", esc(id))
            };
            let _ = write!(
                open,
                "<a epub:type=\"noteref\" role=\"doc-noteref\" href=\"#{}\"{back}>",
                esc(id)
            );
            close.insert_str(0, "</a>");
        }
        o.push_str(&open);
        o.push_str(&esc(&i.text));
        o.push_str(&close);
    }
    o
}

/// The notes a chapter refers to, as a section for its end.
fn notes_html(doc: &Document, ids: &[String], linked: &[String]) -> String {
    let mut o = String::from("<section epub:type=\"footnotes\" class=\"notes\">\n");
    for id in ids {
        let Some(n) = doc.notes.iter().find(|n| &n.id == id) else {
            continue;
        };
        let label = if linked.contains(id) {
            format!(
                "<a role=\"doc-backlink\" href=\"#ref-{}\">{}</a>",
                esc(id),
                esc(&n.label)
            )
        } else {
            esc(&n.label)
        };
        let _ = writeln!(
            o,
            "<aside id=\"{}\" epub:type=\"footnote\" role=\"doc-footnote\"><p>{label} {}</p></aside>",
            esc(id),
            inlines(&n.inlines)
        );
    }
    o.push_str("</section>\n");
    o
}

/// Markup for a table; `attrs` goes into the opening tag.
pub(crate) fn table_html(header: bool, rows: &[Vec<Vec<Inline>>], attrs: &str) -> String {
    let header = header && rows.len() > 1;
    let mut o = format!("<table{attrs}>\n");
    for (n, row) in rows.iter().enumerate() {
        let cell = if header && n == 0 { "th" } else { "td" };
        if header && n == 0 {
            o.push_str("<thead>\n");
        } else if n == header as usize {
            o.push_str("<tbody>\n");
        }
        o.push_str("<tr>");
        for c in row {
            let scope = if cell == "th" { " scope=\"col\"" } else { "" };
            let _ = write!(o, "<{cell}{scope}>{}</{cell}>", inlines(c));
        }
        o.push_str("</tr>\n");
        if header && n == 0 {
            o.push_str("</thead>\n");
        }
    }
    if !rows.is_empty() {
        o.push_str("</tbody>\n");
    }
    o.push_str("</table>\n");
    o
}

const CSS: &str = "\
body { margin: 0 5%; line-height: 1.45; }
h1, h2, h3, h4, h5, h6 { line-height: 1.2; margin: 1.6em 0 0.6em; text-align: left; page-break-after: avoid; break-after: avoid; -webkit-hyphens: none; hyphens: none; }
h1 { font-size: 1.6em; }
h2 { font-size: 1.35em; }
h3 { font-size: 1.15em; }
h4, h5, h6 { font-size: 1em; }
p { margin: 0 0 0.75em; text-align: left; orphans: 2; widows: 2; }
p.center { text-align: center; }
ul, ol { margin: 0 0 0.75em; padding-left: 1.6em; }
li { margin: 0 0 0.3em; }
pre { margin: 0 0 0.9em; font-size: 0.8em; line-height: 1.3; white-space: pre-wrap; overflow-wrap: break-word; }
code { font-family: monospace; }
sup, sub { font-size: 0.7em; line-height: 0; }
div.figure { margin: 1em 0; text-align: center; page-break-inside: avoid; break-inside: avoid; }
img { max-width: 100%; height: auto; }
.notes { margin-top: 2em; padding-top: 0.6em; border-top: 0.06em solid currentColor; font-size: 0.9em; }
.notes p { margin: 0 0 0.5em; }
table { border-collapse: collapse; table-layout: auto; width: 100%; margin: 1em 0; font-size: 0.9em; }
tr { page-break-inside: avoid; break-inside: avoid; }
th, td { border: 0.06em solid currentColor; padding: 0.25em 0.45em; text-align: left; vertical-align: top; overflow-wrap: anywhere; }
";

fn contents_word(lang: &str) -> &'static str {
    match lang.split('-').next().unwrap_or("") {
        "de" => "Inhalt",
        "fr" => "Table des mati\u{e8}res",
        "es" => "\u{cd}ndice",
        "it" => "Indice",
        "nl" => "Inhoud",
        "pt" => "\u{cd}ndice",
        _ => "Contents",
    }
}

/// Languages written from right to left.
fn rtl(lang: &str) -> bool {
    let primary = lang.split(['-', '_']).next().unwrap_or("");
    matches!(
        primary.to_ascii_lowercase().as_str(),
        "ar" | "he" | "fa" | "ur" | "yi" | "ps" | "sd" | "ug" | "dv" | "ckb"
    )
}

fn page(lang: &str, title: &str, body: &str, extra_ns: bool) -> String {
    let dir = if rtl(lang) { " dir=\"rtl\"" } else { "" };
    let ns = if extra_ns {
        " xmlns:epub=\"http://www.idpf.org/2007/ops\""
    } else {
        ""
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!DOCTYPE html>\n\
         <html xmlns=\"http://www.w3.org/1999/xhtml\"{ns} lang=\"{l}\" xml:lang=\"{l}\"{dir}>\n\
         <head>\n<meta charset=\"utf-8\"/>\n<title>{t}</title>\n\
         <link rel=\"stylesheet\" type=\"text/css\" href=\"style.css\"/>\n</head>\n\
         <body>\n{body}</body>\n</html>\n",
        l = esc(lang),
        t = esc(title)
    )
}

fn uuid(doc: &Document) -> String {
    let mut h1: u64 = 0xcbf29ce484222325;
    let mut h2: u64 = 0x84222325cbf29ce4;
    let mut feed = |s: &str| {
        for b in s.bytes() {
            h1 = (h1 ^ b as u64).wrapping_mul(0x100000001b3);
            h2 = (h2 ^ b as u64).wrapping_mul(0x100000001b3).rotate_left(5);
        }
    };
    feed(&doc.title);
    for a in &doc.authors {
        feed(a);
    }
    for b in &doc.blocks {
        feed(&b.text());
    }
    for n in &doc.notes {
        feed(&n.label);
        for i in &n.inlines {
            feed(&i.text);
        }
    }
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&h1.to_be_bytes());
    bytes[8..].copy_from_slice(&h2.to_be_bytes());
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let h: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

/// Current UTC time as `YYYY-MM-DDThh:mm:ssZ`.
pub fn now_utc() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // Civil-from-days (Howard Hinnant's algorithm).
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

struct Chapter {
    file: String,
    body: String,
    title: String,
}

fn toc_depth(t: &[TocEntry]) -> usize {
    t.iter()
        .map(|e| 1 + toc_depth(&e.children))
        .max()
        .unwrap_or(0)
}

/// Serialise a document as an EPUB file. `modified` is the timestamp stored
/// in the package (pass a fixed value for reproducible output).
pub fn write(doc: &Document, modified: &str) -> Vec<u8> {
    let lang = if doc.language.is_empty() {
        "und"
    } else {
        doc.language.as_str()
    };

    // Assets actually used, in order of first use.
    let mut used: Vec<usize> = Vec::new();
    if let Some(c) = doc.cover {
        used.push(c);
    }
    for b in &doc.blocks {
        if let Block::Image { asset } = b {
            if !used.contains(asset) && *asset < doc.assets.len() {
                used.push(*asset);
            }
        }
    }
    let asset_file: HashMap<usize, String> = used
        .iter()
        .enumerate()
        .map(|(n, a)| {
            let ext = if doc.assets[*a].mime == "image/jpeg" {
                "jpg"
            } else {
                "png"
            };
            (*a, format!("images/img{:03}.{ext}", n + 1))
        })
        .collect();

    // Chapters: split at the highest heading level in use.
    let top = doc
        .blocks
        .iter()
        .filter_map(|b| match b {
            Block::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .min();
    let mut chapters: Vec<Chapter> = Vec::new();
    let mut id_file: HashMap<String, String> = HashMap::new();
    let mut body = String::new();
    let mut count = 0usize;
    let mut title = doc.title.clone();
    // Notes referred to in the chapter being written.
    let mut pending: Vec<String> = Vec::new();
    let mut placed: Vec<String> = Vec::new();
    let known = |id: &String| doc.notes.iter().any(|n| &n.id == id);
    let flush = |body: &mut String,
                 title: &str,
                 chapters: &mut Vec<Chapter>,
                 pending: &mut Vec<String>,
                 placed: &mut Vec<String>| {
        if body.is_empty() {
            return;
        }
        let linked: Vec<String> = pending.clone();
        pending.retain(known);
        if !pending.is_empty() {
            body.push_str(&notes_html(doc, pending, &linked));
            placed.append(pending);
        }
        let file = format!("c{:03}.xhtml", chapters.len() + 1);
        chapters.push(Chapter {
            file,
            body: std::mem::take(body),
            title: title.to_string(),
        });
    };
    for b in &doc.blocks {
        let starts_chapter = matches!(b, Block::Heading { level, .. } if Some(*level) == top);
        if (starts_chapter && count > 0) || count >= 400 {
            flush(&mut body, &title, &mut chapters, &mut pending, &mut placed);
            count = 0;
        }
        if starts_chapter {
            title = b.text();
        }
        let file = format!("c{:03}.xhtml", chapters.len() + 1);
        match b {
            Block::Heading {
                level,
                inlines: i,
                id,
            } => {
                id_file.insert(id.clone(), file);
                let l = (*level).clamp(1, 6);
                let _ = writeln!(
                    body,
                    "<h{l} id=\"{}\">{}</h{l}>",
                    esc(id),
                    render(i, Some(&mut pending))
                );
            }
            Block::Paragraph {
                inlines: i,
                centered,
                id,
            } => {
                let mut attrs = String::new();
                if let Some(id) = id {
                    id_file.insert(id.clone(), file);
                    let _ = write!(attrs, " id=\"{}\"", esc(id));
                }
                if *centered {
                    attrs.push_str(" class=\"center\"");
                }
                let _ = writeln!(body, "<p{attrs}>{}</p>", render(i, Some(&mut pending)));
            }
            Block::List {
                ordered,
                start,
                items,
            } => {
                let tag = if *ordered { "ol" } else { "ul" };
                if *ordered && *start != 1 {
                    let _ = writeln!(body, "<ol start=\"{start}\">");
                } else {
                    let _ = writeln!(body, "<{tag}>");
                }
                for it in items {
                    let _ = writeln!(body, "<li>{}</li>", render(it, Some(&mut pending)));
                }
                let _ = writeln!(body, "</{tag}>");
            }
            Block::Code(c) => {
                let _ = writeln!(body, "<pre><code>{}</code></pre>", esc(c));
            }
            Block::Table { header, rows } => {
                body.push_str(&table_html(*header, rows, ""));
            }
            Block::Image { asset } => {
                if let Some(f) = asset_file.get(asset) {
                    let alt = doc.assets[*asset].alt.as_deref().unwrap_or("");
                    let _ = writeln!(
                        body,
                        "<div class=\"figure\"><img src=\"{f}\" alt=\"{}\"/></div>",
                        esc(alt)
                    );
                } else {
                    continue;
                }
            }
        }
        count += 1;
    }
    let orphans: Vec<String> = doc
        .notes
        .iter()
        .map(|n| n.id.clone())
        .filter(|id| !placed.contains(id) && !pending.contains(id))
        .collect();
    if !orphans.is_empty() && !body.is_empty() {
        let linked = pending.clone();
        pending.retain(known);
        pending.extend(orphans);
        body.push_str(&notes_html(doc, &pending, &linked));
        pending.clear();
    }
    flush(&mut body, &title, &mut chapters, &mut pending, &mut placed);
    if chapters.is_empty() {
        chapters.push(Chapter {
            file: "c001.xhtml".into(),
            body: format!("<h1>{}</h1>\n", esc(&doc.title)),
            title: doc.title.clone(),
        });
    }

    // Contents. Entries whose target vanished are dropped; an empty list
    // falls back to one entry per chapter.
    fn valid(entries: &[TocEntry], id_file: &HashMap<String, String>) -> Vec<TocEntry> {
        let mut out = Vec::new();
        for e in entries {
            let kids = valid(&e.children, id_file);
            if id_file.contains_key(&e.target) && !e.title.trim().is_empty() {
                out.push(TocEntry {
                    title: e.title.clone(),
                    target: e.target.clone(),
                    children: kids,
                });
            } else {
                out.extend(kids);
            }
        }
        out
    }
    let toc = valid(&doc.toc, &id_file);
    let href = |e: &TocEntry| format!("{}#{}", id_file[&e.target], esc(&e.target));

    fn nav_list(entries: &[TocEntry], href: &dyn Fn(&TocEntry) -> String, out: &mut String) {
        out.push_str("<ol>\n");
        for e in entries {
            let _ = write!(
                out,
                "<li><a href=\"{}\">{}</a>",
                href(e),
                esc(e.title.trim())
            );
            if !e.children.is_empty() {
                out.push('\n');
                nav_list(&e.children, href, out);
            }
            out.push_str("</li>\n");
        }
        out.push_str("</ol>\n");
    }
    let mut nav_body = format!(
        "<nav epub:type=\"toc\" id=\"toc\">\n<h1>{}</h1>\n",
        contents_word(lang)
    );
    if toc.is_empty() {
        nav_body.push_str("<ol>\n");
        for c in &chapters {
            let t = if c.title.trim().is_empty() {
                doc.title.as_str()
            } else {
                c.title.as_str()
            };
            let _ = writeln!(
                nav_body,
                "<li><a href=\"{}\">{}</a></li>",
                c.file,
                esc(t.trim())
            );
        }
        nav_body.push_str("</ol>\n");
    } else {
        nav_list(&toc, &href, &mut nav_body);
    }
    nav_body.push_str("</nav>\n");

    let id = format!("urn:uuid:{}", uuid(doc));
    fn ncx_points(
        entries: &[TocEntry],
        href: &dyn Fn(&TocEntry) -> String,
        n: &mut usize,
        out: &mut String,
    ) {
        for e in entries {
            *n += 1;
            let _ = write!(
                out,
                "<navPoint id=\"np{n}\" playOrder=\"{n}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/>\n",
                esc(e.title.trim()),
                href(e),
                n = *n
            );
            ncx_points(&e.children, href, n, out);
            out.push_str("</navPoint>\n");
        }
    }
    let mut points = String::new();
    if toc.is_empty() {
        for (i, c) in chapters.iter().enumerate() {
            let t = if c.title.trim().is_empty() {
                doc.title.as_str()
            } else {
                c.title.as_str()
            };
            let _ = writeln!(
                points,
                "<navPoint id=\"np{n}\" playOrder=\"{n}\"><navLabel><text>{}</text></navLabel><content src=\"{}\"/></navPoint>",
                esc(t.trim()),
                c.file,
                n = i + 1
            );
        }
    } else {
        ncx_points(&toc, &href, &mut 0, &mut points);
    }
    let ncx = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <ncx xmlns=\"http://www.daisy.org/z3986/2005/ncx/\" version=\"2005-1\" xml:lang=\"{l}\">\n\
         <head>\n<meta name=\"dtb:uid\" content=\"{id}\"/>\n<meta name=\"dtb:depth\" content=\"{d}\"/>\n\
         <meta name=\"dtb:totalPageCount\" content=\"0\"/>\n<meta name=\"dtb:maxPageNumber\" content=\"0\"/>\n</head>\n\
         <docTitle><text>{t}</text></docTitle>\n<navMap>\n{points}</navMap>\n</ncx>\n",
        l = esc(lang),
        d = toc_depth(&toc).max(1),
        t = esc(&doc.title)
    );

    // Package document.
    let mut meta = String::new();
    let _ = writeln!(meta, "<dc:identifier id=\"pub-id\">{id}</dc:identifier>");
    let _ = writeln!(meta, "<dc:title>{}</dc:title>", esc(&doc.title));
    let _ = writeln!(meta, "<dc:language>{}</dc:language>", esc(lang));
    for a in &doc.authors {
        let _ = writeln!(meta, "<dc:creator>{}</dc:creator>", esc(a));
    }
    if let Some(d) = doc.description.as_deref().filter(|d| !d.trim().is_empty()) {
        let _ = writeln!(meta, "<dc:description>{}</dc:description>", esc(d));
    }
    let _ = writeln!(
        meta,
        "<meta property=\"dcterms:modified\">{}</meta>",
        esc(modified)
    );
    if doc.cover.is_some() {
        let _ = writeln!(meta, "<meta name=\"cover\" content=\"img001\"/>");
    }
    let mut manifest = String::from(
        "<item id=\"nav\" href=\"nav.xhtml\" media-type=\"application/xhtml+xml\" properties=\"nav\"/>\n\
         <item id=\"ncx\" href=\"toc.ncx\" media-type=\"application/x-dtbncx+xml\"/>\n\
         <item id=\"css\" href=\"style.css\" media-type=\"text/css\"/>\n",
    );
    let mut spine = String::new();
    for (i, c) in chapters.iter().enumerate() {
        let _ = writeln!(
            manifest,
            "<item id=\"c{:03}\" href=\"{}\" media-type=\"application/xhtml+xml\"/>",
            i + 1,
            c.file
        );
        let _ = writeln!(spine, "<itemref idref=\"c{:03}\"/>", i + 1);
    }
    for (n, a) in used.iter().enumerate() {
        let props = if doc.cover == Some(*a) {
            " properties=\"cover-image\""
        } else {
            ""
        };
        let _ = writeln!(
            manifest,
            "<item id=\"img{:03}\" href=\"{}\" media-type=\"{}\"{props}/>",
            n + 1,
            asset_file[a],
            doc.assets[*a].mime
        );
    }
    let opf = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
         <package xmlns=\"http://www.idpf.org/2007/opf\" version=\"3.0\" unique-identifier=\"pub-id\" xml:lang=\"{l}\">\n\
         <metadata xmlns:dc=\"http://purl.org/dc/elements/1.1/\">\n{meta}</metadata>\n\
         <manifest>\n{manifest}</manifest>\n<spine toc=\"ncx\"{ppd}>\n{spine}</spine>\n</package>\n",
        l = esc(lang),
        ppd = if rtl(lang) {
            " page-progression-direction=\"rtl\""
        } else {
            ""
        }
    );

    let mut zip = ZipWriter::new();
    zip.add("mimetype", b"application/epub+zip", false);
    zip.add(
        "META-INF/container.xml",
        b"<?xml version=\"1.0\" encoding=\"utf-8\"?>\n\
          <container version=\"1.0\" xmlns=\"urn:oasis:names:tc:opendocument:xmlns:container\">\n\
          <rootfiles>\n<rootfile full-path=\"OEBPS/content.opf\" media-type=\"application/oebps-package+xml\"/>\n\
          </rootfiles>\n</container>\n",
        true,
    );
    zip.add("OEBPS/content.opf", opf.as_bytes(), true);
    zip.add(
        "OEBPS/nav.xhtml",
        page(lang, contents_word(lang), &nav_body, true).as_bytes(),
        true,
    );
    zip.add("OEBPS/toc.ncx", ncx.as_bytes(), true);
    zip.add("OEBPS/style.css", CSS.as_bytes(), true);
    for c in &chapters {
        let t = if c.title.trim().is_empty() {
            doc.title.as_str()
        } else {
            c.title.as_str()
        };
        zip.add(
            &format!("OEBPS/{}", c.file),
            page(lang, t, &c.body, c.body.contains("epub:type")).as_bytes(),
            true,
        );
    }
    for a in &used {
        zip.add(
            &format!("OEBPS/{}", asset_file[a]),
            &doc.assets[*a].data,
            false,
        );
    }
    zip.finish()
}
