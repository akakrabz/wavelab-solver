//! How high a part is when nobody says so: from its footprint's name, else a table by package.

/// Where a height comes from, best first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Source {
    /// A field of the footprint, or KiCad 11's own height.
    Said,
    Model,
    Name,
    /// Typical of the package.
    Table,
    /// From the part's area alone.
    Guess,
}

/// The number that follows `key` in `name`, where `key` starts a word: `H20.0mm`, `_D12.5mm`.
pub fn after(name: &str, key: &str) -> Option<f64> {
    let b = name.as_bytes();
    for (i, _) in name.match_indices(key) {
        let starts = i == 0 || !b[i - 1].is_ascii_alphanumeric();
        let rest = &name[i + key.len()..];
        if let (true, Some((v, _))) = (starts, number(rest)) {
            return Some(v);
        }
    }
    None
}

/// The number a text starts with, and what follows it.
fn number(s: &str) -> Option<(f64, &str)> {
    let mut dot = false;
    let end = s
        .find(|c: char| {
            let first_dot = c == '.' && !dot;
            dot |= c == '.';
            !(c.is_ascii_digit() || first_dot)
        })
        .unwrap_or(s.len());
    let digits = s[..end].trim_end_matches('.');
    let v: f64 = digits.parse().ok()?;
    (digits.starts_with(|c: char| c.is_ascii_digit()) && v > 0.0).then_some((v, &s[end..]))
}

/// `6.3x7.7` in `CP_Elec_6.3x7.7`: the first two sizes of a name.
pub fn pair(name: &str) -> Option<(f64, f64)> {
    let start = name.find(|c: char| c.is_ascii_digit())?;
    let (a, rest) = number(&name[start..])?;
    let rest = rest.strip_prefix("mm").unwrap_or(rest);
    let (b, _) = number(rest.strip_prefix(['x', 'X', '*'])?)?;
    Some((a, b))
}

/// An upright electrolytic can by its name. Lying ones are blocks.
pub fn named_can(name: &str) -> bool {
    let low = name.to_lowercase();
    let lying = ["horizontal", "axial", "disc", "toroid"];
    let keys = ["radial_d", "p_elec", "c_elec", "cap-th_bd", "cap-smd_bd"];
    keys.iter().any(|k| low.contains(k)) && !lying.iter().any(|k| low.contains(k))
}

/// The diameter in a name: `CP_Radial_D12.5mm_P5.00mm`, `CP_Elec_6.3x7.7`, EasyEDA's `BD6.3`.
pub fn named_diameter(name: &str) -> Option<f64> {
    let elec = || name.contains("_Elec_").then(|| pair(name)).flatten();
    let found = after(name, "BD").or_else(|| after(name, "D"));
    found.or(elec().map(|p| p.0)).filter(|d| *d <= 100.0)
}

/// The height in an IPC-7351 name, in hundredths at its end: `CAPC3216X140N`, `SOIC127P600X175-8N`.
fn ipc(name: &str) -> Option<f64> {
    let digits = name.find(|c: char| c.is_ascii_digit())?;
    let (kind, rest) = name.split_at(digits);
    let known = [
        "CAP", "RES", "IND", "SOIC", "SOP", "QFP", "QFN", "SON", "SOT", "BGA", "DIO", "LED", "SOD",
        "FUS", "XTAL", "OSC", "PLCC", "SOJ", "TO", "MELF",
    ];
    if !known.iter().any(|k| kind.starts_with(k)) || kind.contains(|c: char| c.is_lowercase()) {
        return None;
    }
    let (before, last) = rest.rsplit_once('X')?;
    let all_digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let number = &last[..last
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(last.len())];
    let before = before.rsplit(['X', 'P', '-', '_']).next().unwrap_or("");
    let long = before.len() >= 3 && all_digits(before) && (2..=4).contains(&number.len());
    let high = number.parse::<f64>().ok()? / 100.0;
    long.then_some(high)
}

/// `4x4x0.75mm`: the third size is the height.
fn third(name: &str) -> Option<f64> {
    name.split('_').find_map(|w| {
        let (_, rest) = number(w)?;
        let (_, rest) = number(rest.strip_prefix('x')?)?;
        let (h, rest) = number(rest.strip_prefix('x')?)?;
        (rest.is_empty() || rest.starts_with("mm")).then_some(h)
    })
}

/// Power inductors carry their size in tenths, height last: `XAL5030`, `SRN6045`, `MAPI-4020`.
pub fn coil(name: &str, width: f64, depth: f64) -> Option<f64> {
    let b = name.as_bytes();
    let end = (4..=b.len()).rev().find(|&e| {
        let after = b.get(e).is_none_or(|c| !c.is_ascii_digit());
        after && b[e - 4..e].iter().all(u8::is_ascii_digit)
    })?;
    let tenths: f64 = std::str::from_utf8(&b[end - 2..end]).ok()?.parse().ok()?;
    Some(tenths / 10.0).filter(|h| (0.5..=1.2 * width.min(depth)).contains(h))
}

/// A height written in the name, in millimetres.
pub fn from_name(name: &str, can: bool) -> Option<f64> {
    let sane = |h: &f64| (0.05..=100.0).contains(h);
    if let Some(h) = ipc(name).or_else(|| third(name)).filter(sane) {
        return Some(h);
    }
    // an LED's H is its own length: lying ones count by D and Z
    let lying = name.starts_with("LED_") && name.contains("Horizontal");
    if let Some(h) = after(name, "H").filter(sane).filter(|_| !lying) {
        return Some(h);
    }
    if name.contains("Elec_") {
        return pair(name).map(|p| p.1).filter(sane);
    }
    if can {
        return after(name, "L").filter(sane);
    }
    // tantalum: CP_EIA-7343-31 is 3.1 mm high
    if let Some((_, code)) = name.split_once("EIA-") {
        let code = code.split(['-', '_']).nth(1)?;
        let tens = if code.len() > 2 { 100.0 } else { 10.0 };
        return Some(code.parse::<f64>().ok()? / tens).filter(sane);
    }
    // lying round parts are as high as they are thick; an LED on a bent wire stands off by Z
    if name.contains("Horizontal") {
        let thick = after(name, "D")?;
        let led = after(name, "Z").map(|z| z + 0.5 * thick + 0.4);
        return Some(led.unwrap_or(thick)).filter(sane);
    }
    // a resistor or diode on end, with its bow of wire
    let axial = name.contains("Axial") && name.contains("Vertical");
    let long = after(name, "L").filter(|_| axial);
    long.map(|l| l + 3.2).filter(sane)
}

/// Heights of the bodies in millimetres: the middle values of KiCad's own 3-D library, 10.0.5, by
/// group of names, and a few common parts it lacks (18650 cells, WROOM, M.2, RJ45, USB A and B).
/// The first name that fits counts, so the special ones come first.
const TABLE: &[(&str, f64)] = &[
    ("Knowles", 0.98),
    ("InvenSense", 0.98),
    ("PG-LLGA", 0.98),
    ("ST_HLGA", 1.25),
    ("LED-SMD", 1.0),
    ("LED_PLCC", 1.8),
    ("Display_7Segment", 6.2),
    ("18650", 19.0),
    ("HDR-TH", 8.5),
    ("WROOM", 3.1),
    ("WROVER", 3.3),
    ("Altech_AK300", 12.5),
    ("M.2", 4.2),
    ("IDC-Header", 9.1),
    ("JST_SH", 3.0),
    ("JST_GH", 4.3),
    ("JST_PH", 6.0),
    ("JST_XH", 7.0),
    ("JST_EH", 5.1),
    ("JST_VH", 8.5),
    ("JST", 6.0),
    ("PicoBlade", 3.4),
    ("Molex", 6.0),
    ("Hirose_FH12", 2.0),
    ("FFC", 2.5),
    ("FPC", 2.5),
    ("Dsub", 12.5),
    ("DSUB", 12.5),
    ("MSTBV", 12.0),
    ("MSTB", 8.6),
    ("PhoenixContact_MC", 7.3),
    ("TerminalBlock", 13.8),
    ("USB_C", 3.2),
    ("USB-C", 3.2),
    ("USB_Micro", 2.7),
    ("USB_Mini", 4.0),
    ("USB_A", 7.0),
    ("USB_B", 11.0),
    ("USB3", 7.0),
    ("USB", 3.2),
    ("microSD", 1.6),
    ("SD_", 2.8),
    ("RJ45", 13.5),
    ("RJ", 13.5),
    ("BarrelJack", 9.0),
    ("Jack_3.5mm", 5.0),
    ("Jack", 11.0),
    ("SMA_", 9.5),
    ("U.FL", 1.3),
    ("SW_PUSH_6mm", 4.3),
    ("SW_SPST", 2.5),
    ("SW_DIP", 3.2),
    ("SW_", 6.4),
    ("Potentiometer", 9.0),
    ("RotaryEncoder", 20.0),
    ("Relay", 10.0),
    ("Fuseholder", 11.5),
    ("Fuse", 2.0),
    ("Buzzer", 8.0),
    ("Heatsink", 12.7),
    ("Battery", 8.6),
    ("BatteryHolder", 8.6),
    ("ESP32-WROOM", 3.1),
    ("ESP32-S", 3.1),
    ("ESP-", 3.2),
    ("RaspberryPi_Pico", 3.7),
    ("Converter_DCDC", 10.4),
    ("Converter_ACDC", 19.0),
    ("HC49-U_Horizontal", 4.8),
    ("HC49-U", 13.1),
    ("HC49-4H", 4.1),
    ("HC49-SD", 4.3),
    ("HC49", 13.1),
    ("Crystal_SMD", 0.8),
    ("Crystal", 6.0),
    ("Oscillator_DIP", 5.9),
    ("Oscillator_SMD", 1.0),
    ("Oscillator", 5.5),
    ("TO-220-3_Horizontal", 4.5),
    ("TO-220", 18.8),
    ("TO-247", 24.0),
    ("TO-92", 7.3),
    ("TO-252", 2.4),
    ("TO-263", 4.4),
    ("SOT-223", 1.8),
    ("SOT-89", 1.6),
    ("TSOT", 1.0),
    ("SOT23", 1.2),
    ("PowerPAK", 0.85),
    ("SOT-23-5", 1.5),
    ("SOT-23-6", 1.5),
    ("SOT-23", 1.2),
    ("SOT-323", 1.0),
    ("SOT-353", 1.0),
    ("SOT-363", 1.0),
    ("SOT-5", 0.6),
    ("SOT-", 0.6),
    ("SC-", 1.0),
    ("D_SMA", 2.3),
    ("D_SMB", 2.3),
    ("D_SMC", 2.4),
    ("SOD-123F", 1.1),
    ("SOD-123", 1.3),
    ("SOD-323", 1.1),
    ("SOD-", 0.7),
    ("MiniMELF", 1.6),
    ("MELF", 1.7),
    ("DO-41", 3.2),
    ("DO-34", 2.1),
    ("DO-35", 2.5),
    ("A-405", 3.2),
    ("DO-15", 4.1),
    ("DO-201", 5.7),
    ("SOIC-14W", 2.6),
    ("SOIC-16W", 2.6),
    ("SOIC-18W", 2.6),
    ("SOIC-20W", 2.6),
    ("SOIC-24W", 2.6),
    ("SOIC-28W", 2.6),
    ("SOIC", 1.75),
    ("TSSOP", 1.1),
    ("HTSSOP", 1.1),
    ("VSSOP", 1.0),
    ("MSOP", 1.1),
    ("SSOP", 1.7),
    ("TSOP", 1.2),
    ("SO-", 1.75),
    ("SOP", 1.75),
    ("QFN", 0.8),
    ("DFN", 0.8),
    ("SON", 0.8),
    ("LQFP", 1.5),
    ("TQFP", 1.1),
    ("VQFP", 1.1),
    ("PQFP", 1.6),
    ("QFP", 1.5),
    ("PLCC", 4.4),
    ("BGA", 1.1),
    ("LGA", 1.0),
    ("WLCSP", 0.6),
    ("DIP-Socket", 4.6),
    ("DIP", 3.9),
    ("R_Axial", 2.5),
    ("R_Array", 0.6),
    ("L_Toroid", 12.0),
    ("C_Rect", 9.0),
    ("LED_WS2812", 1.6),
    ("LED_RGB", 1.6),
    ("LED_D3.0mm", 8.3),
    ("LED_D5.0mm", 11.6),
    ("LED_D8.0mm", 14.0),
    ("LED_D10.0mm", 16.5),
];

/// Chip parts by their inch code: resistors, then capacitors and inductors.
const CHIPS: &[(&str, f64, f64)] = &[
    ("01005", 0.13, 0.2),
    ("0201", 0.23, 0.3),
    ("0402", 0.35, 0.5),
    ("0603", 0.45, 0.8),
    ("0805", 0.45, 1.25),
    ("1206", 0.55, 1.6),
    ("1210", 0.55, 2.5),
    ("1806", 0.55, 1.6),
    ("1812", 0.55, 2.5),
    ("2010", 0.55, 1.8),
    ("2512", 0.55, 3.2),
];

/// Pin headers and sockets, `PinHeader_2x05_P2.54mm_Vertical`, by pitch.
fn pins(name: &str) -> Option<f64> {
    let pitch = after(name, "P")?;
    let rows = if name.contains("_2x") { 2.0 } else { 1.0 };
    if name.contains("Horizontal") {
        return Some(pitch * rows);
    }
    let socket = name.starts_with("PinSocket");
    Some(match (pitch, socket) {
        (p, false) if p < 1.1 => 4.8,
        (p, true) if p < 1.1 => 2.2,
        (p, false) if p < 1.5 => 4.0,
        (p, true) if p < 1.5 => 4.4,
        (p, false) if p < 2.2 => 6.0,
        (p, true) if p < 2.2 => 5.6,
        _ => 8.5,
    })
}

/// A usual height in millimetres for a package, by its name.
pub fn from_table(name: &str) -> Option<f64> {
    let words: Vec<&str> = name.split(|c: char| !c.is_ascii_alphanumeric()).collect();
    let chip = CHIPS.iter().find(|c| {
        // EasyEDA writes R0603
        let is = |w: &&str| w.trim_start_matches(|c: char| c.is_ascii_alphabetic()) == c.0;
        words.iter().take(3).any(is)
    });
    let first = words[0].trim_end_matches(|c: char| c.is_ascii_digit());
    match (chip, first) {
        (Some(c), "R" | "Fuse" | "F") => return Some(c.1),
        (Some(c), "LED") => return Some(c.2.min(1.1)),
        (Some(c), "C" | "L" | "CP" | "D") => return Some(c.2),
        _ => {}
    }
    if name.starts_with("PinHeader") || name.starts_with("PinSocket") {
        return pins(name);
    }
    if name.contains("Tantal_D") {
        return after(name, "D").map(|d| d + 3.4);
    }
    if let Some(d) = name.contains("Disc_D").then(|| after(name, "D")).flatten() {
        return Some(d);
    }
    TABLE.iter().find(|(k, _)| name.contains(k)).map(|t| t.1)
}

/// Upright aluminium cans: a usual height for a diameter, millimetres. From 8 mm on these are the
/// middle heights in the texts of KiCad 10's own footprints, which name 16, 20 and 24 mm for
/// 12.5 mm. Makers offer more, so this is a guess.
pub fn can(diameter: f64) -> f64 {
    let sizes = [
        (4.5, 7.0),
        (6.5, 11.0),
        (7.7, 8.0),
        (8.5, 12.0),
        (10.5, 16.0),
        (14.5, 20.0),
        (16.5, 25.0),
        (17.5, 30.0),
        (18.5, 35.0),
        (24.5, 40.0),
        (26.5, 45.0),
    ];
    let row = sizes.iter().find(|s| diameter <= s.0);
    row.map_or(50.0, |s| s.1)
}

/// Nothing but the size on the board is known.
pub fn from_area(width: f64, depth: f64) -> f64 {
    match width.max(depth) {
        m if m < 2.0 => 0.6,
        m if m < 7.0 => 1.5,
        m if m < 20.0 => 3.0,
        _ => 5.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_say_sizes() {
        let radial = "CP_Radial_D12.5mm_H20.0mm_P5.00mm";
        assert!(named_can(radial) && named_can("CP_Elec_6.3x7.7"));
        assert!(!named_can("CP_Axial_L20.0mm_D10.0mm_P25.00mm_Horizontal"));
        assert_eq!(named_diameter(radial), Some(12.5));
        assert_eq!(from_name(radial, true), Some(20.0));
        assert_eq!(from_name("CP_Radial_D12.5mm_P5.00mm", true), None);
        assert_eq!(from_name("Cap_D12.5mm_L25mm", true), Some(25.0));
        assert_eq!(named_diameter("CP_Elec_6.3x7.7"), Some(6.3));
        assert_eq!(from_name("CP_Elec_6.3x7.7", true), Some(7.7));
        assert_eq!(named_diameter("CAP-TH_BD6.3-P2.50-D1.0-FD"), Some(6.3));
        assert_eq!(from_name("CP_EIA-7343-31_Kemet-D", false), Some(3.1));
        assert_eq!(from_name("SW_PUSH_6mm_H13mm", false), Some(13.0));
        assert_eq!(from_name("CAPC3216X140N", false), Some(1.4));
        assert_eq!(from_name("RESC3216X65N", false), Some(0.65));
        assert_eq!(from_name("CAPPRB254-500X840", true), Some(8.4));
        assert_eq!(from_name("SOIC127P600X175-8N", false), Some(1.75));
        assert_eq!(from_name("QFN50P500X500X100-33N", false), Some(1.0));
        assert_eq!(from_name("MLP44-24L_4x4x0.75mm", false), Some(0.75));
        assert_eq!(from_name("SOT-23-5", false), None);
        assert_eq!(coil("L_Coilcraft-XAL5030", 5.3, 5.5), Some(3.0));
        assert_eq!(coil("IND-SMD_L7.1-W6.5-P5.60", 7.1, 6.5), None);
        assert_eq!(coil("L_0603_1608Metric", 1.6, 0.8), Some(0.8));
        assert_eq!(from_table("R_0402_1005Metric"), Some(0.35));
        assert_eq!(from_table("C_1206_3216Metric"), Some(1.6));
        assert_eq!(from_table("R0603"), Some(0.45));
        assert_eq!(from_table("LED_0603_1608Metric"), Some(0.8));
        assert_eq!(from_table("Knowles_LGA-5_3.5x2.65mm"), Some(0.98));
        assert_eq!(from_table("PinHeader_2x05_P2.54mm_Vertical"), Some(8.5));
        assert_eq!(from_table("PinHeader_2x05_P2.54mm_Horizontal"), Some(5.08));
        assert_eq!(from_name("CP_EIA-7361-438_AVX-U", false), Some(4.38));
        assert_eq!(
            from_name("LED_D5.0mm_Horizontal_O1.27mm_Z3.0mm", false),
            Some(5.9)
        );
        assert_eq!(can(12.5), 20.0);
        assert_eq!(from_table("SOIC-8_3.9x4.9mm_P1.27mm"), Some(1.75));
    }

    #[test]
    fn odd_names_do_no_harm() {
        for n in [
            "", "D", "H", "Elec_", "EIA-", "EIA-1", "Dé", "H.", "D1.2.3x", "x", "_Elec_5x",
        ] {
            let _ = (named_can(n), named_diameter(n), from_name(n, true));
            let _ = (from_name(n, false), from_table(n), pair(n));
        }
    }
}
