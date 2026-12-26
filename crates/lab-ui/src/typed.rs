//! Numbers as people type them: `2.4 GHz`, `0.075k`, `50,5`.
//!
//! One set of rules for the boxes of the window and the console's `set`.

/// Units that take a prefix, each with the ways to write it.
const SCALED: [&[&str]; 12] = [
    &["m"],
    &["Hz", "hz", "HZ"],
    &["Ω", "\u{2126}", "ohm", "ohms", "Ohm", "Ohms"],
    &["s"],
    &["V"],
    &["A"],
    &["F"],
    &["H"],
    &["W"],
    &["S/m"],
    &["S"],
    &["Pa"],
];

/// Units that take none.
const PLAIN: [&[&str]; 5] = [
    &["λ", "wl", "lambda", "wavelength", "wavelengths"],
    &["°", "deg", "degree", "degrees"],
    &["dB", "db"],
    &["%"],
    &["°C", "C"],
];

/// Why a text is no number for a box.
#[derive(Clone, Debug, PartialEq)]
pub enum Fault {
    NoNumber,
    /// `1,000`: as a decimal comma, and as thousands.
    Comma(String, String),
    /// What follows the number is not the unit.
    Unit(String),
}

impl Fault {
    /// One sentence; `unit` is what the box shows.
    pub fn why(&self, text: &str, unit: &str) -> String {
        let text = text.trim();
        match self {
            Fault::NoNumber if text.is_empty() => "There is no number.".into(),
            Fault::NoNumber => format!("\"{text}\" is not a number."),
            Fault::Comma(point, all) => {
                format!("\"{text}\" can be {point} or {all}: type one of these.")
            }
            Fault::Unit(_) if unit.is_empty() => {
                format!("\"{text}\": this number has no unit.")
            }
            Fault::Unit(rest) => format!("\"{text}\": the unit here is {unit}, not \"{rest}\"."),
        }
    }
}

/// Reads `text` as a number in `unit`, such as `MHz`.
///
/// One without a unit is in `bare`, the same unit but for the prefix.
pub fn read(text: &str, bare: &str, unit: &str) -> Result<f64, Fault> {
    let (digits, power, rest) = lex(text)?;
    let (kind, own) = kind(unit);
    let typed = if rest.is_empty() {
        // a box may show `2.400 GHz` for a value in Hz
        self::kind(bare).1
    } else if kind == Kind::Plain(1) && rest == "rad" {
        return number(&digits, power).map(f64::to_degrees);
    } else {
        kind.power(&rest).ok_or_else(|| Fault::Unit(rest.clone()))?
    };
    number(&digits, power.saturating_add(typed - own))
}

/// Through text, so that 300 mm is exactly 0.3 m.
fn number(digits: &str, power: i32) -> Result<f64, Fault> {
    format!("{digits}e{power}")
        .parse()
        .map_err(|_| Fault::NoNumber)
}

#[derive(Clone, Copy, PartialEq)]
enum Kind<'a> {
    Scaled(usize),
    Plain(usize),
    /// Only this very word.
    Word(&'a str),
}

/// What a unit measures, and its power of ten.
fn kind(whole: &str) -> (Kind<'_>, i32) {
    // `V peak` is in volts
    let unit = whole.split(' ').next().unwrap_or(whole);
    if let Some(i) = PLAIN.iter().position(|names| names.contains(&unit)) {
        return (Kind::Plain(i), 0);
    }
    let scaled = (0..SCALED.len()).map(Kind::Scaled);
    let found = scaled.into_iter().find_map(|k| {
        // no box shows a prefix alone
        let named = prefix(unit).is_none() || unit == "m";
        Some((k, k.power(unit).filter(|_| named)?))
    });
    found.unwrap_or((Kind::Word(whole), 0))
}

impl Kind<'_> {
    /// Power of ten of a unit of this kind, or of a prefix alone.
    fn power(self, text: &str) -> Option<i32> {
        let names = match self {
            Kind::Word(w) => return (w == text).then_some(0),
            Kind::Plain(i) => return PLAIN[i].contains(&text).then_some(0),
            Kind::Scaled(i) => SCALED[i],
        };
        // `mm` ends with a unit, `m` is one
        let named = names.iter().find_map(|name| {
            let front = text.strip_suffix(name)?.trim_end();
            // nobody writes mHz as `mhz`
            let front = match (*name, front) {
                ("hz", "m") => "M",
                ("hz", "g") => "G",
                ("hz", "t") => "T",
                _ => front,
            };
            if front.is_empty() {
                return Some(0);
            }
            prefix(front)
        });
        named.or_else(|| prefix(text).filter(|_| text != "c"))
    }
}

fn prefix(s: &str) -> Option<i32> {
    Some(match s {
        "f" => -15,
        "p" => -12,
        "n" => -9,
        "u" | "µ" | "μ" => -6,
        "m" => -3,
        "c" => -2,
        "k" | "K" => 3,
        "M" => 6,
        "G" => 9,
        "T" => 12,
        _ => return None,
    })
}

/// Digits with a point, power of ten, and what follows them.
fn lex(text: &str) -> Result<(String, i32, String), Fault> {
    let plain = |c: char| match c {
        '−' => '-',
        '\u{a0}' | '\u{2009}' | '\u{202f}' | '\t' => ' ',
        c => c,
    };
    let text: Vec<char> = text.trim().chars().map(plain).collect();
    let digit = |i: usize| text.get(i).is_some_and(char::is_ascii_digit);
    let signed = matches!(text.first(), Some('-' | '+'));
    let mut end = usize::from(signed);
    let start = end;
    loop {
        // `2 400`: a space before exactly three digits
        let three = |i: usize| (i..i + 3).all(digit) && !digit(i + 3);
        match text.get(end) {
            Some(c) if c.is_ascii_digit() || matches!(c, '.' | ',') => {}
            Some(' ') if end > start && digit(end - 1) && three(end + 1) => {}
            _ => break,
        }
        end += 1;
    }
    let body: String = text[start..end].iter().filter(|c| **c != ' ').collect();
    let digits = decimal(&body)?;
    let mut power = 0;
    if matches!(text.get(end), Some('e' | 'E')) {
        let from = end + 1 + usize::from(matches!(text.get(end + 1), Some('-' | '+')));
        let to = (from..).find(|i| !digit(*i)).unwrap_or(from);
        if to > from {
            let all: String = text[end + 1..to].iter().collect();
            power = all.parse().map_err(|_| Fault::NoNumber)?;
            end = to;
        }
    }
    let sign = if text.first() == Some(&'-') { "-" } else { "" };
    let rest: String = text[end..].iter().collect();
    Ok((format!("{sign}{digits}"), power, rest.trim().to_owned()))
}

/// Digits with commas and points as digits with one point.
fn decimal(body: &str) -> Result<String, Fault> {
    if !body.contains(|c: char| c.is_ascii_digit()) {
        return Err(Fault::NoNumber);
    }
    let Some(last) = body.rfind([',', '.']) else {
        return Ok(body.to_owned());
    };
    let (whole, part) = (&body[..last], &body[last + 1..]);
    let comma = body[last..].starts_with(',');
    let grouped = |s: &str, by: char| {
        let mut all = s.split(by);
        let first = all.next().unwrap_or("");
        let head = (1..=3).contains(&first.len()) && !first.starts_with('0');
        head && all.all(|g| g.len() == 3)
    };
    let one = |s: &str| s.replace([',', '.'], "");
    let point = || format!("{}.{part}", one(whole));
    match (whole.contains(','), whole.contains('.')) {
        (false, false) if comma && grouped(body, ',') => Err(Fault::Comma(point(), one(body))),
        (false, false) => Ok(point()),
        (true, false) if comma && grouped(body, ',') => Ok(one(body)),
        // the last one is the point, the others make groups
        (true, false) if !comma && grouped(whole, ',') => Ok(point()),
        (false, true) if comma && grouped(whole, '.') => Ok(point()),
        _ => Err(Fault::NoNumber),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_and_prefixes() {
        for (text, unit, want) in [
            ("2.4 GHz", "MHz", 2400.0),
            ("2.4GHz", "MHz", 2400.0),
            ("2400 MHz", "MHz", 2400.0),
            ("2400", "MHz", 2400.0),
            ("2.4e9 Hz", "MHz", 2400.0),
            ("2.4e9Hz", "Hz", 2.4e9),
            ("2.4 G", "MHz", 2400.0),
            ("2400 mhz", "MHz", 2400.0),
            ("2.4 ghz", "Hz", 2.4e9),
            ("900 kHz", "Hz", 9e5),
            ("5 mHz", "Hz", 5e-3),
            ("0.075k", "Ω", 75.0),
            ("0.075 kΩ", "Ω", 75.0),
            ("0.075 kohm", "ohm", 75.0),
            ("75 \u{2126}", "Ω", 75.0),
            ("75 ohms", "Ω", 75.0),
            ("300 mm", "m", 0.3),
            ("30 cm", "m", 0.3),
            ("3 m", "m", 3.0),
            ("300 mm", "mm", 300.0),
            ("2 cm", "mm", 20.0),
            ("0.3 m", "mm", 300.0),
            ("5m", "V", 5e-3),
            ("20 mV", "V", 0.02),
            ("20 mV", "V peak", 0.02),
            ("5 plane waves", "plane waves", 5.0),
            ("10 µs", "s", 1e-5),
            ("10 μs", "s", 1e-5),
            ("10us", "s", 1e-5),
            ("4 mS/m", "S/m", 4e-3),
            ("4 mS", "mS", 4.0),
            ("0.004 S", "mS", 4.0),
            ("3 kPa", "Pa", 3e3),
            ("-6 dB", "dB", -6.0),
            ("−6 db", "dB", -6.0),
            ("45°", "°", 45.0),
            ("45 deg", "°", 45.0),
            ("0.25 λ", "λ", 0.25),
            ("0.25 wl", "λ", 0.25),
            ("20 °C", "°C", 20.0),
            ("12 %", "%", 12.0),
            ("8 cycles", "cycles", 8.0),
            ("2 400 MHz", "MHz", 2400.0),
            ("-1.5e-3", "", -1.5e-3),
            (".5", "", 0.5),
            ("5.", "", 5.0),
            ("+7", "", 7.0),
        ] {
            assert_eq!(read(text, unit, unit), Ok(want), "{text} in {unit}");
        }
        let turn = read("3.141592653589793 rad", "°", "°").unwrap();
        assert!((turn - 180.0).abs() < 1e-9);
    }

    /// The box shows `2.400 GHz`, the value is in hertz.
    #[test]
    fn a_bare_number_is_in_the_unit_on_show() {
        assert_eq!(read("2.5", "GHz", "Hz"), Ok(2.5e9));
        assert_eq!(read("2400", "MHz", "Hz"), Ok(2.4e9));
        assert_eq!(read("100 kHz", "GHz", "Hz"), Ok(1e5));
        assert_eq!(read("9", "mm", "m"), Ok(9e-3));
        assert_eq!(read("2", "mS/m", "S/m"), Ok(2e-3));
    }

    #[test]
    fn commas() {
        let r = |text: &str| read(text, "Ω", "Ω");
        assert_eq!(r("50,5"), Ok(50.5));
        assert_eq!(r("0,075k"), Ok(75.0));
        assert_eq!(r("0,075"), Ok(0.075));
        assert_eq!(r(",5"), Ok(0.5));
        assert_eq!(r("1234,567"), Ok(1234.567));
        assert_eq!(r("1,234.5"), Ok(1234.5));
        assert_eq!(r("1.234,5"), Ok(1234.5));
        assert_eq!(r("1,234,567"), Ok(1_234_567.0));
        for text in ["1,000", "2,400 kΩ", "-12,345"] {
            assert!(matches!(r(text), Err(Fault::Comma(..))), "{text}");
        }
        let why = r("1,000").unwrap_err().why("1,000", "Ω");
        assert_eq!(why, "\"1,000\" can be 1.000 or 1000: type one of these.");
        for text in ["1,2,3", "1,23.5", "1.2.3", "50,,5", "1,2345,678"] {
            assert_eq!(r(text), Err(Fault::NoNumber), "{text}");
        }
    }

    #[test]
    fn what_is_no_number_is_refused() {
        for text in [
            "", "  ", "abc", "-", ".", ",", "e5", "k", "Ω", "inf", "NaN", "- -5", "=5",
        ] {
            assert_eq!(read(text, "Ω", "Ω"), Err(Fault::NoNumber), "{text:?}");
        }
        for (text, unit) in [
            ("75 GHz", "Ω"),
            ("75 Ohmz", "Ω"),
            ("2.4 GHx", "MHz"),
            ("30 mm", "λ"),
            ("5 dB", "°"),
            ("3 k", "λ"),
            ("3k", ""),
            ("5 cycles", ""),
            ("7 5", "Ω"),
            ("5e", "Ω"),
            ("12 V", "Vpp"),
            ("2 + 3", "Ω"),
            ("5c", "Ω"),
        ] {
            let got = read(text, unit, unit);
            assert!(matches!(got, Err(Fault::Unit(_))), "{text} in {unit}");
        }
        let why = |text: &str, unit| read(text, unit, unit).unwrap_err().why(text, unit);
        assert_eq!(
            why("75 GHz", "Ω"),
            "\"75 GHz\": the unit here is Ω, not \"GHz\"."
        );
        assert_eq!(why("fast", "Ω"), "\"fast\" is not a number.");
    }
}
