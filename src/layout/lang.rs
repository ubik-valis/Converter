//! Which language is a book written in? The writing system settles most
//! of the world's languages; common little words tell apart those that
//! share the Latin or Cyrillic alphabet.

/// Hebrew, Arabic and their relatives: written right to left.
pub fn is_rtl(c: char) -> bool {
    matches!(c as u32, 0x0590..=0x08ff | 0xfb1d..=0xfdff | 0xfe70..=0xfefc)
}

/// Scripts written without spaces between words.
pub fn spaceless(c: char) -> bool {
    matches!(c as u32,
        0x0e00..=0x0eff      // Thai, Lao
        | 0x0f00..=0x0fff    // Tibetan
        | 0x1000..=0x109f    // Myanmar
        | 0x1780..=0x17ff    // Khmer
        | 0x3000..=0x30ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff
        | 0xff00..=0xff60 | 0x20000..=0x2ffff)
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Armenian,
    Georgian,
    Hebrew,
    Arabic,
    Devanagari,
    Bengali,
    Gurmukhi,
    Gujarati,
    Tamil,
    Telugu,
    Kannada,
    Malayalam,
    Sinhala,
    Thai,
    Lao,
    Tibetan,
    Myanmar,
    Khmer,
    Ethiopic,
    Hangul,
    Kana,
    Han,
}

fn script(c: char) -> Option<Script> {
    use Script::*;
    Some(match c as u32 {
        0x41..=0x5a | 0x61..=0x7a | 0xc0..=0x24f | 0x1e00..=0x1eff => Latin,
        0x370..=0x3ff | 0x1f00..=0x1fff => Greek,
        0x400..=0x52f => Cyrillic,
        0x531..=0x58f => Armenian,
        0x590..=0x5ff | 0xfb1d..=0xfb4f => Hebrew,
        0x600..=0x6ff | 0x750..=0x77f | 0x8a0..=0x8ff | 0xfb50..=0xfdff | 0xfe70..=0xfefc => Arabic,
        0x900..=0x97f => Devanagari,
        0x980..=0x9ff => Bengali,
        0xa00..=0xa7f => Gurmukhi,
        0xa80..=0xaff => Gujarati,
        0xb80..=0xbff => Tamil,
        0xc00..=0xc7f => Telugu,
        0xc80..=0xcff => Kannada,
        0xd00..=0xd7f => Malayalam,
        0xd80..=0xdff => Sinhala,
        0xe00..=0xe7f => Thai,
        0xe80..=0xeff => Lao,
        0xf00..=0xfff => Tibetan,
        0x1000..=0x109f => Myanmar,
        0x10a0..=0x10ff | 0x1c90..=0x1cbf => Georgian,
        0x1200..=0x139f => Ethiopic,
        0x1780..=0x17ff => Khmer,
        0x1100..=0x11ff | 0x3130..=0x318f | 0xac00..=0xd7af => Hangul,
        0x3040..=0x30ff | 0x31f0..=0x31ff => Kana,
        0x3400..=0x4dbf | 0x4e00..=0x9fff | 0xf900..=0xfaff | 0x20000..=0x2ffff => Han,
        _ => return None,
    })
}

/// Little words that are frequent in one language and rare in its
/// neighbours.
const LATIN: &[(&str, &[&str])] = &[
    (
        "en",
        &[
            "the", "and", "of", "to", "that", "is", "was", "with", "for", "this",
        ],
    ),
    (
        "de",
        &[
            "der", "die", "und", "das", "nicht", "ist", "mit", "den", "ein", "auch",
        ],
    ),
    (
        "fr",
        &[
            "le", "les", "et", "des", "est", "une", "dans", "que", "pour", "pas",
        ],
    ),
    (
        "es",
        &[
            "el", "los", "las", "que", "una", "por", "con", "para", "del", "como",
        ],
    ),
    (
        "it",
        &[
            "il", "che", "di", "per", "non", "una", "sono", "con", "della", "anche",
        ],
    ),
    (
        "nl",
        &[
            "de", "en", "het", "een", "van", "dat", "niet", "zijn", "voor", "met", "ook", "maar",
        ],
    ),
    (
        "pt",
        &[
            "os", "que", "uma", "para", "com", "por", "mais", "como", "dos", "foi", "não", "em",
        ],
    ),
    (
        "sv",
        &[
            "och", "att", "det", "som", "är", "på", "inte", "för", "med", "jag", "av",
        ],
    ),
    (
        "da",
        &[
            "og", "det", "at", "er", "af", "til", "ikke", "på", "med", "jeg", "blev",
        ],
    ),
    (
        "nb",
        &[
            "og", "det", "at", "er", "av", "til", "ikke", "på", "med", "jeg", "ble",
        ],
    ),
    (
        "fi",
        &[
            "ja", "on", "oli", "että", "ei", "se", "hän", "mutta", "kun", "niin",
        ],
    ),
    (
        "pl",
        &[
            "nie", "się", "na", "to", "że", "jest", "jak", "ale", "po", "tak", "w",
        ],
    ),
    (
        "cs",
        &[
            "se", "na", "že", "je", "to", "byl", "ale", "jako", "když", "jsem", "v",
        ],
    ),
    (
        "sk",
        &[
            "sa", "na", "že", "je", "to", "bol", "ale", "ako", "keď", "som", "v",
        ],
    ),
    (
        "hu",
        &[
            "és", "hogy", "nem", "az", "egy", "is", "volt", "meg", "de", "csak",
        ],
    ),
    (
        "ro",
        &[
            "și", "în", "să", "de", "la", "cu", "nu", "care", "pe", "este", "din",
        ],
    ),
    (
        "tr",
        &[
            "bir", "ve", "bu", "için", "de", "da", "ile", "çok", "ama", "gibi",
        ],
    ),
    (
        "id",
        &[
            "yang", "dan", "di", "itu", "dengan", "untuk", "tidak", "dari", "ini", "pada",
        ],
    ),
    (
        "vi",
        &[
            "và", "của", "là", "có", "không", "một", "những", "được", "trong", "người",
        ],
    ),
    (
        "hr",
        &[
            "je", "se", "na", "da", "su", "što", "nije", "kao", "ali", "sam", "u",
        ],
    ),
    (
        "ca",
        &[
            "el", "la", "els", "les", "que", "amb", "per", "una", "és", "però", "i",
        ],
    ),
    (
        "et",
        &[
            "ja", "on", "oli", "et", "ei", "see", "ta", "aga", "kui", "nii", "oma",
        ],
    ),
    (
        "lt",
        &[
            "ir", "kad", "į", "su", "bet", "tai", "buvo", "yra", "jis", "iš", "kaip",
        ],
    ),
    (
        "lv",
        &[
            "un", "ir", "ka", "ar", "par", "no", "bet", "tas", "bija", "uz", "kā",
        ],
    ),
    (
        "is",
        &[
            "og", "að", "er", "í", "á", "sem", "var", "ekki", "við", "hann", "það",
        ],
    ),
    (
        "sw",
        &[
            "na", "ya", "wa", "kwa", "ni", "katika", "za", "la", "kuwa", "hiyo",
        ],
    ),
];

const CYRILLIC: &[(&str, &[&str])] = &[
    (
        "ru",
        &[
            "и", "в", "не", "на", "что", "он", "как", "это", "был", "его", "с",
        ],
    ),
    (
        "uk",
        &[
            "і", "в", "не", "на", "що", "він", "як", "це", "був", "його", "з", "та",
        ],
    ),
    (
        "bg",
        &[
            "и", "в", "не", "на", "че", "се", "той", "като", "това", "беше", "със", "от",
        ],
    ),
    (
        "sr",
        &[
            "и", "у", "не", "на", "да", "је", "се", "као", "што", "био", "су",
        ],
    ),
    (
        "be",
        &[
            "і", "у", "не", "на", "што", "ён", "як", "гэта", "быў", "яго", "з",
        ],
    ),
    (
        "mk",
        &[
            "и", "во", "не", "на", "дека", "се", "тој", "како", "што", "беше", "од",
        ],
    ),
];

fn by_words(text: &str, langs: &[(&'static str, &[&str])]) -> Option<&'static str> {
    let mut scores = vec![0usize; langs.len()];
    let mut total = 0usize;
    for w in text
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
        .take(20_000)
    {
        total += 1;
        let w = w.to_lowercase();
        for (i, (_, words)) in langs.iter().enumerate() {
            if words.contains(&w.as_str()) {
                scores[i] += 1;
            }
        }
    }
    let mut order: Vec<usize> = (0..langs.len()).collect();
    order.sort_by(|a, b| scores[*b].cmp(&scores[*a]));
    let (best, second) = (scores[order[0]], scores[order[1]]);
    // Sure only when the winner is clearly ahead: close relatives share
    // most of their little words, and no answer beats a wrong one.
    if total >= 40 && best * 20 >= total && best * 10 >= second * 12 {
        Some(langs[order[0]].0)
    } else {
        None
    }
}

/// The language of `text` as a BCP 47 code, if it can be told.
pub fn guess(text: &str) -> Option<&'static str> {
    use Script::*;
    let mut counts: std::collections::HashMap<Script, usize> = std::collections::HashMap::new();
    let mut letters = 0usize;
    for c in text.chars().take(200_000) {
        if let Some(s) = script(c) {
            *counts.entry(s).or_default() += 1;
            letters += 1;
        }
    }
    if letters < 40 {
        return None;
    }
    let n = |s: Script| counts.get(&s).copied().unwrap_or(0);
    let has = |set: &str| {
        text.chars()
            .take(200_000)
            .filter(|c| set.contains(*c))
            .count()
    };
    // Japanese mixes Chinese characters with its own two syllabaries.
    if n(Kana) * 20 >= letters {
        return Some("ja");
    }
    let (top, count) = counts
        .iter()
        .max_by_key(|(_, n)| **n)
        .map(|(s, n)| (*s, *n))?;
    if count * 2 < letters {
        return None;
    }
    match top {
        Latin => by_words(text, LATIN),
        Cyrillic => by_words(text, CYRILLIC),
        Greek => Some("el"),
        Armenian => Some("hy"),
        Georgian => Some("ka"),
        Hebrew => Some(if has("\u{5f0}\u{5f1}\u{5f2}\u{fb1f}") * 100 > count {
            "yi"
        } else {
            "he"
        }),
        Arabic => {
            // Letters Persian and Urdu add to the Arabic alphabet.
            let urdu = has("\u{679}\u{688}\u{691}\u{6ba}\u{6d2}\u{6be}");
            let persian = has("\u{67e}\u{686}\u{698}\u{6af}\u{6cc}");
            Some(if urdu * 100 > count {
                "ur"
            } else if persian * 50 > count {
                "fa"
            } else {
                "ar"
            })
        }
        // Hindi is by far the most printed of the languages written in
        // Devanagari; Marathi and Nepali look the same from here.
        Devanagari => Some("hi"),
        Bengali => Some("bn"),
        Gurmukhi => Some("pa"),
        Gujarati => Some("gu"),
        Tamil => Some("ta"),
        Telugu => Some("te"),
        Kannada => Some("kn"),
        Malayalam => Some("ml"),
        Sinhala => Some("si"),
        Thai => Some("th"),
        Lao => Some("lo"),
        Tibetan => Some("bo"),
        Myanmar => Some("my"),
        Khmer => Some("km"),
        Ethiopic => Some("am"),
        Hangul => Some("ko"),
        Kana => Some("ja"),
        Han => Some("zh"),
    }
}
