//! List number formats beyond Latin letters and roman numerals: ordinals, number words,
//! full-width and enclosed digits, CJK counting and digits, cyclic CJK signs, kana, Hangul,
//! Cyrillic letters and Vietnamese counting words.

/// `n` in format `fmt`, or `None` when the format is not one of these (or `n` is out of its
/// range, where Word also falls back to decimal).
pub(super) fn format(n: i64, fmt: &str) -> Option<String> {
    if n < 1 {
        return None;
    }
    let small = |max: i64| (n <= max).then_some(n as u32);
    Some(match fmt {
        "ordinal" => ordinal(n),
        "cardinalText" => capital(&words(n)?),
        "ordinalText" => capital(&ordinal_words(n)?),
        "hex" => format!("{n:X}"),
        "decimalFullWidth" | "decimalFullWidth2" => map_digits(n, |d| char_at(0xFF10, d)),
        "decimalEnclosedCircle" | "decimalEnclosedCircleChinese" => {
            char_at(0x2460, small(20)? - 1).to_string()
        }
        "decimalEnclosedParen" => char_at(0x2474, small(20)? - 1).to_string(),
        "decimalEnclosedFullstop" => char_at(0x2488, small(20)? - 1).to_string(),
        "ideographEnclosedCircle" => char_at(0x3280, small(10)? - 1).to_string(),
        "ideographDigital"
        | "taiwaneseDigital"
        | "japaneseDigitalTenThousand"
        | "koreanDigital2" => map_digits(n, |d| CJK_DIGITS[d as usize]),
        "chineseCounting"
        | "chineseCountingThousand"
        | "japaneseCounting"
        | "taiwaneseCounting"
        | "taiwaneseCountingThousand" => counting(n, &CJK_DIGITS, ['十', '百', '千'])?,
        "chineseLegalSimplified" => counting(n, &LEGAL_SIMPLIFIED, ['拾', '佰', '仟'])?,
        "ideographLegalTraditional" | "japaneseLegal" => {
            counting(n, &LEGAL_TRADITIONAL, ['拾', '佰', '仟'])?
        }
        "koreanDigital" => map_digits(n, |d| HANGUL_DIGITS[d as usize]),
        "koreanCounting" | "koreanLegal" => counting(n, &HANGUL_DIGITS, ['십', '백', '천'])?,
        "ideographTraditional" => STEMS[small(10)? as usize - 1].to_string(),
        "ideographZodiac" => BRANCHES[small(12)? as usize - 1].to_string(),
        "ideographZodiacTraditional" => {
            let i = small(60)? as usize - 1;
            format!("{}{}", STEMS[i % 10], BRANCHES[i % 12])
        }
        "aiueo" | "aiueoFullWidth" => cycle(AIUEO, n),
        "iroha" | "irohaFullWidth" => cycle(IROHA, n),
        "ganada" => cycle(GANADA, n),
        "chosung" => cycle(CHOSUNG, n),
        "russianLower" => cycle(RUSSIAN, n),
        "russianUpper" => cycle(RUSSIAN, n).to_uppercase(),
        "thaiNumbers" => map_digits(n, |d| char_at(0x0E50, d)),
        "hindiNumbers" => map_digits(n, |d| char_at(0x0966, d)),
        "numberInDash" => format!("- {n} -"),
        "vietnameseCounting" => vietnamese(n)?,
        _ => return None,
    })
}

const CJK_DIGITS: [char; 10] = ['〇', '一', '二', '三', '四', '五', '六', '七', '八', '九'];
const LEGAL_SIMPLIFIED: [char; 10] = ['零', '壹', '贰', '叁', '肆', '伍', '陆', '柒', '捌', '玖'];
const LEGAL_TRADITIONAL: [char; 10] = ['零', '壹', '貳', '參', '肆', '伍', '陸', '柒', '捌', '玖'];
const HANGUL_DIGITS: [char; 10] = ['영', '일', '이', '삼', '사', '오', '육', '칠', '팔', '구'];
const STEMS: [char; 10] = ['甲', '乙', '丙', '丁', '戊', '己', '庚', '辛', '壬', '癸'];
const BRANCHES: [char; 12] = [
    '子', '丑', '寅', '卯', '辰', '巳', '午', '未', '申', '酉', '戌', '亥',
];
const AIUEO: &str =
    "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲン";
const IROHA: &str = "イロハニホヘトチリヌルヲワカヨタレソツネナラムウヰノオクヤマケフコエテアサキユメミシヱヒモセス";
const GANADA: &str = "가나다라마바사아자차카타파하";
const CHOSUNG: &str = "ㄱㄴㄷㄹㅁㅂㅅㅇㅈㅊㅋㅌㅍㅎ";
/// The Cyrillic alphabet as Word counts list items (without ё, й, ъ, ы, ь).
const RUSSIAN: &str = "абвгдежзиклмнопрстуфхцчшщэюя";

fn char_at(base: u32, i: u32) -> char {
    char::from_u32(base + i).unwrap_or('?')
}

fn map_digits(n: i64, f: impl Fn(u32) -> char) -> String {
    n.to_string()
        .chars()
        .map(|c| f(c.to_digit(10).unwrap_or(0)))
        .collect()
}

/// a … z, then aa … zz, as Word repeats letters (any alphabet).
fn cycle(alphabet: &str, n: i64) -> String {
    let chars: Vec<char> = alphabet.chars().collect();
    let k = chars.len() as i64;
    let c = chars[((n - 1) % k) as usize];
    std::iter::repeat_n(c, (((n - 1) / k) + 1).min(50) as usize).collect()
}

fn ordinal(n: i64) -> String {
    let suffix = match (n % 10, n % 100) {
        (_, 11..=13) => "th",
        (1, _) => "st",
        (2, _) => "nd",
        (3, _) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// Counting with unit signs below 10 000: 十一, 二十, 一百〇五 (a zero inside is written once).
fn counting(n: i64, digits: &[char; 10], units: [char; 3]) -> Option<String> {
    if n >= 10_000 {
        return None;
    }
    let parts = [(n / 1000) % 10, (n / 100) % 10, (n / 10) % 10, n % 10];
    let mut s = String::new();
    let mut zero = false;
    for (i, d) in parts.iter().enumerate() {
        let unit = [Some(units[2]), Some(units[1]), Some(units[0]), None][i];
        if *d == 0 {
            zero = !s.is_empty();
            continue;
        }
        if zero {
            s.push(digits[0]);
            zero = false;
        }
        // "十一", not "一十一", for 10–19.
        if !(i == 2 && *d == 1 && s.is_empty()) {
            s.push(digits[*d as usize]);
        }
        if let Some(u) = unit {
            s.push(u);
        }
    }
    Some(s)
}

const ONES: [&str; 20] = [
    "",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "ten",
    "eleven",
    "twelve",
    "thirteen",
    "fourteen",
    "fifteen",
    "sixteen",
    "seventeen",
    "eighteen",
    "nineteen",
];
const TENS: [&str; 10] = [
    "", "", "twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety",
];

/// English number words below 10 000.
fn words(n: i64) -> Option<String> {
    if n >= 10_000 {
        return None;
    }
    let mut parts = Vec::new();
    if n >= 1000 {
        parts.push(format!("{} thousand", ONES[(n / 1000) as usize]));
    }
    let rest = n % 1000;
    if rest >= 100 {
        parts.push(format!("{} hundred", ONES[(rest / 100) as usize]));
    }
    let r = (rest % 100) as usize;
    if r > 0 {
        let low = if r < 20 {
            ONES[r].to_string()
        } else if r.is_multiple_of(10) {
            TENS[r / 10].to_string()
        } else {
            format!("{}-{}", TENS[r / 10], ONES[r % 10])
        };
        if !parts.is_empty() {
            parts.push("and".into());
        }
        parts.push(low);
    }
    Some(parts.join(" "))
}

fn ordinal_words(n: i64) -> Option<String> {
    let w = words(n)?;
    let (head, last) = match w.rfind([' ', '-']) {
        Some(i) => w.split_at(i + 1),
        None => ("", w.as_str()),
    };
    let last = match last {
        "one" => "first".to_string(),
        "two" => "second".to_string(),
        "three" => "third".to_string(),
        "five" => "fifth".to_string(),
        "eight" => "eighth".to_string(),
        "nine" => "ninth".to_string(),
        "twelve" => "twelfth".to_string(),
        l if l.ends_with('y') => format!("{}ieth", &l[..l.len() - 1]),
        l => format!("{l}th"),
    };
    Some(format!("{head}{last}"))
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next()
        .map(|f| f.to_uppercase().chain(c).collect())
        .unwrap_or_default()
}

/// Vietnamese counting words below 100: một, mười một, hai mươi mốt, hai mươi tư, mười lăm.
fn vietnamese(n: i64) -> Option<String> {
    const D: [&str; 10] = [
        "", "một", "hai", "ba", "bốn", "năm", "sáu", "bảy", "tám", "chín",
    ];
    if n >= 100 {
        return None;
    }
    let (t, u) = ((n / 10) as usize, (n % 10) as usize);
    let unit = match (t, u) {
        (_, 0) => "",
        (0, _) => D[u],
        (_, 5) => "lăm",
        (2.., 1) => "mốt",
        (2.., 4) => "tư",
        _ => D[u],
    };
    let tens = match t {
        0 => String::new(),
        1 => "mười".into(),
        _ => format!("{} mươi", D[t]),
    };
    Some(
        [tens.as_str(), unit]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" "),
    )
}

#[cfg(test)]
mod tests {
    use super::format;

    #[test]
    fn ordinals_and_words() {
        assert_eq!(format(1, "ordinal").unwrap(), "1st");
        assert_eq!(format(12, "ordinal").unwrap(), "12th");
        assert_eq!(format(23, "ordinal").unwrap(), "23rd");
        assert_eq!(format(21, "cardinalText").unwrap(), "Twenty-one");
        assert_eq!(format(3, "ordinalText").unwrap(), "Third");
        assert_eq!(format(40, "ordinalText").unwrap(), "Fortieth");
        assert_eq!(format(105, "cardinalText").unwrap(), "One hundred and five");
    }

    #[test]
    fn cjk_counting_digits_and_signs() {
        assert_eq!(format(1, "chineseCounting").unwrap(), "一");
        assert_eq!(format(11, "chineseCounting").unwrap(), "十一");
        assert_eq!(format(20, "japaneseCounting").unwrap(), "二十");
        assert_eq!(format(105, "chineseCounting").unwrap(), "一百〇五");
        assert_eq!(format(10, "ideographDigital").unwrap(), "一〇");
        assert_eq!(format(3, "ideographTraditional").unwrap(), "丙");
        assert_eq!(format(11, "ideographTraditional"), None);
        assert_eq!(format(2, "ideographZodiac").unwrap(), "丑");
        assert_eq!(format(3, "decimalEnclosedCircle").unwrap(), "③");
        assert_eq!(format(12, "decimalFullWidth").unwrap(), "１２");
        assert_eq!(format(2, "chineseLegalSimplified").unwrap(), "贰");
        assert_eq!(format(2, "ganada").unwrap(), "나");
    }

    #[test]
    fn alphabets_and_vietnamese() {
        assert_eq!(format(3, "russianLower").unwrap(), "в");
        assert_eq!(format(29, "russianUpper").unwrap(), "АА");
        assert_eq!(format(2, "aiueo").unwrap(), "イ");
        assert_eq!(format(1, "vietnameseCounting").unwrap(), "một");
        assert_eq!(format(15, "vietnameseCounting").unwrap(), "mười lăm");
        assert_eq!(format(21, "vietnameseCounting").unwrap(), "hai mươi mốt");
        assert_eq!(format(24, "vietnameseCounting").unwrap(), "hai mươi tư");
        assert_eq!(format(0, "ordinal"), None);
        assert_eq!(format(5, "hebrew1"), None);
    }
}
