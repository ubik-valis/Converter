//! The world's writing systems. For each language a short text is set as a
//! PDF with an embedded Unicode font and must come back letter for letter,
//! in reading order, with the right language code on the e-book.
//!
//! Nobody can test every human language; this is one sample for each major
//! script and for the languages most books are printed in.

mod common;
use common::epubcheck::validate;
use common::pdfgen::*;
use common::*;
use converter::convert_pdf;
use converter::ir::Block as B;
use converter::quality::Quality;
use unicode_normalization::UnicodeNormalization;

#[derive(Clone, Copy, PartialEq)]
enum Flow {
    /// Words separated by spaces, left to right.
    Spaced,
    /// No spaces between words: lines break anywhere.
    Unspaced,
    /// Right to left.
    Rtl,
}
use Flow::*;

/// (language code, what detection must say, how the script flows, title,
/// sentences).
type Sample = (
    &'static str,
    Option<&'static str>,
    Flow,
    &'static str,
    &'static [&'static str],
);

const SAMPLES: &[Sample] = &[
    (
        "en",
        Some("en"),
        Spaced,
        "The Harbour",
        &[
            "The harbour was quiet in the early morning.",
            "The ships had waited for the wind for three days.",
            "The captain wrote in his book that the sea is kind to no one.",
        ],
    ),
    (
        "de",
        Some("de"),
        Spaced,
        "Der Hafen",
        &[
            "Der Hafen war am frühen Morgen still.",
            "Die Schiffe warteten seit drei Tagen auf den Wind.",
            "Der Kapitän schrieb in sein Buch, dass das Meer mit niemandem gnädig ist und auch nicht sein wird.",
        ],
    ),
    (
        "fr",
        Some("fr"),
        Spaced,
        "Le port",
        &[
            "Le port était calme au petit matin.",
            "Les navires attendaient le vent depuis trois jours.",
            "Le capitaine écrivit dans son carnet que la mer n’est pas tendre pour les marins.",
        ],
    ),
    (
        "es",
        Some("es"),
        Spaced,
        "El puerto",
        &[
            "El puerto estaba tranquilo por la mañana.",
            "Los barcos esperaban el viento desde hacía tres días.",
            "El capitán escribió en su cuaderno que el mar no perdona a los que salen con prisa.",
        ],
    ),
    (
        "it",
        Some("it"),
        Spaced,
        "Il porto",
        &[
            "Il porto era tranquillo di primo mattino.",
            "Le navi aspettavano il vento da tre giorni.",
            "Il capitano scrisse nel suo quaderno che il mare non perdona chi parte di fretta.",
        ],
    ),
    (
        "nl",
        Some("nl"),
        Spaced,
        "De haven",
        &[
            "De haven was stil in de vroege ochtend.",
            "De schepen wachtten al drie dagen op de wind.",
            "De kapitein schreef in zijn boek dat de zee voor niemand genadig is, en dat het niet anders zal zijn.",
        ],
    ),
    (
        "pt",
        Some("pt"),
        Spaced,
        "O porto",
        &[
            "O porto estava calmo de manhã cedo.",
            "Os navios esperavam o vento há três dias.",
            "O capitão escreveu no seu caderno que o mar não perdoa os que partem com pressa para o sul.",
        ],
    ),
    (
        "sv",
        Some("sv"),
        Spaced,
        "Hamnen",
        &[
            "Hamnen var stilla tidigt på morgonen.",
            "Fartygen hade väntat på vinden i tre dagar.",
            "Kaptenen skrev i sin bok att havet inte är nådigt mot någon och att det är som det är.",
        ],
    ),
    (
        "da",
        Some("da"),
        Spaced,
        "Havnen",
        &[
            "Havnen var stille tidligt om morgenen.",
            "Skibene havde ventet på vinden i tre dage.",
            "Kaptajnen skrev i sin bog, at havet ikke er nådigt mod nogen, og at det blev værre af at vente.",
        ],
    ),
    (
        "nb",
        Some("nb"),
        Spaced,
        "Havnen",
        &[
            "Havnen var stille tidlig om morgenen.",
            "Skipene hadde ventet på vinden i tre dager.",
            "Kapteinen skrev i boken sin at havet ikke er nådig mot noen, og at det ble verre av å vente.",
        ],
    ),
    (
        "is",
        Some("is"),
        Spaced,
        "Höfnin",
        &[
            "Höfnin var kyrr snemma morguns.",
            "Skipin höfðu beðið eftir vindi í þrjá daga.",
            "Skipstjórinn skrifaði í bók sína að hafið væri engum gott og það er satt.",
        ],
    ),
    (
        "fi",
        Some("fi"),
        Spaced,
        "Satama",
        &[
            "Satama oli hiljainen varhain aamulla.",
            "Laivat olivat odottaneet tuulta kolme päivää.",
            "Kapteeni kirjoitti kirjaansa, että meri ei ole armollinen kenellekään, ja niin se on aina ollut.",
        ],
    ),
    (
        "et",
        Some("et"),
        Spaced,
        "Sadam",
        &[
            "Sadam oli varahommikul vaikne.",
            "Laevad olid kolm päeva tuult oodanud.",
            "Kapten kirjutas oma raamatusse, et meri ei halasta kellelegi, aga see on nii.",
        ],
    ),
    (
        "lt",
        Some("lt"),
        Spaced,
        "Uostas",
        &[
            "Uostas ankstų rytą buvo tylus.",
            "Laivai jau tris dienas laukė vėjo.",
            "Kapitonas užrašė savo knygoje, kad jūra niekam nėra gailestinga, ir tai buvo tiesa.",
        ],
    ),
    (
        "lv",
        Some("lv"),
        Spaced,
        "Osta",
        &[
            "Osta agrā rītā bija klusa.",
            "Kuģi jau trīs dienas gaidīja vēju.",
            "Kapteinis ierakstīja savā grāmatā, ka jūra nevienam nav žēlīga, un tas bija par daudz.",
        ],
    ),
    (
        "pl",
        Some("pl"),
        Spaced,
        "Port",
        &[
            "Port był cichy wczesnym rankiem.",
            "Statki czekały na wiatr od trzech dni.",
            "Kapitan zapisał w zeszycie, że morze nie jest łaskawe dla nikogo i że tak się to zawsze kończy.",
        ],
    ),
    (
        "cs",
        Some("cs"),
        Spaced,
        "Přístav",
        &[
            "Přístav byl časně ráno tichý.",
            "Lodě čekaly na vítr už tři dny.",
            "Kapitán si zapsal do sešitu, že moře není k nikomu laskavé a že se to tak vždycky stane, když je člověk sám.",
        ],
    ),
    (
        "sk",
        Some("sk"),
        Spaced,
        "Prístav",
        &[
            "Prístav bol skoro ráno tichý.",
            "Lode čakali na vietor už tri dni.",
            "Kapitán si zapísal do zošita, že more nie je k nikomu láskavé a že sa to tak vždy stane, keď je človek sám ako on.",
        ],
    ),
    (
        "hu",
        Some("hu"),
        Spaced,
        "A kikötő",
        &[
            "A kikötő kora reggel csendes volt.",
            "A hajók három napja vártak a szélre.",
            "A kapitány azt írta a füzetébe, hogy a tenger nem kegyes senkihez, és hogy ez az egy dolog nem változik meg.",
        ],
    ),
    (
        "ro",
        Some("ro"),
        Spaced,
        "Portul",
        &[
            "Portul era liniștit în zori.",
            "Corăbiile așteptau vântul de trei zile.",
            "Căpitanul a scris în caietul său că marea nu este blândă cu nimeni și că nu se poate pleca la drum din port.",
        ],
    ),
    (
        "hr",
        Some("hr"),
        Spaced,
        "Luka",
        &[
            "Luka je bila tiha u rano jutro.",
            "Brodovi su tri dana čekali vjetar.",
            "Kapetan je zapisao u bilježnicu da more nije milostivo ni prema kome, ali da se na to čovjek navikne kao što se navikne na sve.",
        ],
    ),
    (
        "ca",
        Some("ca"),
        Spaced,
        "El port",
        &[
            "El port era tranquil a primera hora del matí.",
            "Els vaixells esperaven el vent des de feia tres dies.",
            "El capità va escriure que la mar no és amable amb ningú, però que els homes hi tornen per la força i la calma.",
        ],
    ),
    (
        "tr",
        Some("tr"),
        Spaced,
        "Liman",
        &[
            "Liman sabahın erken saatlerinde sessizdi.",
            "Gemiler üç gündür rüzgârı bekliyordu.",
            "Kaptan defterine denizin kimseye acımadığını yazdı, ama bu çok eski bir söz gibi geldi ve herkes bunu bildi.",
        ],
    ),
    (
        "id",
        Some("id"),
        Spaced,
        "Pelabuhan",
        &[
            "Pelabuhan itu sunyi pada pagi hari.",
            "Kapal menunggu angin selama tiga hari.",
            "Kapten menulis di bukunya bahwa laut tidak ramah dengan siapa pun yang datang dari kota dan ini untuk selamanya.",
        ],
    ),
    (
        "vi",
        Some("vi"),
        Spaced,
        "Bến cảng",
        &[
            "Bến cảng yên tĩnh vào buổi sáng sớm.",
            "Những con tàu đã chờ gió ba ngày.",
            "Thuyền trưởng viết trong sổ rằng biển không thương một người nào và đó là điều có thật của những người đi biển.",
        ],
    ),
    (
        "sw",
        Some("sw"),
        Spaced,
        "Bandari",
        &[
            "Bandari ilikuwa kimya asubuhi na mapema.",
            "Meli zilisubiri upepo kwa siku tatu.",
            "Nahodha aliandika katika daftari lake kuwa bahari haina huruma kwa mtu ya aina hiyo na ni jambo la kweli.",
        ],
    ),
    (
        "ru",
        Some("ru"),
        Spaced,
        "Гавань",
        &[
            "Гавань была тихой ранним утром.",
            "Корабли уже три дня ждали ветра.",
            "Капитан записал в тетради, что море не щадит никого и что он это знал, как знал его отец.",
        ],
    ),
    (
        "uk",
        Some("uk"),
        Spaced,
        "Гавань",
        &[
            "Гавань була тихою рано вранці.",
            "Кораблі вже три дні чекали на вітер.",
            "Капітан записав у зошиті, що море не жаліє нікого і що він це знав, як знав його батько.",
        ],
    ),
    (
        "bg",
        Some("bg"),
        Spaced,
        "Пристанището",
        &[
            "Пристанището беше тихо рано сутринта.",
            "Корабите чакаха вятъра от три дни.",
            "Капитанът записа в тетрадката, че морето не жали никого и че той знаеше това като баща си.",
        ],
    ),
    (
        "sr",
        Some("sr"),
        Spaced,
        "Лука",
        &[
            "Лука је била тиха у рано јутро.",
            "Бродови су три дана чекали ветар.",
            "Капетан је записао у свеску да море не жали никога и да се на то човек навикне као што се навикне на све.",
        ],
    ),
    (
        "mn",
        None,
        Spaced,
        "Боомт",
        &[
            "Боомт өглөө эрт нам гүм байв.",
            "Хөлөг онгоцууд гурван өдөр салхи хүлээв.",
            "Ахмад тэмдэглэлдээ далай хэнийг ч өршөөдөггүй гэж бичжээ.",
        ],
    ),
    (
        "el",
        Some("el"),
        Spaced,
        "Το λιμάνι",
        &[
            "Το λιμάνι ήταν ήσυχο νωρίς το πρωί.",
            "Τα πλοία περίμεναν τον άνεμο τρεις μέρες.",
            "Ο καπετάνιος έγραψε στο τετράδιό του ότι η θάλασσα δεν λυπάται κανέναν.",
        ],
    ),
    (
        "hy",
        Some("hy"),
        Spaced,
        "Նավահանգիստը",
        &[
            "Նավահանգիստը վաղ առավոտյան խաղաղ էր։",
            "Նավերը երեք օր սպասում էին քամուն։",
            "Նավապետը գրեց իր տետրում, որ ծովը ոչ ոքի չի խնայում։",
        ],
    ),
    (
        "ka",
        Some("ka"),
        Spaced,
        "ნავსადგური",
        &[
            "ნავსადგური დილით ადრე მშვიდი იყო.",
            "გემები სამი დღე ელოდნენ ქარს.",
            "კაპიტანმა თავის რვეულში ჩაწერა, რომ ზღვა არავის ინდობს.",
        ],
    ),
    (
        "he",
        Some("he"),
        Rtl,
        "הנמל",
        &[
            "הנמל היה שקט בשעות הבוקר המוקדמות.",
            "הספינות חיכו לרוח שלושה ימים.",
            "הקברניט כתב ביומנו בשנת 1902 שהים אינו מרחם על איש.",
        ],
    ),
    (
        "ar",
        Some("ar"),
        Rtl,
        "الميناء",
        &[
            "كان الميناء هادئا في الصباح الباكر.",
            "انتظرت السفن الريح ثلاثة أيام.",
            "كتب القبطان في دفتره عام 1902 أن البحر (كما قال) لا يرحم أحدا.",
        ],
    ),
    (
        "fa",
        Some("fa"),
        Rtl,
        "بندر",
        &[
            "بندر در صبح زود آرام بود.",
            "کشتی\u{200c}ها سه روز منتظر باد بودند.",
            "ناخدا در دفترش نوشت که دریا به هیچ\u{200c}کس رحم نمی\u{200c}کند.",
        ],
    ),
    (
        "ur",
        Some("ur"),
        Rtl,
        "بندرگاہ",
        &[
            "بندرگاہ صبح سویرے خاموش تھی۔",
            "جہاز تین دن سے ہوا کا انتظار کر رہے تھے۔",
            "کپتان نے اپنی ڈائری میں لکھا کہ سمندر کسی پر رحم نہیں کرتا۔",
        ],
    ),
    (
        "hi",
        Some("hi"),
        Spaced,
        "बंदरगाह",
        &[
            "सुबह के समय बंदरगाह शांत था।",
            "जहाज़ तीन दिन से हवा का इंतज़ार कर रहे थे।",
            "कप्तान ने अपनी डायरी में लिखा कि समुद्र किसी पर दया नहीं करता।",
        ],
    ),
    (
        "bn",
        Some("bn"),
        Spaced,
        "বন্দর",
        &[
            "ভোরবেলা বন্দর শান্ত ছিল।",
            "জাহাজগুলো তিন দিন ধরে বাতাসের অপেক্ষায় ছিল।",
            "ক্যাপ্টেন তার খাতায় লিখলেন যে সমুদ্র কাউকে দয়া করে না।",
        ],
    ),
    (
        "pa",
        Some("pa"),
        Spaced,
        "ਬੰਦਰਗਾਹ",
        &[
            "ਸਵੇਰੇ ਬੰਦਰਗਾਹ ਸ਼ਾਂਤ ਸੀ।",
            "ਜਹਾਜ਼ ਤਿੰਨ ਦਿਨਾਂ ਤੋਂ ਹਵਾ ਦੀ ਉਡੀਕ ਕਰ ਰਹੇ ਸਨ।",
        ],
    ),
    (
        "gu",
        Some("gu"),
        Spaced,
        "બંદર",
        &[
            "વહેલી સવારે બંદર શાંત હતું.",
            "વહાણો ત્રણ દિવસથી પવનની રાહ જોતાં હતાં.",
        ],
    ),
    (
        "ta",
        Some("ta"),
        Spaced,
        "துறைமுகம்",
        &[
            "அதிகாலையில் துறைமுகம் அமைதியாக இருந்தது.",
            "கப்பல்கள் மூன்று நாட்களாக காற்றுக்காகக் காத்திருந்தன.",
            "கடல் யாருக்கும் இரக்கம் காட்டாது என்று கேப்டன் எழுதினார்.",
        ],
    ),
    (
        "te",
        Some("te"),
        Spaced,
        "ఓడరేవు",
        &[
            "తెల్లవారుజామున ఓడరేవు ప్రశాంతంగా ఉంది.",
            "ఓడలు మూడు రోజులుగా గాలి కోసం ఎదురుచూశాయి.",
            "సముద్రం ఎవరిపైనా దయ చూపదని కెప్టెన్ రాశాడు.",
        ],
    ),
    (
        "kn",
        Some("kn"),
        Spaced,
        "ಬಂದರು",
        &[
            "ಮುಂಜಾನೆ ಬಂದರು ಶಾಂತವಾಗಿತ್ತು.",
            "ಹಡಗುಗಳು ಮೂರು ದಿನಗಳಿಂದ ಗಾಳಿಗಾಗಿ ಕಾಯುತ್ತಿದ್ದವು.",
        ],
    ),
    (
        "ml",
        Some("ml"),
        Spaced,
        "തുറമുഖം",
        &[
            "അതിരാവിലെ തുറമുഖം ശാന്തമായിരുന്നു.",
            "കപ്പലുകൾ മൂന്ന് ദിവസം കാറ്റിനായി കാത്തിരുന്നു.",
        ],
    ),
    (
        "si",
        Some("si"),
        Spaced,
        "වරාය",
        &["උදෑසන වරාය නිහඬව තිබුණි.", "නැව් දින තුනක් සුළඟ එනතුරු බලා සිටියේය."],
    ),
    (
        "am",
        Some("am"),
        Spaced,
        "ወደቡ",
        &["ወደቡ በማለዳ ጸጥ ያለ ነበር።", "መርከቦቹ ለሦስት ቀናት ነፋስ ጠበቁ።"],
    ),
    (
        "ko",
        Some("ko"),
        Spaced,
        "항구",
        &[
            "항구는 이른 아침에 고요했다.",
            "배들은 사흘 동안 바람을 기다렸다.",
            "선장은 바다가 누구에게도 자비롭지 않다고 공책에 적었다.",
        ],
    ),
    (
        "ja",
        Some("ja"),
        Unspaced,
        "港",
        &[
            "港は早朝には静かだった。",
            "船は三日間、風を待っていた。",
            "船長は、海は誰にも情けをかけないと帳面に書いた。",
        ],
    ),
    (
        "zh",
        Some("zh"),
        Unspaced,
        "港口",
        &[
            "清晨的港口十分安静。",
            "船只已经等了三天的风。",
            "船长在本子上写道，大海对谁都不留情。",
        ],
    ),
    (
        "th",
        Some("th"),
        Unspaced,
        "ท่าเรือ",
        &[
            "ท่าเรือเงียบสงบในยามเช้าตรู่",
            "เรือทั้งหลายรอลมมาสามวันแล้ว",
            "กัปตันเขียนในสมุดว่าทะเลไม่เคยปรานีใคร",
        ],
    ),
    (
        "lo",
        Some("lo"),
        Unspaced,
        "ທ່າເຮືອ",
        &["ທ່າເຮືອງຽບສະຫງົບໃນຕອນເຊົ້າ", "ເຮືອລໍຖ້າລົມມາສາມມື້ແລ້ວ"],
    ),
    (
        "km",
        Some("km"),
        Unspaced,
        "កំពង់ផែ",
        &["កំពង់ផែស្ងប់ស្ងាត់នៅពេលព្រឹកព្រលឹម", "នាវារង់ចាំខ្យល់អស់បីថ្ងៃ"],
    ),
    (
        "my",
        Some("my"),
        Unspaced,
        "ဆိပ်ကမ်း",
        &["ဆိပ်ကမ်းသည်နံနက်စောစောတွင်တိတ်ဆိတ်နေသည်။", "သင်္ဘောများသည်လေကိုသုံးရက်စောင့်ခဲ့သည်။"],
    ),
    (
        "bo",
        Some("bo"),
        Unspaced,
        "གྲུ་ཁ།",
        &[
            "གྲུ་ཁ་དེ་ཞོགས་པ་སྔ་མོར་ཁུ་སིམ་པོ་ཡོད།",
            "གྲུ་གཟིངས་རྣམས་ཉིན་གསུམ་རིང་རླུང་ལ་སྒུག་བསྡད།",
        ],
    ),
];

const SIZE: f32 = 11.0;
const LEFT: f32 = 72.0;
const RIGHT: f32 = 523.0;

/// What a PDF holds of right-to-left text: the letters in the order they
/// are drawn, left to right. Numbers keep their own direction and
/// brackets face the other way.
fn drawn(logical: &str) -> String {
    let rev: Vec<char> = logical.chars().rev().collect();
    let mut out: Vec<char> = Vec::with_capacity(rev.len());
    let mut i = 0;
    while i < rev.len() {
        if rev[i].is_ascii_digit() {
            let mut j = i;
            while j < rev.len() && rev[j].is_ascii_digit() {
                j += 1;
            }
            out.extend(rev[i..j].iter().rev());
            i = j;
        } else {
            out.push(match rev[i] {
                '(' => ')',
                ')' => '(',
                c => c,
            });
            i += 1;
        }
    }
    out.into_iter().collect()
}

fn wrap(text: &str, flow: Flow) -> Vec<String> {
    let room = RIGHT - LEFT;
    let mut lines = Vec::new();
    let mut cur = String::new();
    if flow == Unspaced {
        for c in text.chars() {
            if text_w(&cur, Style::Regular, SIZE) + char_w(c, Style::Regular) * SIZE / 1000.0 > room
            {
                lines.push(std::mem::take(&mut cur));
            }
            cur.push(c);
        }
    } else {
        for word in text.split(' ') {
            let trial = if cur.is_empty() {
                word.to_string()
            } else {
                format!("{cur} {word}")
            };
            if text_w(&trial, Style::Regular, SIZE) > room && !cur.is_empty() {
                lines.push(std::mem::replace(&mut cur, word.to_string()));
            } else {
                cur = trial;
            }
        }
    }
    lines.push(cur);
    lines
}

/// A heading and three paragraphs of the sample, and the PDF page showing
/// them.
fn book(sample: &Sample) -> (Vec<String>, Vec<u8>) {
    let (_, _, flow, title, sentences) = *sample;
    let glue = if flow == Unspaced { "" } else { " " };
    let paragraphs: Vec<String> = (0..3)
        .map(|k| {
            (0..8)
                .map(|n| sentences[(n + k) % sentences.len()])
                .collect::<Vec<_>>()
                .join(glue)
        })
        .collect();
    let mut items = Vec::new();
    let mut y = 760.0;
    let mut put = |text: &str, size: f32, style: Style, y: f32| {
        let (text, x) = if flow == Rtl {
            let t = drawn(text);
            let x = RIGHT - text_w(&t, style, size);
            (t, x)
        } else {
            (text.to_string(), LEFT)
        };
        items.push(Item::Line(LineItem {
            x,
            y,
            size,
            word_space: 0.0,
            segs: vec![Seg::new(style, text)],
        }));
    };
    put(title, 20.0, Style::Bold, y);
    y -= 34.0;
    for p in &paragraphs {
        for line in wrap(p, flow) {
            put(&line, SIZE, Style::Regular, y);
            y -= 15.0;
        }
        y -= 11.0;
    }
    assert!(y > 60.0, "sample does not fit the page");
    let pdf = PdfDoc {
        pages: vec![Page {
            w: 595.0,
            h: 842.0,
            items,
        }],
        opts: FileOpts {
            font_kind: FontKind::Type0,
            ..Default::default()
        },
        ..Default::default()
    }
    .build();
    let mut want = vec![title.to_string()];
    want.extend(paragraphs);
    (want, pdf)
}

fn nfc(s: &str) -> String {
    s.nfc().collect()
}

#[test]
fn every_script_comes_back_letter_for_letter() {
    let mut failures = Vec::new();
    for sample in SAMPLES {
        let (code, detect, flow, ..) = *sample;
        let (want, pdf) = book(sample);
        let conv = convert_pdf(pdf, &options()).expect("conversion failed");
        let got = texts(&conv.document);
        let want: Vec<String> = want.iter().map(|s| nfc(s)).collect();
        if got != want {
            let k = (0..want.len().max(got.len()))
                .find(|k| got.get(*k) != want.get(*k))
                .unwrap();
            failures.push(format!(
                "{code}: text differs in block {k}\n  want {:?}\n  got  {:?}",
                want.get(k),
                got.get(k)
            ));
            continue;
        }
        if !matches!(conv.document.blocks[0], B::Heading { .. }) {
            failures.push(format!("{code}: the title is not a heading"));
        }
        let lang = conv.document.language.as_str();
        if lang != detect.unwrap_or("und") {
            failures.push(format!("{code}: language detected as {lang}"));
        }
        if conv.quality != Quality::Good {
            failures.push(format!("{code}: {:?}", conv.issues));
        }
        let epub = validate(&conv.epub);
        let page = epub.spine_xhtml();
        if (flow == Rtl) != page.contains("dir=\"rtl\"") {
            failures.push(format!("{code}: wrong text direction on the page"));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} languages failed:\n{}",
        failures.len(),
        SAMPLES.len(),
        failures.join("\n")
    );
}

#[test]
fn a_quoted_phrase_in_the_other_direction_is_turned_round() {
    // English with a Hebrew name in it: only the name is stored backwards.
    let name = "הנמל הישן";
    let line = |s: &str, y: f32| {
        Item::Line(LineItem {
            x: LEFT,
            y,
            size: SIZE,
            word_space: 0.0,
            segs: vec![Seg::new(Style::Regular, s)],
        })
    };
    let items = vec![
        line(
            &format!("The old harbour is called {} in the", drawn(name)),
            700.0,
        ),
        line("books of that time, and nobody knows why.", 685.0),
    ];
    let pdf = PdfDoc {
        pages: vec![Page {
            w: 595.0,
            h: 842.0,
            items,
        }],
        opts: FileOpts {
            font_kind: FontKind::Type0,
            ..Default::default()
        },
        ..Default::default()
    }
    .build();
    let conv = convert_pdf(pdf, &options()).unwrap();
    assert_eq!(
        texts(&conv.document),
        vec![format!(
            "The old harbour is called {name} in the books of that time, and nobody knows why."
        )]
    );
}

#[test]
fn accents_stored_as_separate_marks_are_joined_to_their_letters() {
    // Some typesetters draw "é" as "e" plus a combining accent.
    let stored = "Le cafe\u{301} e\u{301}tait ferme\u{301} ce matin, et la ville dormait encore sous la neige.";
    let pdf = PdfDoc {
        pages: vec![Page {
            w: 595.0,
            h: 842.0,
            items: vec![Item::Line(LineItem {
                x: LEFT,
                y: 700.0,
                size: SIZE,
                word_space: 0.0,
                segs: vec![Seg::new(Style::Regular, stored)],
            })],
        }],
        opts: FileOpts {
            font_kind: FontKind::Type0,
            ..Default::default()
        },
        ..Default::default()
    }
    .build();
    let conv = convert_pdf(pdf, &options()).unwrap();
    assert_eq!(
        texts(&conv.document),
        vec!["Le café était fermé ce matin, et la ville dormait encore sous la neige.".to_string()]
    );
}
