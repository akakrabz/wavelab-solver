//! Settings as a tree: names with dots, values as typed.

use lab_ui::typed::{self, Fault};
use toml::{Table, Value};

use crate::project::{Looks, LOOK_KEY, OPEN_KEY};

/// Every setting below `prefix`, as `line.z0`.
///
/// Lists of plain values stay whole; lists of groups are numbered.
pub fn leaves(prefix: &str, value: &Value) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    walk(prefix, value, &mut out);
    out
}

fn walk(path: &str, value: &Value, out: &mut Vec<(String, Value)>) {
    let below = |key: &str| {
        if path.is_empty() {
            key.to_owned()
        } else {
            format!("{path}.{key}")
        }
    };
    match value {
        Value::Table(t) => {
            for (k, v) in t {
                walk(&below(k), v, out);
            }
        }
        Value::Array(a) if a.iter().any(Value::is_table) => {
            for (i, v) in a.iter().enumerate() {
                walk(&below(&i.to_string()), v, out);
            }
        }
        plain => out.push((path.to_owned(), plain.clone())),
    }
}

/// The value at `a.b.0.c`.
pub fn at<'a>(root: &'a Table, path: &str) -> Option<&'a Value> {
    let (first, rest) = match path.split_once('.') {
        Some((first, rest)) => (first, Some(rest)),
        None => (path, None),
    };
    let mut keys = rest.into_iter().flat_map(|r| r.split('.'));
    keys.try_fold(root.get(first)?, |v, key| match v {
        Value::Table(t) => t.get(key),
        Value::Array(a) => a.get(key.parse::<usize>().ok()?),
        _ => None,
    })
}

/// Full name of a setting there is; the open tab's may be left out.
pub fn full_name(state: &Table, name: &str) -> Option<String> {
    let lower = name.to_lowercase();
    let names = [name.to_owned(), lower];
    names.into_iter().find_map(|name| {
        let long = format!("{}.{name}", open(state));
        [name, long]
            .into_iter()
            .find(|n| at(state, n).is_some_and(|_| n != OPEN_KEY))
    })
}

/// Name of the tab on show.
fn open(state: &Table) -> &str {
    state.get(OPEN_KEY).and_then(Value::as_str).unwrap_or("")
}

/// Why `name` finds nothing, and what is like it.
pub fn no_setting(state: &Table, name: &str) -> String {
    let last = name.rsplit('.').next().unwrap_or(name);
    let near = leaves("", &Value::Table(state.clone())).into_iter();
    let near: Vec<_> = near
        .map(|(n, _)| n)
        .filter(|n| !last.is_empty() && n != OPEN_KEY && n.contains(last))
        .take(5)
        .collect();
    let first = name.split('.').next().unwrap_or(name);
    if !near.is_empty() {
        format!("There is no setting `{name}`. Similar: {}", near.join(", "))
    } else if state.get(first).is_some_and(Value::is_table) {
        format!("There is no setting `{name}`. `get {first}` lists what there is.")
    } else {
        format!("There is no setting `{name}`. `get` lists those of the open tab.")
    }
}

/// A group of the state with one setting changed, for its tab to check.
pub struct Edit {
    /// The setting, such as `line.z0`.
    pub name: String,
    /// The tab, or the look.
    pub group: String,
    pub table: Table,
}

/// What `set NAME TEXT` makes of `state`.
pub fn edit(state: &Table, name: &str, text: &str) -> Result<Edit, String> {
    let known = full_name(state, name);
    let full = known.unwrap_or_else(|| {
        // a setting that is off has no line yet
        let first = name.split('.').next().unwrap_or(name);
        if state.contains_key(first) {
            name.to_owned()
        } else {
            format!("{}.{name}", open(state))
        }
    });
    let now = at(state, &full);
    if now.is_some_and(Value::is_table) {
        return Err(format!(
            "`{full}` is a group. `get {full}` lists what is in it."
        ));
    }
    let missing = || no_setting(state, &full);
    let (group, rest) = full.split_once('.').ok_or_else(missing)?;
    let table = state.get(group).and_then(Value::as_table);
    let mut table = table.ok_or_else(missing)?.clone();
    put(&mut table, rest, parse(&full, text, now)?).ok_or_else(missing)?;
    if group == LOOK_KEY {
        Looks::follow(&mut table, rest);
        let (_, odd) = Looks::parse(&table)?;
        if !odd.is_empty() {
            return Err(missing());
        }
    }
    Ok(Edit {
        group: group.to_owned(),
        table,
        name: full,
    })
}

/// Put `new` at `path`; none if a group above it does not exist.
pub fn put(root: &mut Table, path: &str, new: Value) -> Option<()> {
    let (above, last) = match path.rsplit_once('.') {
        Some((a, l)) => (Some(a), l),
        None => (None, path),
    };
    let mut here: Option<&mut Value> = None;
    for key in above.into_iter().flat_map(|a| a.split('.')) {
        let next = match here {
            None => root.get_mut(key),
            Some(Value::Table(t)) => t.get_mut(key),
            Some(Value::Array(a)) => key.parse().ok().and_then(|i: usize| a.get_mut(i)),
            Some(_) => None,
        };
        here = Some(next?);
    }
    match here {
        None => {
            root.insert(last.to_owned(), new);
        }
        Some(Value::Table(t)) => {
            t.insert(last.to_owned(), new);
        }
        Some(Value::Array(a)) => {
            let i = last.parse::<usize>().ok().filter(|i| *i < a.len());
            a[i?] = new;
        }
        Some(_) => return None,
    }
    Some(())
}

/// One setting that is not the same in two states.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub path: String,
    /// None if it is gone.
    pub to: Option<Value>,
}

/// What it takes to get from `a` to `b`.
pub fn changes(a: &Table, b: &Table) -> Vec<Change> {
    let mut out = Vec::new();
    compare("", a, b, &mut out);
    out
}

fn compare(path: &str, a: &Table, b: &Table, out: &mut Vec<Change>) {
    for (key, to) in b {
        differ(&format!("{path}{key}"), a.get(key), to, out);
    }
    for (key, _) in a.iter().filter(|(key, _)| !b.contains_key(*key)) {
        let path = format!("{path}{key}");
        out.push(Change { path, to: None });
    }
}

fn differ(path: &str, from: Option<&Value>, to: &Value, out: &mut Vec<Change>) {
    let empty = Table::new();
    match (from, to) {
        (Some(from), to) if same(from, to) => {}
        (Some(Value::Table(a)), Value::Table(b)) => compare(&format!("{path}."), a, b, out),
        (None, Value::Table(b)) => compare(&format!("{path}."), &empty, b, out),
        (Some(Value::Array(a)), Value::Array(b))
            // one more or one less: the whole list
            if a.len() == b.len() && a.iter().chain(b).all(Value::is_table) =>
        {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                differ(&format!("{path}.{i}"), Some(a), b, out);
            }
        }
        _ => out.push(Change {
            path: path.to_owned(),
            to: Some(to.clone()),
        }),
    }
}

/// Equal but for the last digits, which a conversion may cost.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(a), Value::Float(b)) => {
            a == b || (a - b).abs() <= 1e-7 * a.abs().max(b.abs())
        }
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        _ => a == b,
    }
}

/// What settings are given in that have no metres, hertz or ohms.
///
/// By the end of their name, with the unit one may type.
const PURE: [(&str, &str, &str); 7] = [
    ("_wl", "wavelengths", "λ"),
    ("_deg", "degrees", "°"),
    ("_db", "dB", "dB"),
    ("_periods", "periods", "periods"),
    ("_delays", "one-way delays", "T"),
    ("_trips", "two-way trips", ""),
    ("_crossings", "crossings of the picture", ""),
];

/// Text as a value for the setting `name`, of the kind `now` has.
///
/// A number with a unit stays text: the setting knows its unit and reads it
/// by the rules of the boxes in the window.
pub fn parse(name: &str, text: &str, now: Option<&Value>) -> Result<Value, String> {
    let text = text.trim();
    let numeral = text.starts_with(|c: char| c.is_ascii_digit() || "+-−.,".contains(c));
    if !numeral {
        return Ok(value(text, now));
    }
    let pure = PURE.iter().find(|p| name.ends_with(p.0));
    let unit = pure.map_or("", |p| p.2);
    let x = match (typed::read(text, unit, unit), pure) {
        (Err(f @ Fault::Comma(..)), _) if !now.is_some_and(Value::is_str) => {
            return Err(format!("`{name}`: {}", f.why(text, unit)))
        }
        (Err(_), Some((_, what, _))) => {
            return Err(format!(
                "`{name}` is in {what}: give a plain number, not `{text}`."
            ))
        }
        (Ok(x), Some(_)) => x,
        (_, None) => return Ok(value(text, now)),
    };
    let short = Value::Integer(x as i64);
    Ok(match now {
        Some(Value::String(_)) => x.to_string().into(),
        _ if x.fract() == 0.0 && x.abs() < 1e15 => short,
        _ => Value::Float(x),
    })
}

fn value(text: &str, now: Option<&Value>) -> Value {
    let on_off = match text.to_lowercase().as_str() {
        "on" | "yes" | "true" => Some(true),
        "off" | "no" | "false" => Some(false),
        _ => None,
    };
    match (now, on_off) {
        (Some(Value::Boolean(_)), Some(b)) => return Value::Boolean(b),
        (Some(Value::String(_)), _) => {
            // `"two\nlines"` as in a file
            if let Some(Value::String(s)) = text.parse().ok().filter(|_| text.starts_with('"')) {
                return Value::String(s);
            }
            let bare = |q: char| text.strip_prefix(q)?.strip_suffix(q);
            let word = bare('"').or_else(|| bare('\'')).unwrap_or(text);
            return Value::String(word.to_owned());
        }
        _ => {}
    }
    // TOML's own numbers, lists and quoted text
    if let Ok(v) = text.parse::<Value>() {
        return v;
    }
    on_off.map_or_else(|| Value::String(text.to_owned()), Value::Boolean)
}

/// How `get` prints a value.
pub fn show(v: &Value) -> String {
    match v {
        // the shortest text that reads back the same
        Value::Float(x) if x.is_finite() && *x != 0.0 && !(1e-4..1e7).contains(&x.abs()) => {
            format!("{x:e}")
        }
        other => other.to_string(),
    }
}

/// Texts that [`parse`] may take for this value, the plainest first.
pub fn typed(v: &Value) -> Vec<String> {
    let plain = match v {
        Value::Boolean(on) => if *on { "on" } else { "off" }.to_owned(),
        Value::String(s) => s.clone(),
        Value::Float(x) => short(*x),
        Value::Array(a) if a.iter().all(Value::is_float) => {
            let list: Vec<_> = a.iter().filter_map(Value::as_float).map(short).collect();
            format!("[{}]", list.join(", "))
        }
        other => other.to_string(),
    };
    vec![plain, show(v)]
}

/// `75`, not `75.0`.
fn short(x: f64) -> String {
    let text = show(&Value::Float(x));
    text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Table {
        "[line]\nz0 = 50.0\nopen = true\n[line.show]\nparts = false\n[[smith.markers]]\nname = \"L\"\ngamma = [0.5, 0.1]\n"
            .parse()
            .unwrap()
    }

    #[test]
    fn every_leaf_has_a_name_that_finds_it() {
        let root = sample();
        let all = leaves("", &Value::Table(root.clone()));
        let names: Vec<_> = all.iter().map(|(n, _)| n.as_str()).collect();
        for want in ["line.z0", "line.show.parts", "smith.markers.0.gamma"] {
            assert!(names.contains(&want), "{want} in {names:?}");
        }
        for (name, value) in &all {
            assert_eq!(at(&root, name), Some(value));
        }
        assert_eq!(at(&root, "line.z9"), None);
        assert_eq!(at(&root, "smith.markers.7.name"), None);
        assert_eq!(at(&root, ""), None);
    }

    #[test]
    fn put_changes_one_leaf_only() {
        let mut t = sample();
        put(&mut t, "smith.markers.0.name", "M".into()).unwrap();
        put(&mut t, "line.z0", 75.into()).unwrap();
        assert_eq!(at(&t, "smith.markers.0.name"), Some(&"M".into()));
        assert_eq!(at(&t, "line.z0"), Some(&75.into()));
        for bad in [
            "nope.z0",
            "line.z0.deep",
            "smith.markers.4",
            "line.show.x.y",
        ] {
            assert!(put(&mut t, bad, 1.into()).is_none(), "{bad}");
        }
    }

    #[test]
    fn a_missing_setting_keeps_the_name_it_was_given() {
        let mut t = sample();
        t.insert(OPEN_KEY.into(), "line".into());
        let e = |name: &str| edit(&t, name, "3").err().unwrap();
        assert!(e("line.z0.foo").contains("`line.z0.foo`"));
        assert!(e("z0.foo").contains("`line.z0.foo`"));
        assert!(e("nope.z0").contains("`line.nope.z0`. Similar: line.z0"));
        // the tab has one of that name, the project's own is not a setting
        assert_eq!(edit(&t, "open", "off").unwrap().name, "line.open");
        assert!(e("line").contains("is a group"));
        // the tab itself knows whether there is such a thing
        assert_eq!(edit(&t, "line.foo", "3").unwrap().name, "line.foo");
        assert_eq!(edit(&t, "foo", "3").unwrap().name, "line.foo");
        assert_eq!(edit(&t, "Line.Z0", "3").unwrap().name, "line.z0");
        assert_eq!(edit(&t, "z0", "3").unwrap().name, "line.z0");
    }

    #[test]
    fn differences_have_names() {
        let a = sample();
        assert!(changes(&a, &a).is_empty());
        let mut b = a.clone();
        put(&mut b, "smith.markers.0.name", "M".into()).unwrap();
        put(&mut b, "line.z0", Value::Float(50.0 * (1.0 + 1e-9))).unwrap();
        b["line"].as_table_mut().unwrap().remove("show");
        let names = |a: &Table, b: &Table| -> Vec<(String, bool)> {
            let all = changes(a, b).into_iter();
            all.map(|c| (c.path, c.to.is_some())).collect()
        };
        let want = [("line.show", false), ("smith.markers.0.name", true)];
        assert_eq!(names(&a, &b), want.map(|(n, k)| (n.to_owned(), k)));
        assert_eq!(names(&b, &a)[0], ("line.show.parts".into(), true));
        // another point: the whole list
        let list = b["smith"]["markers"].as_array_mut().unwrap();
        list.push(list[0].clone());
        assert_eq!(names(&a, &b)[1], ("smith.markers".into(), true));
    }

    #[test]
    fn typed_values_read_back() {
        let list = |x: &[f64]| Value::Array(x.iter().copied().map(Value::Float).collect());
        for (v, want) in [
            (Value::Float(75.0), "75"),
            (Value::Float(2.4e9), "2.4e9"),
            (Value::Float(0.1 + 0.2), "0.30000000000000004"),
            (Value::Boolean(true), "on"),
            (Value::Integer(3), "3"),
            ("a b".into(), "a b"),
            (list(&[25.0, -0.5]), "[25, -0.5]"),
        ] {
            assert_eq!(typed(&v)[0], want);
        }
        for text in [
            "",
            " a",
            "\"a\"",
            "two\nlines",
            "it's",
            "'",
            "\\",
            "on",
            "3",
        ] {
            let v: Value = text.into();
            let back = typed(&v).into_iter().map(|t| parse("a.b", &t, Some(&v)));
            assert!(back.into_iter().any(|b| b == Ok(v.clone())), "{text}");
        }
    }

    /// The same rules as in the boxes of the window.
    #[test]
    fn numbers_take_units() {
        let ctx = egui::Context::default();
        let state = crate::app::WavelabApp::fresh(&ctx).unwrap();
        let set = |name: &str, text: &str| {
            let edit = edit(&state, name, text)?;
            let mut lab = crate::app::WavelabApp::blank();
            let i = lab.tabs().iter().position(|m| m.name() == edit.group);
            lab.change(i.unwrap(), edit.table)?;
            let all = lab.tables()?;
            Ok::<_, String>(at(&all, name).and_then(Value::as_float).unwrap())
        };
        for (name, text, want) in [
            ("line.z0", "75", 75.0),
            ("line.z0", "0.075k", 75.0),
            ("line.z0", "75 ohm", 75.0),
            ("line.z0", "0.075 kΩ", 75.0),
            ("line.z0", "50,5", 50.5),
            ("line.frequency", "2.4GHz", 2.4e9),
            ("line.frequency", "2.4G", 2.4e9),
            ("line.frequency", "2400 MHz", 2.4e9),
            ("line.frequency", "1.5e3kHz", 1.5e6),
            ("line.frequency", "2,4 GHz", 2.4e9),
            ("smith.frequency", "2.4e9 Hz", 2.4e9),
            ("line.transient_length", "300mm", 0.3),
            ("line.transient_length", "5m", 5.0),
            ("line.generator_voltage", "20 mV", 0.02),
            ("media.medium.conductivity", "4 mS/m", 4e-3),
            ("line.length_wl", "0,25 λ", 0.25),
            ("antenna.steer_deg", "60 deg", 60.0),
        ] {
            if at(&state, name).is_none() {
                panic!("no {name}");
            }
            assert_eq!(set(name, text), Ok(want), "{name} {text}");
        }
        for (name, text, says) in [
            ("line.z0", "75 GHz", "between 1 and 1000 ohm"),
            ("line.z0", "5000", "between 1 and 1000 ohm"),
            ("line.z0", "1,000", "can be 1.000 or 1000"),
            ("line.frequency", "2.4 GHx", "Hz"),
            ("line.z0", "inf", "between"),
        ] {
            let e = set(name, text).unwrap_err();
            assert!(e.contains(name) && e.contains(says), "{e}");
        }
        for text in ["fast", "3 apples", "G", "", "Ω"] {
            assert!(value(text, None).is_str(), "{text}");
        }
    }

    /// A list of points, as the console echoes it.
    #[test]
    fn lists_of_groups_can_be_typed() {
        let ctx = egui::Context::default();
        let mut state = crate::app::WavelabApp::fresh(&ctx).unwrap();
        let point: Value = "[{ name = \"A\", impedance = [25.0, -50.0], visible = true }]"
            .parse()
            .unwrap();
        for text in typed(&point) {
            println!("{text}");
            let edit = edit(&state, "smith.points", &text).unwrap();
            let mut lab = crate::app::WavelabApp::blank();
            lab.change(0, edit.table).unwrap();
            let all = lab.tables().unwrap();
            assert!(at(&all, "smith.points.0.impedance").is_some(), "{text}");
            state.extend(all);
        }
    }

    #[test]
    fn the_present_kind_decides() {
        let b = Value::Boolean(false);
        assert_eq!(value("on", Some(&b)), Value::Boolean(true));
        assert_eq!(value("on", Some(&"x".into())), "on".into());
        assert_eq!(value("75", Some(&"x".into())), "75".into());
        assert_eq!(value("'a b'", Some(&"x".into())), "a b".into());
        let list = value("[25, -50.0]", None);
        assert_eq!(list.as_array().map(Vec::len), Some(2));
    }

    #[test]
    fn pure_numbers_take_no_unit() {
        let set = |name: &str, text: &str, now: Value| parse(name, text, Some(&now));
        for (name, text, what) in [
            ("line.length_wl", "300mm", "wavelengths"),
            ("antenna.spacing_wl", "150 mm", "wavelengths"),
            ("field.box_half_wl", "2m", "wavelengths"),
            ("antenna.steer_deg", "30m", "degrees"),
            ("ultrasound.beam.range_db", "-40 dBm", "dB"),
            ("ultrasound.space.wavefront_periods", "2s", "periods"),
            ("line.shown_delays", "8.5ns", "delays"),
        ] {
            let e = set(name, text, Value::Float(1.0)).unwrap_err();
            assert!(e.contains(name) && e.contains(what), "{e}");
        }
        // but their own
        for (name, text, want) in [
            ("antenna.floor_db", "-30dB", -30),
            ("antenna.steer_deg", "60°", 60),
            ("antenna.steer_deg", "60 deg", 60),
            ("field.tilt_deg", "+15 degrees", 15),
        ] {
            assert_eq!(
                set(name, text, Value::Float(1.0)),
                Ok(want.into()),
                "{name}"
            );
        }
        for (name, text) in [("antenna.steer_deg", "3dB"), ("line.loss_db", "3°")] {
            assert!(set(name, text, Value::Float(1.0)).is_err(), "{name}");
        }
        let off = set("ultrasound.space.surface_level_db", "-9 dB", "none".into());
        assert_eq!(off, Ok("-9".into()));
        // also while it is off
        assert!(set("ultrasound.space.surface_level_db", "-9m", "none".into()).is_err());
        let x = set("line.length_wl", " 0.3 ", Value::Float(1.0));
        assert_eq!(x, Ok(Value::Float(0.3)));
        for text in ["-1.5e-1", "2", "auto", "none"] {
            assert!(
                set("line.loss_db", text, Value::Float(1.0)).is_ok(),
                "{text}"
            );
        }
        assert!(set("field.camera.target_wl", "[1, 2, 3]", Value::Array(vec![])).is_ok());
        assert_eq!(
            set("line.frequency", "2GHz", 1.into()),
            Ok("2GHz".into()),
            "the setting reads it"
        );
    }

    #[test]
    fn long_numbers_are_printed_with_a_power() {
        assert_eq!(show(&Value::Float(2.4e9)), "2.4e9");
        assert_eq!(show(&Value::Float(50.0)), "50.0");
        assert_eq!(show(&Value::Float(0.0)), "0.0");
        assert_eq!(show(&Value::Float(3e-9)), "3e-9");
    }
}
