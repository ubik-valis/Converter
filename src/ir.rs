//! Format-independent document model. Inputs produce it, outputs consume it.

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Inline {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub mono: bool,
    pub sup: bool,
    pub sub: bool,
    /// This run is a footnote marker; the id of the note it points at.
    pub note: Option<String>,
}

impl Inline {
    pub fn plain(text: impl Into<String>) -> Inline {
        Inline {
            text: text.into(),
            ..Default::default()
        }
    }
    pub fn same_style(&self, o: &Inline) -> bool {
        self.bold == o.bold
            && self.italic == o.italic
            && self.mono == o.mono
            && self.sup == o.sup
            && self.sub == o.sub
            && self.note == o.note
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Heading {
        level: u8,
        inlines: Vec<Inline>,
        id: String,
    },
    Paragraph {
        inlines: Vec<Inline>,
        centered: bool,
        id: Option<String>,
    },
    List {
        ordered: bool,
        start: u32,
        items: Vec<Vec<Inline>>,
    },
    Code(String),
    Image {
        asset: usize,
    },
    /// A grid of cells. Every row has the same number of cells.
    Table {
        /// The first row holds column headings.
        header: bool,
        rows: Vec<Vec<Vec<Inline>>>,
    },
}

impl Block {
    /// Plain text of the block; list items, code lines and table
    /// rows separated by newlines, table cells by tabs.
    pub fn text(&self) -> String {
        fn t(i: &[Inline]) -> String {
            i.iter().map(|x| x.text.as_str()).collect()
        }
        match self {
            Block::Heading { inlines, .. } | Block::Paragraph { inlines, .. } => t(inlines),
            Block::List { items, .. } => items.iter().map(|i| t(i)).collect::<Vec<_>>().join("\n"),
            Block::Code(c) => c.clone(),
            Block::Image { .. } => String::new(),
            Block::Table { rows, .. } => rows
                .iter()
                .map(|r| r.iter().map(|c| t(c)).collect::<Vec<_>>().join("\t"))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

/// A footnote, taken out of the page it stood on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Note {
    /// Unique in the document; markers refer to it.
    pub id: String,
    /// The marker as printed, e.g. `1` or `*`.
    pub label: String,
    pub inlines: Vec<Inline>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub data: Vec<u8>,
    /// `image/jpeg` or `image/png`.
    pub mime: &'static str,
    pub width: u32,
    pub height: u32,
    /// Description for readers who cannot see the picture.
    pub alt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TocEntry {
    pub title: String,
    /// Id of the block this entry points at.
    pub target: String,
    pub children: Vec<TocEntry>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Document {
    pub title: String,
    pub authors: Vec<String>,
    /// BCP 47 tag, e.g. `en` or `de-DE`.
    pub language: String,
    pub description: Option<String>,
    pub blocks: Vec<Block>,
    pub assets: Vec<Asset>,
    pub toc: Vec<TocEntry>,
    /// Asset used as cover, if any.
    pub cover: Option<usize>,
    /// Footnotes that markers in the text point at.
    pub notes: Vec<Note>,
}
