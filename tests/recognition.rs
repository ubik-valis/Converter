//! Scanned pages: pictures of text are read by text recognition and then
//! converted like any other page.

mod common;
use common::epubcheck::validate;
use common::pdfgen::*;
use common::*;
use converter::ir::Block as B;
use converter::ocr::{self, Line, Page as Seen, Recognizer, Word};
use converter::quality::Quality;
use converter::{Options, convert_pdf, convert_pdf_with};

/// A PDF whose pages are nothing but one grey picture each.
fn scan_pdf(pictures: Vec<(u32, u32, Vec<u8>)>) -> Vec<u8> {
    let pages = (0..pictures.len())
        .map(|n| Page {
            w: 595.0,
            h: 842.0,
            items: vec![Item::Image {
                x: 0.0,
                y: 0.0,
                w: 595.0,
                h: 842.0,
                img: n,
            }],
        })
        .collect();
    let images = pictures
        .into_iter()
        .map(|(w, h, data)| ImageSpec::Raw {
            w,
            h,
            cs: ColorSpace::Gray,
            bpc: 8,
            data,
            smask: None,
        })
        .collect();
    PdfDoc {
        pages,
        images,
        ..Default::default()
    }
    .build()
}

fn blank() -> (u32, u32, Vec<u8>) {
    (40, 56, vec![235; 40 * 56])
}

/// Stands in for real recognition: reports a fixed page of lines.
struct Typed(Vec<(f32, f32, &'static str)>);

impl Recognizer for Typed {
    fn recognize(&self, _image: &[u8]) -> Result<Seen, String> {
        Ok(Seen::of(
            self.0
                .iter()
                .map(|(top, height, text)| {
                    // Words laid out left to right at 1.1 % of the width per letter.
                    let mut x = 0.12;
                    let words = text
                        .split(' ')
                        .map(|w| {
                            let width = w.chars().count() as f32 * 0.011 * height / 0.014;
                            let word = Word {
                                text: w.to_string(),
                                x0: x,
                                x1: x + width,
                            };
                            x += width + 0.006;
                            word
                        })
                        .collect();
                    // A line without descenders has a shorter box.
                    let hangs = text.chars().any(|c| "gjpqy,;".contains(c));
                    Line {
                        top: *top,
                        bottom: top + if hangs { *height } else { height * 0.82 },
                        words,
                        sure: 0.99,
                        base: None,
                    }
                })
                .collect(),
        ))
    }
}

fn typed_page() -> Typed {
    Typed(vec![
        (0.100, 0.030, "The Lighthouse Keeper"),
        (
            0.160,
            0.014,
            "Nobody in the village remembered who had built the lighthouse. It",
        ),
        (
            0.180,
            0.014,
            "stood on the last rock before the open sea, and every evening its",
        ),
        (0.200, 0.014, "lamp was lit by a man who rarely spoke."),
        (
            0.235,
            0.014,
            "The fishermen said he counted the waves. The children said he was",
        ),
        (
            0.255,
            0.014,
            "waiting for a ship that had sailed forty years ago and had never",
        ),
        (0.275, 0.014, "returned to the harbour."),
    ])
}

#[test]
fn a_scanned_page_becomes_text() {
    let pdf = scan_pdf(vec![blank(), blank()]);
    let c = convert_pdf_with(pdf, &options(), Some(&typed_page())).unwrap();
    assert_eq!(
        texts(&c.document),
        vec![
            "The Lighthouse Keeper",
            "Nobody in the village remembered who had built the lighthouse. It stood on the last rock before the open sea, and every evening its lamp was lit by a man who rarely spoke.",
            "The fishermen said he counted the waves. The children said he was waiting for a ship that had sailed forty years ago and had never returned to the harbour.",
            "The Lighthouse Keeper",
            "Nobody in the village remembered who had built the lighthouse. It stood on the last rock before the open sea, and every evening its lamp was lit by a man who rarely spoke.",
            "The fishermen said he counted the waves. The children said he was waiting for a ship that had sailed forty years ago and had never returned to the harbour.",
        ]
    );
    assert!(matches!(c.document.blocks[0], B::Heading { .. }));
    // The page pictures are gone, and the book says how its text came about.
    assert!(c.document.assets.is_empty());
    let codes: Vec<&str> = c.issues.iter().map(|i| i.code).collect();
    assert_eq!(codes, vec!["recognized"]);
    assert!(c.warnings[0].starts_with("2 scanned pages were read by automatic text recognition"));
    assert_eq!(c.quality, Quality::Check);
    validate(&c.epub);
}

#[test]
fn without_recognition_a_scan_stays_pictures() {
    let pdf = scan_pdf(vec![blank(), blank(), blank()]);
    let c = convert_pdf_with(pdf, &options(), None).unwrap();
    assert_eq!(c.issues[0].code, "scan");
    assert_eq!(c.quality, Quality::Poor);
    assert_eq!(c.document.assets.len(), 1);

    // Switched off by the caller: the same.
    let pdf = scan_pdf(vec![blank(), blank(), blank()]);
    let off = Options {
        no_text_recognition: true,
        ..options()
    };
    let c = convert_pdf(pdf, &off).unwrap();
    assert_eq!(c.issues[0].code, "scan");
}

#[test]
fn a_photograph_with_a_few_words_in_it_stays_a_picture() {
    let pdf = scan_pdf(vec![blank(), blank(), blank()]);
    let sign = Typed(vec![(0.4, 0.03, "No entry")]);
    let c = convert_pdf_with(pdf, &options(), Some(&sign)).unwrap();
    assert_eq!(c.document.assets.len(), 1);
    assert!(c.issues.iter().all(|i| i.code != "recognized"));
}

#[test]
fn pages_that_already_have_text_are_not_read_again() {
    struct Never;
    impl Recognizer for Never {
        fn recognize(&self, _: &[u8]) -> Result<Seen, String> {
            panic!("recognition must not run on a page with text");
        }
    }
    let blocks = common::typeset::article(3, 2, 3);
    let (pages, _) = common::typeset::typeset(&blocks, &Default::default());
    let pdf = PdfDoc {
        pages,
        ..Default::default()
    }
    .build();
    let c = convert_pdf_with(pdf, &options(), Some(&Never)).unwrap();
    assert_matches(&c, &blocks, "text PDF");
}

/// Use the models in app/models when they have been fetched.
fn use_bundled_models() {
    ocr::models::set_folder(concat!(env!("CARGO_MANIFEST_DIR"), "/app/models"));
}

/// How alike two texts are, by shared words (0 to 1).
fn alike(a: &str, b: &str) -> f32 {
    let words = |s: &str| -> Vec<String> {
        s.split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(|w| w.to_lowercase())
            .collect()
    };
    let (a, b) = (words(a), words(b));
    let hit = a.iter().filter(|w| b.contains(w)).count();
    hit as f32 / a.len().max(b.len()).max(1) as f32
}

/// The real thing, where this system has text recognition: a picture of a
/// printed page (tests/fixtures/scanned-page.png) must come back as its
/// heading and three paragraphs.
#[test]
fn the_system_reads_a_real_page() {
    use_bundled_models();
    let Some(rec) = ocr::system() else {
        eprintln!("skipped: no text recognition here (scripts/fetch_models.py)");
        return;
    };
    let png = image::load_from_memory(include_bytes!("fixtures/scanned-page.png"))
        .unwrap()
        .to_luma8();
    let (w, h) = png.dimensions();
    let pdf = scan_pdf(vec![(w, h, png.into_raw())]);
    let c = convert_pdf_with(pdf, &options(), Some(rec.as_ref())).unwrap();
    let got = texts(&c.document);
    if c.issues.iter().any(|i| i.code == "scan") {
        // Build servers without a graphics session cannot run it.
        eprintln!("skipped: text recognition returned nothing here");
        return;
    }
    let want = [
        "The Lighthouse Keeper",
        "Nobody in the village remembered who had built the lighthouse. It stood on the last rock before the open sea, and every evening its lamp was lit by a man who rarely spoke to anyone.",
        "The fishermen said he counted the waves. The children said he was waiting for a ship that had sailed forty years ago and never returned.",
        "In the winter of 1902 a storm tore the roof from the keeper's house. He moved his bed into the tower and went on lighting the lamp, as he had done every night before.",
    ];
    assert_eq!(got.len(), want.len(), "{got:#?}");
    for (g, w) in got.iter().zip(want) {
        assert!(alike(g, w) >= 0.95, "\n  want {w}\n  got  {g}");
    }
    assert!(
        matches!(c.document.blocks[0], B::Heading { .. }),
        "{got:#?}"
    );
    assert_eq!(c.document.language, "en");
    assert!(c.document.assets.is_empty());
}

/// The scanned page of a textbook (tests/fixtures/scanned-textbook.png):
/// running head, heading, text, a formula with its number, a chart with a
/// caption, a table and a page number.
#[test]
fn a_scanned_textbook_page_keeps_its_formula_chart_and_table() {
    use_bundled_models();
    if ocr::models::folder().is_none_or(|d| !d.join("layout").is_dir()) {
        eprintln!("skipped: the models are not here (scripts/fetch_models.py)");
        return;
    }
    let rec = ocr::system().unwrap();
    let png = image::load_from_memory(include_bytes!("fixtures/scanned-textbook.png"))
        .unwrap()
        .to_luma8();
    let (w, h) = png.dimensions();
    let pdf = scan_pdf(vec![(w, h, png.into_raw())]);
    let c = convert_pdf_with(pdf, &options(), Some(rec.as_ref())).unwrap();
    let shape: Vec<String> = c
        .document
        .blocks
        .iter()
        .map(|b| match b {
            B::Heading { level, .. } => format!("h{level} {}", b.text()),
            B::Image { .. } => "picture".to_string(),
            B::Table { .. } => format!("table {}", b.text().replace(['\t', '\n'], "|")),
            _ => b.text(),
        })
        .collect();
    assert_eq!(
        shape,
        vec![
            "h1 3.2 Free Fall",
            "A body released near the surface of the Earth speeds up at a steady rate as long as the air does not hold it back. Galileo showed that a heavy ball and a light one reach the ground together.",
            "The distance covered after a time t follows from the constant acceleration g:",
            // the formula with its number
            "picture",
            "The speed grows in proportion to the time, while the distance grows with its square, as the curve in Figure 3.1 shows.",
            // the chart, with the names of its axes
            "picture",
            "Figure 3.1 Distance fallen against time.",
            "h2 Measured values",
            "Table 3.2 lists the distances measured with a steel ball in the school laboratory.",
            // the table, rebuilt: its cells form an even grid
            "table Time (s)|Distance (m)|Speed (m/s)|0.5|1.23|4.9|1.0|4.91|9.8|1.5|11.04|14.7|2.0|19.62|19.6",
        ]
    );
    // Neither the running head nor the page number made it into the book.
    let all = shape.join(" ");
    assert!(!all.contains("Chapter 3") && !all.contains("47"));
    // The formula is a wide strip, the chart is not.
    let mut sizes: Vec<(u32, u32)> = c
        .document
        .assets
        .iter()
        .map(|a| (a.width, a.height))
        .collect();
    sizes.sort_by_key(|s| s.1);
    assert!(sizes[0].0 > 6 * sizes[0].1, "{sizes:?}");
    assert_eq!(sizes.len(), 2);
    assert!(sizes[1].1 > 200, "{sizes:?}");
    assert_eq!(
        c.issues.iter().map(|i| i.code).collect::<Vec<_>>(),
        vec!["recognized"]
    );
    validate(&c.epub);
}

/// A page the recogniser is not sure about is left as a picture, and one
/// it is half sure about is read but flagged.
#[test]
fn unsure_readings_are_flagged_or_left_alone() {
    struct Unsure(f32);
    impl Recognizer for Unsure {
        fn recognize(&self, image: &[u8]) -> Result<Seen, String> {
            let mut page = typed_page().recognize(image)?;
            page.sure = self.0;
            Ok(page)
        }
    }
    let c = convert_pdf_with(
        scan_pdf(vec![blank(), blank()]),
        &options(),
        Some(&Unsure(0.4)),
    )
    .unwrap();
    assert_eq!(c.issues[0].code, "scan");
    assert_eq!(c.document.assets.len(), 1);

    let c = convert_pdf_with(
        scan_pdf(vec![blank(), blank()]),
        &options(),
        Some(&Unsure(0.7)),
    )
    .unwrap();
    let codes: Vec<&str> = c.issues.iter().map(|i| i.code).collect();
    assert_eq!(codes, vec!["recognized", "recognized-unsure"]);
    assert_eq!(c.quality, Quality::Poor);
    assert!(texts(&c.document)[1].starts_with("Nobody in the village"));
}

/// When the first recogniser is unsure, the second is asked and the surer
/// one wins; what the first knew about the page's make-up is kept.
#[test]
fn the_surer_of_two_recognisers_wins() {
    struct Fixed(&'static str, f32, bool);
    impl Recognizer for Fixed {
        fn recognize(&self, _: &[u8]) -> Result<Seen, String> {
            let mut page = Typed(vec![(0.2, 0.014, self.0)]).recognize(&[])?;
            page.sure = self.1;
            if self.2 {
                page.regions.push(ocr::Region {
                    kind: ocr::Kind::Picture,
                    x0: 0.1,
                    y0: 0.5,
                    x1: 0.9,
                    y1: 0.8,
                });
            }
            Ok(page)
        }
    }
    let both = |a: f32, b: f32| ocr::Either {
        first: Box::new(Fixed("first", a, true)),
        second: Box::new(Fixed("second", b, false)),
    };
    let word = |p: Seen| p.lines[0].words[0].text.clone();
    assert_eq!(word(both(0.95, 1.0).recognize(&[]).unwrap()), "first");
    assert_eq!(word(both(0.7, 0.6).recognize(&[]).unwrap()), "first");
    let p = both(0.7, 0.99).recognize(&[]).unwrap();
    assert_eq!(word(p.clone()), "second");
    assert_eq!(p.regions.len(), 1);
}

/// Letters two texts differ in, as a share of the first (edit distance,
/// spaces ignored: Japanese has none).
fn wrong(want: &str, got: &str) -> f32 {
    let clean = |s: &str| {
        s.chars()
            .filter(|c| !c.is_whitespace())
            .collect::<Vec<char>>()
    };
    let (a, b) = (clean(want), clean(got));
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut cur = vec![i; b.len() + 1];
        for j in 1..=b.len() {
            cur[j] = (prev[j] + 1)
                .min(cur[j - 1] + 1)
                .min(prev[j - 1] + (a[i - 1] != b[j - 1]) as usize);
        }
        prev = cur;
    }
    prev[b.len()] as f32 / a.len().max(1) as f32
}

fn read_with_models(jpeg: &[u8]) -> Option<Seen> {
    use_bundled_models();
    let dir = ocr::models::folder()?;
    let models = ocr::models::load(&dir).expect("the models load");
    Some(models.recognize(jpeg).unwrap())
}

fn all_text(page: &Seen) -> String {
    page.lines
        .iter()
        .flat_map(|l| l.words.iter().map(|w| w.text.as_str()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// The models on their own, as on Windows and Linux, on worn pages: turned
/// a little, blurred, grainy, grey paper, saved as a JPEG.
#[test]
fn the_models_read_worn_pages() {
    let Some(page) = read_with_models(include_bytes!("fixtures/worn-german.jpg")) else {
        eprintln!("skipped: the models are not here (scripts/fetch_models.py)");
        return;
    };
    let paragraph = "Zweimal täglich hebt und senkt sich das Meer, weil der Mond das Wasser anzieht, das ihm zugewandt ist. Die abgewandte Seite der Erde wird schwächer angezogen, so dass dort ein zweiter Flutberg entsteht. Stehen Sonne und Mond in einer Linie, addieren sich ihre Kräfte, und die Flut fällt am höchsten aus; Seeleute nennen das Springflut. Eine Woche später ist der Unterschied zwischen Hoch- und Niedrigwasser gering. Hafenlotsen führen über diese Änderungen seit mehr als dreihundert Jahren Tabellen, größtenteils zuverlässig.";
    let want = format!("Gezeiten und Mond {paragraph} {paragraph}");
    let got = all_text(&page);
    assert!(wrong(&want, &got) <= 0.01, "{got}");
    assert!(page.sure >= 0.95, "{}", page.sure);

    let page = read_with_models(include_bytes!("fixtures/worn-japanese.jpg")).unwrap();
    let paragraph = "海は一日に二回、満ちたり引いたりします。月がこちらを向いた海の水を引っぱるからです。地球の反対側は引かれる力が弱いので、そこにも二つ目のふくらみができます。太陽と月が一直線に並ぶと、二つの力が合わさって潮は最も高くなります。船乗りはこれを大潮と呼びます。一週間後には満潮と干潮の差は小さくなります。港の水先案内人は、三百年以上も前からこの変化を表に書きとめてきました。";
    let want = format!("潮の満ち引きと月{paragraph}{paragraph}");
    let got = all_text(&page);
    assert!(wrong(&want, &got) <= 0.05, "{got}");
    assert!(page.sure >= 0.95, "{}", page.sure);
}

/// A scanned page as a one-page PDF, converted with the models alone, as
/// on Windows and Linux.
fn convert_with_models(picture: &[u8]) -> Option<converter::Conversion> {
    use_bundled_models();
    let dir = ocr::models::folder()?;
    let models = ocr::models::load(&dir).expect("the models load");
    let img = image::load_from_memory(picture).unwrap().to_luma8();
    let (w, h) = img.dimensions();
    let pdf = scan_pdf(vec![(w, h, img.into_raw())]);
    Some(convert_pdf_with(pdf, &options(), Some(&models)).unwrap())
}

/// Other writing systems have their own readers, picked by which one is
/// surest of the page. Each page is a title and the same paragraph twice;
/// it must come back as exactly that, in the right language.
#[test]
fn every_script_reader_reads_its_script() {
    // (picture, language, title, paragraph, share of letters that may be wrong)
    let pages: [(&[u8], &str, &str, &str, f32); 6] = [
        (
            include_bytes!("fixtures/worn-russian.jpg"),
            "ru",
            "Приливы и Луна",
            "Дважды в сутки море поднимается и опускается, потому что Луна притягивает воду, обращённую к ней. Противоположная сторона Земли притягивается слабее, и там возникает второй горб. Когда Солнце и Луна стоят на одной линии, их силы складываются, и приливы бывают самыми высокими. Через неделю разница между полной и малой водой невелика. Портовые лоцманы ведут таблицы этих изменений уже более трёхсот лет, задолго до того, как их сумели объяснить.",
            0.02,
        ),
        (
            include_bytes!("fixtures/worn-greek.jpg"),
            "el",
            "Οι παλίρροιες και η Σελήνη",
            "Δύο φορές την ημέρα η θάλασσα ανεβαίνει και κατεβαίνει, επειδή η Σελήνη έλκει το νερό που βρίσκεται απέναντί της. Η αντίθετη πλευρά της Γης έλκεται λιγότερο, και εκεί σχηματίζεται ένα δεύτερο εξόγκωμα. Όταν ο Ήλιος και η Σελήνη βρίσκονται στην ίδια ευθεία, οι δυνάμεις τους προστίθενται και οι παλίρροιες είναι οι υψηλότερες. Μία εβδομάδα αργότερα η διαφορά ανάμεσα στην πλημμυρίδα και την άμπωτη είναι μικρή.",
            0.03,
        ),
        (
            include_bytes!("fixtures/worn-korean.jpg"),
            "ko",
            "밀물과 썰물 그리고 달",
            "바다는 하루에 두 번 높아졌다가 낮아집니다. 달이 자기 쪽을 향한 바닷물을 끌어당기기 때문입니다. 지구의 반대쪽은 덜 끌리기 때문에 그곳에도 두 번째 물마루가 생깁니다. 해와 달이 한 줄로 서면 두 힘이 더해져 밀물이 가장 높아집니다. 뱃사람들은 이것을 사리라고 부릅니다. 일주일 뒤에는 밀물과 썰물의 차이가 작아집니다. 항구의 도선사들은 삼백 년이 넘도록 이 변화를 표로 적어 왔습니다.",
            0.04,
        ),
        (
            include_bytes!("fixtures/worn-hindi.jpg"),
            "hi",
            "ज्वार-भाटा और चंद्रमा",
            "समुद्र दिन में दो बार चढ़ता और उतरता है, क्योंकि चंद्रमा अपने सामने वाले पानी को खींचता है। पृथ्वी का दूसरा भाग कम खिंचता है, इसलिए वहाँ भी एक दूसरा उभार बनता है। जब सूर्य और चंद्रमा एक सीध में होते हैं, तो दोनों का बल जुड़ जाता है और ज्वार सबसे ऊँचा होता है। एक सप्ताह बाद ज्वार और भाटे का अंतर कम रह जाता है।",
            0.05,
        ),
        // Right to left: the readers report letters as they stand on the
        // page, and the book must have them in reading order.
        (
            include_bytes!("fixtures/worn-arabic.jpg"),
            "ar",
            "المد والجزر والقمر",
            "يرتفع البحر وينخفض مرتين في اليوم لأن القمر يجذب الماء المقابل له. أما الجانب البعيد من الأرض فيجذبه القمر بقوة أقل، فيتكون هناك انتفاخ ثان. وعندما تقع الشمس والقمر على خط واحد تجتمع قوتاهما ويبلغ المد أعلى مستوياته. وبعد أسبوع يصبح الفرق بين المد والجزر صغيرا. وقد دون مرشدو الموانئ جداول لهذه التغيرات منذ أكثر من ثلاثمائة عام.",
            0.06,
        ),
        // Marks stacked above and below the letters.
        (
            include_bytes!("fixtures/worn-thai.jpg"),
            "th",
            "น้ำขึ้นน้ำลงกับดวงจันทร์",
            "ทะเลขึ้นและลงวันละสองครั้ง เพราะดวงจันทร์ดึงน้ำด้านที่หันเข้าหา ส่วนอีกด้านหนึ่งของโลกถูกดึงน้อยกว่า จึงเกิดส่วนนูนที่สองขึ้นที่นั่น เมื่อดวงอาทิตย์และดวงจันทร์อยู่ในแนวเดียวกัน แรงทั้งสองจะรวมกันและน้ำจะขึ้นสูงที่สุด หนึ่งสัปดาห์ต่อมาความต่างระหว่างน้ำขึ้นกับน้ำลงจะน้อยลง",
            0.04,
        ),
    ];
    for (picture, language, title, paragraph, allowed) in pages {
        let Some(c) = convert_with_models(picture) else {
            eprintln!("skipped: the models are not here (scripts/fetch_models.py)");
            return;
        };
        let got = texts(&c.document);
        let want = [title, paragraph, paragraph];
        assert_eq!(got.len(), 3, "{language}: {got:#?}");
        let (want, got) = (want.join(" "), got.join(" "));
        let off = wrong(&want, &got);
        assert!(off <= allowed, "{language}: {off} wrong\n{got}");
        assert_eq!(c.document.language, language);
        assert!(c.issues.iter().any(|i| i.code == "recognized"));
    }
}

/// A long scan reports each page before it is read, and stops when told
/// to: nothing is made of a book that was stopped.
#[test]
fn a_long_scan_reports_its_pages_and_can_be_stopped() {
    let pdf = scan_pdf(vec![blank(), blank(), blank()]);
    let rec = typed_page();

    let mut seen = Vec::new();
    let done = converter::convert_pdf_watched(pdf.clone(), &options(), Some(&rec), &mut |p| {
        seen.push((p.page, p.pages));
        true
    });
    assert!(done.is_ok());
    assert_eq!(seen, vec![(1, 3), (2, 3), (3, 3)]);

    let mut asked = 0;
    let stopped = converter::convert_pdf_watched(pdf, &options(), Some(&rec), &mut |p| {
        asked += 1;
        p.page < 2
    });
    assert!(matches!(stopped, Err(converter::Error::Cancelled)));
    assert_eq!(asked, 2);
}
