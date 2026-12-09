//! Structural EPUB validation, independent of the writer: the archive is
//! read back with a third-party ZIP reader and a third-party XML parser.

use roxmltree::{Document, ParsingOptions};
use std::collections::{HashMap, HashSet};
use std::io::Read;

pub struct Epub {
    pub files: HashMap<String, Vec<u8>>,
    pub order: Vec<String>,
}

impl Epub {
    pub fn text(&self, name: &str) -> String {
        String::from_utf8(
            self.files
                .get(name)
                .unwrap_or_else(|| panic!("{name} missing"))
                .clone(),
        )
        .unwrap_or_else(|_| panic!("{name} is not UTF-8"))
    }
    /// All chapter bodies concatenated, in spine order.
    pub fn spine_xhtml(&self) -> String {
        let mut names: Vec<&String> = self
            .order
            .iter()
            .filter(|n| n.starts_with("OEBPS/c") && n.ends_with(".xhtml"))
            .collect();
        names.sort();
        names.iter().map(|n| self.text(n)).collect()
    }
}

fn parse<'a>(name: &str, text: &'a str) -> Document<'a> {
    let opts = ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    Document::parse_with_options(text, opts)
        .unwrap_or_else(|e| panic!("{name} is not well-formed XML: {e}"))
}

fn resolve(base: &str, href: &str) -> String {
    let dir = base.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    let mut parts: Vec<&str> = if dir.is_empty() {
        vec![]
    } else {
        dir.split('/').collect()
    };
    for p in href.split('/') {
        match p {
            ".." => {
                parts.pop();
            }
            "." | "" => {}
            p => parts.push(p),
        }
    }
    parts.join("/")
}

/// Panics with a description of the first problem found.
pub fn validate(bytes: &[u8]) -> Epub {
    // --- container ---------------------------------------------------------
    assert!(bytes.len() > 58, "file too small to be an EPUB");
    assert_eq!(&bytes[0..4], b"PK\x03\x04", "not a ZIP file");
    assert_eq!(
        u16::from_le_bytes([bytes[8], bytes[9]]),
        0,
        "mimetype must be stored uncompressed"
    );
    assert_eq!(
        u16::from_le_bytes([bytes[28], bytes[29]]),
        0,
        "mimetype must have no extra field"
    );
    assert_eq!(&bytes[30..38], b"mimetype", "first entry must be mimetype");
    assert_eq!(
        &bytes[38..58],
        b"application/epub+zip",
        "wrong mimetype content"
    );

    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("unreadable ZIP");
    let mut files = HashMap::new();
    let mut order = Vec::new();
    for i in 0..zip.len() {
        let mut f = zip.by_index(i).expect("unreadable ZIP entry");
        let name = f.name().expect("bad entry name").to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data)
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(
            files.insert(name.clone(), data).is_none(),
            "duplicate entry {name}"
        );
        order.push(name);
    }
    let epub = Epub { files, order };

    let container = epub.text("META-INF/container.xml");
    let c = parse("container.xml", &container);
    let rootfile = c
        .descendants()
        .find(|n| n.has_tag_name("rootfile"))
        .expect("no rootfile");
    assert_eq!(
        rootfile.attribute("media-type"),
        Some("application/oebps-package+xml")
    );
    let opf_path = rootfile
        .attribute("full-path")
        .expect("rootfile without path")
        .to_string();

    // --- package -------------------------------------------------------------
    let opf_text = epub.text(&opf_path);
    let opf = parse(&opf_path, &opf_text);
    let pkg = opf.root_element();
    assert_eq!(
        pkg.tag_name().namespace(),
        Some("http://www.idpf.org/2007/opf")
    );
    assert_eq!(pkg.attribute("version"), Some("3.0"));
    let uid = pkg
        .attribute("unique-identifier")
        .expect("no unique-identifier");
    let dc = "http://purl.org/dc/elements/1.1/";
    let meta_text = |tag: &str| -> Vec<String> {
        opf.descendants()
            .filter(|n| n.tag_name().name() == tag && n.tag_name().namespace() == Some(dc))
            .map(|n| n.text().unwrap_or("").to_string())
            .collect()
    };
    let ident = opf
        .descendants()
        .find(|n| n.tag_name().name() == "identifier" && n.attribute("id") == Some(uid))
        .expect("unique-identifier does not point at dc:identifier");
    assert!(
        !ident.text().unwrap_or("").trim().is_empty(),
        "empty identifier"
    );
    assert!(
        meta_text("title").iter().any(|t| !t.trim().is_empty()),
        "missing dc:title"
    );
    let langs = meta_text("language");
    assert!(
        langs.len() == 1 && !langs[0].trim().is_empty(),
        "need exactly one dc:language"
    );
    let modified: Vec<_> = opf
        .descendants()
        .filter(|n| n.has_tag_name("meta") && n.attribute("property") == Some("dcterms:modified"))
        .collect();
    assert_eq!(modified.len(), 1, "need exactly one dcterms:modified");
    let m = modified[0].text().unwrap_or("");
    let mb = m.as_bytes();
    assert!(
        m.len() == 20
            && mb[4] == b'-'
            && mb[7] == b'-'
            && mb[10] == b'T'
            && mb[13] == b':'
            && mb[16] == b':'
            && mb[19] == b'Z',
        "dcterms:modified must be CCYY-MM-DDThh:mm:ssZ, got {m:?}"
    );

    let mut ids = HashSet::new();
    let mut by_id: HashMap<String, (String, String)> = HashMap::new();
    let mut manifest_paths = HashSet::new();
    let (mut navs, mut covers) = (0, 0);
    for item in opf.descendants().filter(|n| n.has_tag_name("item")) {
        let id = item.attribute("id").expect("item without id");
        assert!(ids.insert(id.to_string()), "duplicate manifest id {id}");
        let href = item.attribute("href").expect("item without href");
        let mt = item
            .attribute("media-type")
            .expect("item without media-type");
        let path = resolve(&opf_path, href);
        assert!(
            epub.files.contains_key(&path),
            "manifest lists missing file {path}"
        );
        assert!(
            manifest_paths.insert(path.clone()),
            "file listed twice: {path}"
        );
        let props = item.attribute("properties").unwrap_or("");
        navs += props.split(' ').filter(|p| *p == "nav").count();
        covers += props.split(' ').filter(|p| *p == "cover-image").count();
        let expected_mt = match path.rsplit('.').next().unwrap_or("") {
            "xhtml" => "application/xhtml+xml",
            "ncx" => "application/x-dtbncx+xml",
            "css" => "text/css",
            "jpg" => "image/jpeg",
            "png" => "image/png",
            other => panic!("unexpected file type .{other}"),
        };
        assert_eq!(mt, expected_mt, "wrong media type for {path}");
        by_id.insert(id.to_string(), (path, mt.to_string()));
    }
    assert_eq!(navs, 1, "need exactly one nav document");
    assert!(covers <= 1, "more than one cover image");
    for name in &epub.order {
        if name == "mimetype" || name.starts_with("META-INF/") || *name == opf_path {
            continue;
        }
        assert!(
            manifest_paths.contains(name),
            "{name} is in the archive but not in the manifest"
        );
    }
    if let Some(cover) = opf
        .descendants()
        .find(|n| n.has_tag_name("meta") && n.attribute("name") == Some("cover"))
    {
        assert!(
            ids.contains(cover.attribute("content").unwrap_or("")),
            "cover meta points nowhere"
        );
    }
    let spine = opf
        .descendants()
        .find(|n| n.has_tag_name("spine"))
        .expect("no spine");
    let refs: Vec<_> = spine
        .children()
        .filter(|n| n.has_tag_name("itemref"))
        .collect();
    assert!(!refs.is_empty(), "empty spine");
    let mut seen = HashSet::new();
    for r in &refs {
        let idref = r.attribute("idref").expect("itemref without idref");
        let (_, mt) = by_id
            .get(idref)
            .unwrap_or_else(|| panic!("spine refers to unknown item {idref}"));
        assert_eq!(
            mt, "application/xhtml+xml",
            "spine item {idref} is not XHTML"
        );
        assert!(seen.insert(idref), "spine lists {idref} twice");
    }
    if let Some(toc) = spine.attribute("toc") {
        assert_eq!(
            by_id.get(toc).map(|x| x.1.as_str()),
            Some("application/x-dtbncx+xml")
        );
    }

    // --- content documents -----------------------------------------------------
    let xhtml_ns = "http://www.w3.org/1999/xhtml";
    let mut ids_in: HashMap<String, HashSet<String>> = HashMap::new();
    let mut links: Vec<(String, String)> = Vec::new();
    for (path, mt) in by_id.values() {
        match mt.as_str() {
            "application/xhtml+xml" => {
                let text = epub.text(path);
                let d = parse(path, &text);
                let html = d.root_element();
                assert!(
                    html.has_tag_name((xhtml_ns, "html")),
                    "{path}: root must be XHTML html"
                );
                let title = html
                    .descendants()
                    .find(|n| n.has_tag_name((xhtml_ns, "title")));
                assert!(
                    title
                        .and_then(|t| t.text())
                        .is_some_and(|t| !t.trim().is_empty()),
                    "{path}: empty title"
                );
                assert!(
                    html.descendants()
                        .any(|n| n.has_tag_name((xhtml_ns, "body"))),
                    "{path}: no body"
                );
                let mut local = HashSet::new();
                for n in html.descendants().filter(|n| n.is_element()) {
                    assert_eq!(
                        n.tag_name().namespace(),
                        Some(xhtml_ns),
                        "{path}: foreign element {:?}",
                        n.tag_name()
                    );
                    if let Some(id) = n.attribute("id") {
                        assert!(local.insert(id.to_string()), "{path}: duplicate id {id}");
                        assert!(!id.is_empty() && !id.contains(' '), "{path}: bad id {id:?}");
                    }
                    match n.tag_name().name() {
                        "img" => {
                            let src = n
                                .attribute("src")
                                .unwrap_or_else(|| panic!("{path}: img without src"));
                            assert!(n.attribute("alt").is_some(), "{path}: img without alt");
                            let target = resolve(path, src);
                            assert!(
                                manifest_paths.contains(&target),
                                "{path}: image {target} not in manifest"
                            );
                        }
                        "a" => links
                            .push((path.clone(), n.attribute("href").unwrap_or("").to_string())),
                        "ul" | "ol" => assert!(
                            n.children().any(|c| c.has_tag_name((xhtml_ns, "li"))),
                            "{path}: empty list"
                        ),
                        "p" | "li" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                            let has_content = n
                                .descendants()
                                .any(|c| c.is_text() && !c.text().unwrap_or("").trim().is_empty())
                                || n.descendants().any(|c| c.has_tag_name((xhtml_ns, "img")));
                            assert!(has_content, "{path}: empty <{}>", n.tag_name().name());
                        }
                        _ => {}
                    }
                }
                ids_in.insert(path.clone(), local);
            }
            "application/x-dtbncx+xml" => {
                let text = epub.text(path);
                let d = parse(path, &text);
                let mut order = 0;
                for np in d.descendants().filter(|n| n.has_tag_name("navPoint")) {
                    order += 1;
                    assert_eq!(
                        np.attribute("playOrder"),
                        Some(order.to_string().as_str()),
                        "NCX playOrder not sequential"
                    );
                    let label = np
                        .descendants()
                        .find(|n| n.has_tag_name("text"))
                        .and_then(|t| t.text())
                        .unwrap_or("");
                    assert!(!label.trim().is_empty(), "NCX entry without label");
                    let src = np
                        .children()
                        .find(|n| n.has_tag_name("content"))
                        .and_then(|c| c.attribute("src"))
                        .expect("navPoint without content");
                    links.push((path.clone(), src.to_string()));
                }
                assert!(order > 0, "NCX has no entries");
            }
            "image/png" | "image/jpeg" => {
                let img = image::load_from_memory(&epub.files[path])
                    .unwrap_or_else(|e| panic!("{path} is not a valid image: {e}"));
                assert!(img.width() > 0 && img.height() > 0);
            }
            _ => {}
        }
    }
    for (from, href) in links {
        assert!(!href.is_empty(), "{from}: empty link");
        let (file, frag) = href
            .split_once('#')
            .map(|(f, g)| (f, Some(g)))
            .unwrap_or((&href, None));
        let target = if file.is_empty() {
            from.clone()
        } else {
            resolve(&from, file)
        };
        let ids = ids_in
            .get(&target)
            .unwrap_or_else(|| panic!("{from}: link to missing document {target}"));
        if let Some(frag) = frag {
            assert!(
                ids.contains(frag),
                "{from}: link to missing anchor {target}#{frag}"
            );
        }
    }

    // --- navigation ---------------------------------------------------------------
    let nav_path = by_id
        .values()
        .find(|(p, _)| p.ends_with("nav.xhtml"))
        .expect("nav.xhtml missing")
        .0
        .clone();
    let nav_text = epub.text(&nav_path);
    let nav = parse(&nav_path, &nav_text);
    let toc = nav
        .descendants()
        .find(|n| {
            n.has_tag_name((xhtml_ns, "nav"))
                && n.attribute(("http://www.idpf.org/2007/ops", "type")) == Some("toc")
        })
        .expect("nav document has no toc nav");
    let ol = toc
        .children()
        .find(|n| n.has_tag_name((xhtml_ns, "ol")))
        .expect("toc nav without ol");
    assert!(
        ol.children().any(|n| n.has_tag_name((xhtml_ns, "li"))),
        "toc nav is empty"
    );
    for li in toc
        .descendants()
        .filter(|n| n.has_tag_name((xhtml_ns, "li")))
    {
        let a = li
            .children()
            .find(|n| n.is_element())
            .expect("empty toc entry");
        assert!(
            a.has_tag_name((xhtml_ns, "a")),
            "toc entry must start with a link"
        );
        assert!(
            a.text().is_some_and(|t| !t.trim().is_empty()),
            "toc entry without text"
        );
    }
    epub
}
