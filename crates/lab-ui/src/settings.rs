//! Settings of a tool as a TOML table, and back.
//!
//! A tool lists its settings once, in a function `settings(&self, s)` that
//! passes each to [`Fields::get`] and returns a tool made of the answers. The
//! same list writes the table, reads and checks a given one, and names every
//! key.

use std::cell::RefCell;
use std::ops::RangeInclusive;

pub use toml::{Table, Value};

use crate::typed;

/// The settings `walk` lists, as a table. `name` comes first in messages.
pub fn save<R>(name: &str, walk: impl FnOnce(&mut Fields) -> R) -> Table {
    let mut s = Fields::writer(name);
    walk(&mut s);
    s.out
}

/// Read a table with `blank`, which lists the defaults for what is left out.
///
/// `before` is the table of the present state, to tell what changes.
/// `by_hand`: `given` is that state with what somebody typed, not a file.
pub fn load<R>(
    name: &str,
    before: Table,
    blank: impl FnOnce(&mut Fields) -> R,
    given: Table,
    by_hand: bool,
) -> Result<R, String> {
    read(name, before, blank, given, by_hand).map_err(|faults| {
        let lines = faults
            .into_iter()
            .map(|(name, why)| format!("{name} {why}"));
        lines.collect::<Vec<_>>().join("\n")
    })
}

/// Errors come as name and reason.
fn read<R>(
    name: &str,
    before: Table,
    blank: impl FnOnce(&mut Fields) -> R,
    given: Table,
    by_hand: bool,
) -> Result<R, Vec<(String, String)>> {
    let sole = by_hand && changes(&given, &before) == 1;
    let mut s = Fields::reader(name, given, before, sole);
    let new = blank(&mut s);
    s.close();
    if s.errors.is_empty() {
        Ok(new)
    } else {
        Err(s.errors)
    }
}

/// Settings that differ, in groups and lists of groups too.
fn changes(a: &Table, b: &Table) -> usize {
    let off = |(key, value): (&String, &Value)| b.get(key).map_or(1, |old| differing(value, old));
    let gone = b.keys().filter(|key| !a.contains_key(*key));
    a.iter().map(off).sum::<usize>() + gone.count()
}

fn differing(a: &Value, b: &Value) -> usize {
    match (a, b) {
        (Value::Table(a), Value::Table(b)) => changes(a, b),
        (Value::Array(a), Value::Array(b))
            if a.len() == b.len() && a.iter().chain(b).all(Value::is_table) =>
        {
            a.iter().zip(b).map(|(a, b)| differing(a, b)).sum()
        }
        _ => usize::from(a != b),
    }
}

/// Take out what [`load`] would refuse, so that a file opens without it.
///
/// Returns the rest and what went: `clock.tempo` if there is no such name,
/// `clock.speed (must be …)` if the value is no good.
pub fn known<R>(
    name: &str,
    before: Table,
    blank: impl Fn(&mut Fields) -> R,
    mut given: Table,
) -> (Table, Vec<String>) {
    let mut s = Fields::writer("");
    blank(&mut s);
    let mut gone = Vec::new();
    strip(&mut given, &s.keys, "", &mut gone);
    // one value gone, another may not suit the default
    while let Err(faults) = read(name, before.clone(), &blank, given.clone(), false) {
        let was = gone.len();
        for (path, why) in &faults {
            let path = path[name.len()..].trim_start_matches('.');
            if take_out(&mut given, path) {
                gone.push(format!("{path} ({why})"));
            }
        }
        if gone.len() > was {
            continue;
        }
        // a default is at fault: out with the group it is in
        let (path, why) = &faults[0];
        let path = path[name.len()..].trim_start_matches('.');
        let Some((group, key)) = path.rsplit_once('.').filter(|p| take_out(&mut given, p.0)) else {
            break;
        };
        gone.push(format!("{group} ({key} {why})"));
    }
    (given, gone)
}

/// Stands for every name that somebody gave, in the keys of [`Fields::named`].
const ANY: &str = "*";

/// Drop the value at `a.0.b`; false if there is none.
fn take_out(t: &mut Table, path: &str) -> bool {
    let Some((first, rest)) = path.split_once('.') else {
        return t.remove(path).is_some();
    };
    match t.get_mut(first) {
        Some(Value::Table(t)) => take_out(t, rest),
        Some(Value::Array(a)) => {
            let (i, rest) = rest.split_once('.').unwrap_or((rest, ""));
            let item = i.parse::<usize>().ok().and_then(|i| a.get_mut(i));
            let item = item.and_then(Value::as_table_mut);
            item.is_some_and(|t| take_out(t, rest))
        }
        _ => false,
    }
}

fn strip(given: &mut Table, keys: &Table, path: &str, gone: &mut Vec<String>) {
    given.retain(|key, value| {
        let path = format!("{path}{key}");
        let named = keys.get(ANY).filter(|_| value.is_table());
        let fits = match (keys.get(key).or(named), value) {
            (None, _) => false,
            (Some(Value::Table(keys)), Value::Table(value)) => {
                strip(value, keys, &format!("{path}."), gone);
                true
            }
            (Some(Value::Array(of)), Value::Array(items)) => {
                if let Some(Value::Table(keys)) = of.first() {
                    let tables = items.iter_mut().filter_map(Value::as_table_mut);
                    tables.for_each(|t| strip(t, keys, &format!("{path}."), gone));
                }
                true
            }
            // words that may go out of use
            (Some(Value::Array(words)), Value::String(word))
                if !words.iter().any(Value::is_table) =>
            {
                words.is_empty()
                    || words
                        .iter()
                        .any(|w| w.as_str().is_some_and(|w| same(w, word)))
            }
            _ => true,
        };
        if !fits {
            gone.push(path);
        }
        fits
    });
}

/// When the setting `path`, such as `clock.t`, counts, if it does not now.
pub fn resting<R>(path: &str, walk: impl FnOnce(&mut Fields) -> R) -> Option<String> {
    let mut s = Fields::writer("");
    walk(&mut s);
    let found = s.resting.into_iter().find(|r| r.0[1..] == *path);
    found.map(|r| r.1)
}

/// Names of settings, each with the words that it may be.
pub type Words = Vec<(String, Vec<String>)>;

thread_local! {
    /// Gathers while [`with_words`] runs.
    static WORDS: RefCell<Option<Words>> = const { RefCell::new(None) };
}

/// Run `work`, which saves tools, and tell what those of their settings may be that take only words.
///
/// Beside the way, as the tables that tools return hold values and nothing else.
pub fn with_words<R>(work: impl FnOnce() -> R) -> (R, Words) {
    WORDS.set(Some(Words::new()));
    let done = work();
    (done, WORDS.take().unwrap_or_default())
}

/// One table on its way in or out.
pub struct Fields {
    path: String,
    /// What is left to read; none when writing.
    given: Option<Table>,
    /// The state before, as it was written.
    before: Table,
    out: Table,
    /// Every key met, whether it counts now or not.
    keys: Table,
    /// Keys given with another value than before.
    news: Vec<String>,
    /// Somebody set one thing, and this is all that changes.
    sole: bool,
    /// Why the keys that follow do not count.
    idle: Option<String>,
    /// What the keys that follow wait for.
    waits: Vec<String>,
    /// Settings that wait, with what for.
    resting: Vec<(String, String)>,
    /// Name and reason.
    errors: Vec<(String, String)>,
}

impl Fields {
    fn writer(path: &str) -> Self {
        Self {
            path: path.into(),
            given: None,
            before: Table::new(),
            out: Table::new(),
            keys: Table::new(),
            news: Vec::new(),
            sole: false,
            idle: None,
            waits: Vec::new(),
            resting: Vec::new(),
            errors: Vec::new(),
        }
    }

    fn reader(path: &str, given: Table, before: Table, sole: bool) -> Self {
        let new = |(key, value): &(&String, &Value)| before.get(*key) != Some(*value);
        let news = given.iter().filter(new).map(|(key, _)| key.clone());
        Self {
            news: news.collect(),
            sole,
            given: Some(given),
            before,
            ..Self::writer(path)
        }
    }

    /// One setting.
    pub fn get<T>(&mut self, key: &str, now: T, rule: impl Rule<T>) -> T {
        self.ask(key, &now, rule).unwrap_or(now)
    }

    /// One setting; `None` if the table leaves it out.
    ///
    /// Always `None` when writing.
    pub fn ask<T>(&mut self, key: &str, now: &T, rule: impl Rule<T>) -> Option<T> {
        self.keys.insert(key.into(), Value::Boolean(true));
        if self.given.is_none() {
            let list = |all: &mut Option<Words>| {
                if let (Some(all), Some(words)) = (all, rule.words()) {
                    all.push((format!("{}.{key}", self.path), words));
                }
            };
            WORDS.with_borrow_mut(list);
        }
        let Some(given) = &mut self.given else {
            if self.idle.is_none() {
                self.out.insert(key.into(), rule.write(now));
            }
            if !self.waits.is_empty() {
                let name = format!("{}.{key}", self.path);
                self.resting.push((name, self.waits.join(" and ")));
            }
            return None;
        };
        let value = given.remove(key)?;
        if let Some(why) = self.idle.as_ref().filter(|_| self.is_new(key)) {
            let e = format!("only counts with {why}");
            self.refuse(key, &e);
            return None;
        }
        let read = rule.read(&value);
        if read.is_none() {
            let e = format!("must be {}; got {}", rule.allowed(), show(&value));
            self.refuse(key, &e);
        }
        read
    }

    /// A table is being read, not written.
    pub fn reading(&self) -> bool {
        self.given.is_some()
    }

    /// The table has this setting, not read yet.
    pub fn has(&self, key: &str) -> bool {
        self.given.as_ref().is_some_and(|t| t.contains_key(key))
    }

    /// The table changes this setting of the state before.
    pub fn is_new(&self, key: &str) -> bool {
        self.news.iter().any(|k| k == key)
    }

    /// It was set by hand, and all else is as it was.
    pub fn is_alone(&self, key: &str) -> bool {
        self.sole && self.is_new(key)
    }

    /// A number of the state before.
    pub fn was<T: Number>(&self, key: &str) -> Option<T> {
        self.before.get(key).and_then(T::of)
    }

    /// A word of the state before.
    pub fn was_word(&self, key: &str) -> Option<&str> {
        self.before.get(key).and_then(Value::as_str)
    }

    /// Settings under one name.
    pub fn group<R>(&mut self, key: &str, walk: impl FnOnce(&mut Fields) -> R) -> R {
        let mut odd = None;
        let path = format!("{}.{key}", self.path);
        let mut inner = match &mut self.given {
            None => Fields::writer(&path),
            Some(given) => {
                let given = match given.remove(key) {
                    None => Table::new(),
                    Some(Value::Table(t)) => t,
                    Some(value) => {
                        odd = Some(value);
                        Table::new()
                    }
                };
                let before = self.before.get(key).and_then(Value::as_table).cloned();
                Fields::reader(&path, given, before.unwrap_or_default(), self.sole)
            }
        };
        inner.idle = self.idle.clone();
        inner.waits = self.waits.clone();
        let out = walk(&mut inner);
        inner.close();
        if let Some(value) = odd {
            let names = inner.keys.keys().map(String::as_str).filter(|k| *k != ANY);
            let names: Vec<&str> = names.collect();
            let (names, got) = (names.join(", "), show(&value));
            let e = format!("is a group of settings ({names}); got {got}");
            self.refuse(key, &e);
        }
        self.errors.append(&mut inner.errors);
        self.resting.append(&mut inner.resting);
        if !inner.out.is_empty() {
            self.out.insert(key.into(), Value::Table(inner.out));
        }
        self.keys.insert(key.into(), Value::Table(inner.keys));
        out
    }

    /// A list of up to `most` groups; `blank` holds their defaults.
    pub fn list<T: Clone>(
        &mut self,
        key: &str,
        now: &[T],
        most: usize,
        blank: &T,
        walk: impl Fn(&T, &mut Fields) -> T,
    ) -> Vec<T> {
        let path = format!("{}.{key}", self.path);
        let mut sample = Fields::writer(&path);
        // no item of the list
        let words = WORDS.take();
        walk(blank, &mut sample);
        WORDS.set(words);
        let of = vec![Value::Table(sample.keys)];
        self.keys.insert(key.into(), Value::Array(of));
        let Some(given) = &mut self.given else {
            let write = |(i, item): (usize, &T)| {
                let mut s = Fields::writer(&format!("{path}.{i}"));
                walk(item, &mut s);
                Value::Table(s.out)
            };
            let items = now.iter().take(most).enumerate().map(write).collect();
            self.out.insert(key.into(), Value::Array(items));
            return now.to_vec();
        };
        let Some(value) = given.remove(key) else {
            return now.to_vec();
        };
        let items = match value {
            Value::Array(items) if items.len() <= most && items.iter().all(Value::is_table) => {
                items
            }
            other => {
                let got = show(&other);
                let e = format!("must be a list of at most {most} groups; got {got}");
                self.refuse(key, &e);
                return Vec::new();
            }
        };
        let before = self.before.get(key).and_then(Value::as_array);
        // more or fewer of them: the whole list was given
        let sole = self.sole && before.is_some_and(|b| b.len() == items.len());
        let mut out = Vec::with_capacity(items.len());
        for (i, item) in items.into_iter().enumerate() {
            let Value::Table(item) = item else { continue };
            let old = before.and_then(|b| b.get(i)).and_then(Value::as_table);
            let old = old.cloned().unwrap_or_default();
            let mut s = Fields::reader(&format!("{path}.{i}"), item, old, sole);
            out.push(walk(blank, &mut s));
            s.close();
            self.errors.append(&mut s.errors);
        }
        out
    }

    /// Groups whose names somebody chose, such as parts, at most `most`; call it last.
    ///
    /// Every group that no other setting has claimed is one. `blank` holds the defaults of a
    /// new one. A table without any gets `now`.
    pub fn named<T: Clone>(
        &mut self,
        now: &[(String, T)],
        most: usize,
        blank: &T,
        walk: impl Fn(&T, &mut Fields) -> T,
    ) -> Vec<(String, T)> {
        let own: Vec<String> = self.keys.keys().cloned().collect();
        let given = self.given.as_ref().map(|t| {
            let groups = t.iter().filter(|(_, v)| v.is_table());
            groups.map(|(k, _)| k.clone()).collect::<Vec<_>>()
        });
        let out: Vec<(String, T)> = match given {
            Some(names) if names.len() > most => {
                let e = format!("is one group too many; there can be {most}");
                self.refuse(&names[most], &e);
                Vec::new()
            }
            Some(names) if !names.is_empty() => names
                .into_iter()
                .map(|name| {
                    let read = self.group(&name, |s| walk(blank, s));
                    (name, read)
                })
                .collect(),
            _ => {
                let now = now.iter().filter(|(name, _)| !own.contains(name));
                now.take(most)
                    .map(|(name, item)| (name.clone(), self.group(name, |s| walk(item, s))))
                    .collect()
            }
        };
        let mut sample = Fields::writer("");
        // no group of its own
        let words = WORDS.take();
        walk(blank, &mut sample);
        WORDS.set(words);
        self.keys.insert(ANY.into(), Value::Table(sample.keys));
        out
    }

    /// Settings that count only if `on`; `why` says when.
    ///
    /// Left over from before a change they are read, but no error.
    pub fn only<R>(&mut self, on: bool, why: &str, walk: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.idle.clone();
        if !on && outer.is_none() {
            self.idle = Some(why.into());
        }
        let out = walk(self);
        self.idle = outer;
        out
    }

    /// Settings that have no effect unless `on`; `why` says when they do.
    ///
    /// Unlike [`Fields::only`] they are kept and may be set: [`resting`] tells.
    pub fn counts<R>(&mut self, (on, why): (bool, &str), walk: impl FnOnce(&mut Self) -> R) -> R {
        let outer = self.waits.len();
        if !on {
            self.waits.push(why.into());
        }
        let out = walk(self);
        self.waits.truncate(outer);
        out
    }

    /// Words of a setting that a later version may drop.
    ///
    /// [`known`] then takes the setting out.
    pub fn passing(&mut self, key: &str, words: &[&str]) {
        let words = words.iter().map(|w| Value::String((*w).into())).collect();
        self.keys.insert(key.into(), Value::Array(words));
    }

    /// Refuse the table.
    pub fn refuse(&mut self, key: &str, text: &str) {
        let name = format!("{}.{key}", self.path);
        self.errors.push((name, text.into()));
    }

    /// Keys nobody asked for are typing errors.
    fn close(&mut self) {
        let left = self.given.take().unwrap_or_default();
        for key in left.keys() {
            let mut near = Vec::new();
            nearest(key, &self.keys, &self.path, &mut near);
            near.sort();
            near.truncate(3);
            let hint = if near.is_empty() {
                let all = self.keys.keys().map(String::as_str).filter(|k| *k != ANY);
                let all: Vec<&str> = all.collect();
                format!("; {} has {}", self.path, all.join(", "))
            } else {
                let near: Vec<String> = near.into_iter().map(|n| n.1).collect();
                format!("; did you mean {}?", near.join(" or "))
            };
            self.refuse(key, &format!("is not a setting{hint}"));
        }
    }
}

/// Names like `key`, with how far off they are.
fn nearest(key: &str, keys: &Table, path: &str, out: &mut Vec<(usize, String)>) {
    for (name, of) in keys.iter().filter(|(name, _)| *name != ANY) {
        let path = format!("{path}.{name}");
        let off = distance(key, name);
        let part = key.len() > 2 && name.contains(key) || name.len() > 2 && key.contains(&**name);
        if off <= 1 + name.len().min(key.len()) / 4 || part {
            out.push((off, path.clone()));
        }
        if let Value::Table(of) = of {
            nearest(key, of, &path, out);
        }
    }
}

/// Letters to insert, drop or replace.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut corner = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let swap = corner + usize::from(x != *y);
            corner = row[j + 1];
            row[j + 1] = swap.min(corner + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

/// A value as a message shows it.
fn show(value: &Value) -> String {
    match value {
        Value::Float(x) => short(*x),
        Value::String(s) if s.chars().count() > 40 => {
            format!("\"{}…\"", s.chars().take(40).collect::<String>())
        }
        Value::String(s) => format!("\"{s}\""),
        Value::Array(a) if a.len() <= 4 && !a.iter().any(|v| v.is_array() || v.is_table()) => {
            let list: Vec<String> = a.iter().map(show).collect();
            format!("[{}]", list.join(", "))
        }
        Value::Array(a) => format!("a list of {}", a.len()),
        Value::Table(_) => "a group of settings".into(),
        other => other.to_string(),
    }
}

/// Like `{}`, but `1e300` stays short.
fn short(x: f64) -> String {
    let size = x.abs();
    if x == 0.0 || (1e-3..1e6).contains(&size) || !x.is_finite() {
        x.to_string()
    } else {
        format!("{x:e}")
    }
}

/// Three digits of the least a setting worked out from others can be.
///
/// Never below it, so that what a message offers is allowed.
pub fn at_least(x: f64) -> String {
    short(inside(x, 1.0, |n| n >= x))
}

/// Three digits of the most it can be, never above it.
pub fn at_most(x: f64) -> String {
    short(inside(x, -1.0, |n| n <= x))
}

/// Three digits of `x`, or one step of the last `inward`.
fn inside(x: f64, inward: f64, fits: impl Fn(f64) -> bool) -> f64 {
    let text = format!("{x:.2e}");
    let near = text.split_once('e').and_then(|(digits, power)| {
        let digits = digits.replace('.', "").parse::<f64>().ok()?;
        Some((digits, power.parse::<i32>().ok()? - 2))
    });
    let Some((digits, power)) = near else {
        return x;
    };
    // through text: 0.3, not 0.30000000000000004
    let steps = [digits, digits + inward].map(|d| format!("{d}e{power}").parse().unwrap_or(x));
    steps.into_iter().find(|n| fits(*n)).unwrap_or(x)
}

/// Case, spaces and dashes do not matter.
fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| {
        let kept = s.chars().filter(|c| !matches!(c, ' ' | '-' | '_' | '–'));
        kept.flat_map(char::to_lowercase).collect::<String>()
    };
    plain(a) == plain(b)
}

/// How one kind of value is written and checked.
pub trait Rule<T> {
    fn write(&self, now: &T) -> Value;

    /// `None` if it is not allowed.
    fn read(&self, given: &Value) -> Option<T>;

    /// What is allowed, to follow "must be".
    fn allowed(&self) -> String;

    /// The words that are allowed, if there are only a few; not for on and off.
    fn words(&self) -> Option<Vec<String>> {
        None
    }
}

/// Numbers a setting can hold.
pub trait Number: Copy + PartialOrd {
    const WHOLE: bool;
    fn value(self) -> Value;
    fn of(given: &Value) -> Option<Self>;
}

fn real(given: &Value) -> Option<f64> {
    match given {
        Value::Float(x) => Some(*x),
        Value::Integer(n) => Some(*n as f64),
        _ => None,
    }
}

fn whole(given: &Value) -> Option<i64> {
    match given {
        Value::Integer(n) => Some(*n),
        Value::Float(x) if x.fract() == 0.0 && x.abs() < 1e15 => Some(*x as i64),
        _ => None,
    }
}

impl Number for f64 {
    const WHOLE: bool = false;
    fn value(self) -> Value {
        Value::Float(self)
    }
    fn of(given: &Value) -> Option<Self> {
        real(given)
    }
}

impl Number for f32 {
    const WHOLE: bool = false;
    fn value(self) -> Value {
        // 0.3, not 0.30000001192092896
        Value::Float(self.to_string().parse().unwrap_or(self.into()))
    }
    fn of(given: &Value) -> Option<Self> {
        real(given).map(|x| x as f32)
    }
}

impl Number for usize {
    const WHOLE: bool = true;
    fn value(self) -> Value {
        Value::Integer(self as i64)
    }
    fn of(given: &Value) -> Option<Self> {
        whole(given)?.try_into().ok()
    }
}

impl Number for i32 {
    const WHOLE: bool = true;
    fn value(self) -> Value {
        Value::Integer(self.into())
    }
    fn of(given: &Value) -> Option<Self> {
        whole(given)?.try_into().ok()
    }
}

/// A number in a range, with its unit for messages.
///
/// Written numbers are kept inside, so they can always be read back.
pub struct Num<T>(pub RangeInclusive<T>, pub &'static str);

impl<T: Number> Rule<T> for Num<T> {
    fn write(&self, now: &T) -> Value {
        if self.0.contains(now) {
            now.value()
        } else if *now > *self.0.end() {
            self.0.end().value()
        } else {
            self.0.start().value()
        }
    }

    fn read(&self, given: &Value) -> Option<T> {
        // `75 ohm`, `50,5`
        let typed = || {
            let x = typed::read(given.as_str()?, self.1, self.1).ok()?;
            T::of(&Value::Float(x))
        };
        T::of(given).or_else(typed).filter(|x| self.0.contains(x))
    }

    fn allowed(&self) -> String {
        let what = if T::WHOLE { "a whole number " } else { "" };
        let gap = if self.1.is_empty() { "" } else { " " };
        let [lo, hi] = [self.0.start(), self.0.end()].map(|x| show(&x.value()));
        format!("{what}between {lo} and {hi}{gap}{}", self.1)
    }
}

/// Zero, or a number in a range.
pub struct Off<T>(pub Num<T>);

impl<T: Number + Default> Rule<T> for Off<T> {
    fn write(&self, now: &T) -> Value {
        if *now == T::default() {
            now.value()
        } else {
            self.0.write(now)
        }
    }

    fn read(&self, given: &Value) -> Option<T> {
        self.0
            .read(given)
            .or_else(|| T::of(given).filter(|x| *x == T::default()))
    }

    fn allowed(&self) -> String {
        format!("0 or {}", self.0.allowed())
    }
}

/// An angle kept in radians, written in degrees. The range is in radians.
pub struct Degrees<T>(pub RangeInclusive<T>);

/// Fewest digits near `guess` that `same` takes for it.
pub fn fewest(guess: f64, same: impl Fn(f64) -> bool) -> Option<f64> {
    (0..17)
        .filter_map(|n| format!("{guess:.n$e}").parse().ok())
        .find(|x| same(*x))
}

impl Rule<f64> for Degrees<f64> {
    fn write(&self, now: &f64) -> Value {
        let x = now.clamp(*self.0.start(), *self.0.end());
        // degrees that read back as exactly these radians
        let exact = |x: f64| {
            let d = x.to_degrees();
            let near = [d, d.next_up(), d.next_down()];
            near.into_iter()
                .find_map(|d| fewest(d, |d| d.to_radians() == x))
        };
        // not every angle has them, but its neighbour does
        let near = x.to_degrees().to_radians();
        Value::Float(exact(x).or(exact(near)).unwrap_or(x.to_degrees()))
    }

    fn read(&self, given: &Value) -> Option<f64> {
        let x = real(given)?.to_radians();
        let inside = x.clamp(*self.0.start(), *self.0.end());
        // no degrees may give the very end, only its neighbour
        ((x - inside).abs() <= 1e-15 * inside.abs()).then_some(inside)
    }

    fn allowed(&self) -> String {
        let fits = |d: f64| self.read(&Value::Float(d)).is_some();
        degrees(*self.0.start(), *self.0.end(), fits)
    }
}

/// A range in tenths of a degree, no limit beyond what `fits`.
fn degrees(lo: f64, hi: f64, fits: impl Fn(f64) -> bool) -> String {
    let limit = |x: f64, inward: f64| {
        let tenths = (x.to_degrees() * 10.0).round();
        let mut steps = [tenths, tenths + inward].into_iter().map(|n| n / 10.0);
        short(steps.find(|d| fits(*d)).unwrap_or(x.to_degrees()))
    };
    format!("between {} and {} degrees", limit(lo, 1.0), limit(hi, -1.0))
}

impl Rule<f32> for Degrees<f32> {
    fn write(&self, now: &f32) -> Value {
        let x = now.clamp(*self.0.start(), *self.0.end());
        let d = f64::from(x).to_degrees();
        Value::Float(fewest(d, |d| d.to_radians() as f32 == x).unwrap_or(d))
    }

    fn read(&self, given: &Value) -> Option<f32> {
        let d = real(given).filter(|d| d.is_finite())?;
        let x = d.to_radians() as f32;
        self.0.contains(&x).then_some(x)
    }

    fn allowed(&self) -> String {
        let fits = |d: f64| self.read(&Value::Float(d)).is_some();
        degrees((*self.0.start()).into(), (*self.0.end()).into(), fits)
    }
}

/// On or off.
pub struct Flag;

impl Rule<bool> for Flag {
    fn write(&self, now: &bool) -> Value {
        Value::Boolean(*now)
    }

    fn read(&self, given: &Value) -> Option<bool> {
        match given {
            Value::Boolean(on) => Some(*on),
            Value::String(s) if same(s, "on") || same(s, "yes") => Some(true),
            Value::String(s) if same(s, "off") || same(s, "no") => Some(false),
            _ => None,
        }
    }

    fn allowed(&self) -> String {
        "true or false".into()
    }
}

/// One of a few choices, each with its word.
pub struct OneOf<'a, T>(pub &'a [(T, &'a str)]);

impl<T: PartialEq + Clone> Rule<T> for OneOf<'_, T> {
    fn write(&self, now: &T) -> Value {
        let word = self.0.iter().find(|c| c.0 == *now).or(self.0.first());
        Value::String(word.map_or("", |c| c.1).into())
    }

    fn read(&self, given: &Value) -> Option<T> {
        let word = given.as_str()?;
        let found = self.0.iter().find(|c| same(c.1, word))?;
        Some(found.0.clone())
    }

    fn allowed(&self) -> String {
        let words: Vec<&str> = self.0.iter().map(|c| c.1).collect();
        format!("one of {}", words.join(", "))
    }

    fn words(&self) -> Option<Vec<String>> {
        Some(self.0.iter().map(|c| c.1.to_owned()).collect())
    }
}

/// One of a few numbers.
pub struct Among<'a, T>(pub &'a [T]);

impl<T: Number> Rule<T> for Among<'_, T> {
    fn write(&self, now: &T) -> Value {
        now.value()
    }

    fn read(&self, given: &Value) -> Option<T> {
        T::of(given).filter(|x| self.0.contains(x))
    }

    fn allowed(&self) -> String {
        let list: Vec<String> = self.0.iter().map(|x| show(&x.value())).collect();
        format!("one of {}", list.join(", "))
    }
}

/// A word that stands for none, or the rule.
pub struct Or<R>(pub &'static str, pub R);

impl<T, R: Rule<T>> Rule<Option<T>> for Or<R> {
    fn write(&self, now: &Option<T>) -> Value {
        match now {
            Some(x) => self.1.write(x),
            None => Value::String(self.0.into()),
        }
    }

    fn read(&self, given: &Value) -> Option<Option<T>> {
        let Some(word) = given.as_str() else {
            return self.1.read(given).map(Some);
        };
        if same(word, self.0) {
            return Some(None);
        }
        // typed where a word was: `"0.5"` is the number
        let typed = || self.1.read(&word.parse::<Value>().ok()?);
        self.1.read(given).or_else(typed).map(Some)
    }

    fn allowed(&self) -> String {
        format!("\"{}\" or {}", self.0, self.1.allowed())
    }
}

/// So many values of one kind.
pub struct Each<R>(pub R);

impl<T, R: Rule<T>, const N: usize> Rule<[T; N]> for Each<R> {
    fn write(&self, now: &[T; N]) -> Value {
        Value::Array(now.iter().map(|x| self.0.write(x)).collect())
    }

    fn read(&self, given: &Value) -> Option<[T; N]> {
        let list = given.as_array().filter(|a| a.len() == N)?;
        let list: Option<Vec<T>> = list.iter().map(|v| self.0.read(v)).collect();
        list?.try_into().ok()
    }

    fn allowed(&self) -> String {
        format!("a list of {N}, each {}", self.0.allowed())
    }
}

/// Any number of values, up to a limit.
pub struct List<R>(pub R, pub usize);

impl<T, R: Rule<T>> Rule<Vec<T>> for List<R> {
    fn write(&self, now: &Vec<T>) -> Value {
        let some = now.iter().take(self.1);
        Value::Array(some.map(|x| self.0.write(x)).collect())
    }

    fn read(&self, given: &Value) -> Option<Vec<T>> {
        let list = given.as_array().filter(|a| a.len() <= self.1)?;
        list.iter().map(|v| self.0.read(v)).collect()
    }

    fn allowed(&self) -> String {
        format!("a list of at most {}, each {}", self.1, self.0.allowed())
    }
}

/// Text of at most so many letters.
pub struct Text(pub usize);

impl Rule<String> for Text {
    fn write(&self, now: &String) -> Value {
        Value::String(now.chars().take(self.0).collect())
    }

    fn read(&self, given: &Value) -> Option<String> {
        let text = given.as_str()?;
        (text.chars().count() <= self.0).then(|| text.into())
    }

    fn allowed(&self) -> String {
        format!("text in quotes, at most {} letters", self.0)
    }
}

/// `#rrggbb`, or `#rrggbbaa` if not opaque.
pub struct Colour;

impl Rule<egui::Color32> for Colour {
    fn write(&self, now: &egui::Color32) -> Value {
        let mut text = now.to_hex();
        if now.is_opaque() {
            text.truncate(7);
        }
        Value::String(text)
    }

    fn read(&self, given: &Value) -> Option<egui::Color32> {
        let text = given.as_str().filter(|s| s.is_ascii())?;
        egui::Color32::from_hex(text).ok()
    }

    fn allowed(&self) -> String {
        "a colour such as \"#0072b2\"".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Shape {
        Round,
        Square,
    }

    #[derive(Clone, Debug, PartialEq)]
    struct Tool {
        z0: f64,
        dim: f32,
        n: usize,
        turn: f32,
        shape: Shape,
        side: f64,
        limit: Option<f64>,
        names: Vec<String>,
        on: bool,
    }

    fn tool() -> Tool {
        Tool {
            z0: 50.0,
            dim: 0.3,
            n: 4,
            turn: -0.62,
            shape: Shape::Round,
            side: 2.0,
            limit: None,
            names: vec!["a".into()],
            on: true,
        }
    }

    impl Tool {
        fn settings(&self, s: &mut Fields) -> Self {
            let shapes = [(Shape::Round, "round"), (Shape::Square, "square-ish")];
            let shape = s.get("shape", self.shape, OneOf(&shapes));
            Self {
                z0: s.get("z0", self.z0, Num(1.0..=1000.0, "ohm")),
                n: s.get("count", self.n, Num(1..=32, "")),
                shape,
                side: s.only(shape == Shape::Square, "shape = square-ish", |s| {
                    s.get("side", self.side, Num(0.0..=9.0, "m"))
                }),
                limit: s.get("limit", self.limit, Or("auto", Num(0.0..=1.0, ""))),
                names: s.list("names", &self.names, 3, &String::new(), |name, s| {
                    s.get("name", name.clone(), Text(5))
                }),
                on: s.get("on", self.on, Flag),
                dim: s.group("look", |s| s.get("dim", self.dim, Num(0.1..=1.0, ""))),
                turn: s.group("look_2", |s| {
                    s.get("turn_deg", self.turn, Degrees(-3.0..=3.0))
                }),
            }
        }
    }

    fn read(text: &str) -> Result<Tool, String> {
        let before = save("tool", |s| tool().settings(s));
        load(
            "tool",
            before,
            |s| tool().settings(s),
            text.parse().unwrap(),
            false,
        )
    }

    fn error(text: &str) -> String {
        read(text).unwrap_err()
    }

    #[test]
    fn words_that_a_setting_may_be() {
        let ((), words) = with_words(|| {
            save("tool", |s| tool().settings(s));
        });
        let named = |name: &str| {
            let found = words.iter().find(|(path, _)| path == name);
            found.map(|(_, words)| words.join(" "))
        };
        assert_eq!(named("tool.shape").unwrap(), "round square-ish");
        assert_eq!(named("tool.z0"), None);
        // each of them can be set
        for word in ["round", "square-ish"] {
            read(&format!("shape = \"{word}\"")).unwrap();
        }
        let list = with_words(|| {
            let mut s = Fields::writer("tool");
            let ends = [(0, "short"), (1, "open")];
            s.list("parts", &[0, 1], 3, &0, |end, s| {
                s.get("end", *end, OneOf(&ends))
            });
        });
        let names: Vec<_> = list.1.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["tool.parts.0.end", "tool.parts.1.end"]);
        // nobody asked
        save("tool", |s| tool().settings(s));
        assert!(WORDS.take().is_none());
    }

    #[test]
    fn written_as_one_would_type_it() {
        let text = toml::to_string(&save("tool", |s| tool().settings(s))).unwrap();
        assert!(
            text.contains("dim = 0.3\n") && text.contains("limit = \"auto\"\n"),
            "{text}"
        );
        // digits enough for the same single-precision angle
        assert!(text.contains("turn_deg = -35.5233"), "{text}");
        assert!(!text.contains("side"), "does not count: {text}");
        assert_eq!(read(&text).unwrap(), tool());
        for turn in [0.1, 1.0, -2.999, 1e-7, 0.48] {
            let t = Tool { turn, ..tool() };
            let table = save("tool", |s| t.settings(s));
            assert_eq!(read(&toml::to_string(&table).unwrap()).unwrap(), t);
        }
    }

    #[test]
    fn right_angles_stay_right() {
        use std::f64::consts::PI;
        let rule = Degrees(-PI..=PI);
        assert_eq!(rule.write(&(-0.5 * PI)), Value::Float(-90.0));
        for i in 0..20_000 {
            let x = -PI + 0.000314 * i as f64;
            let written = rule.write(&x);
            let back = rule.read(&written).unwrap();
            assert!((back - x).abs() < 1e-15 * 4.0, "{x}");
            assert_eq!(rule.write(&back), written, "{x} settles at once");
        }
    }

    #[test]
    fn left_out_is_the_default_and_whole_numbers_do() {
        let t = read("z0 = 75\ncount = 7.0\non = \"off\"\nshape = \"Square ish\"").unwrap();
        assert_eq!((t.z0, t.n, t.on), (75.0, 7, false));
        assert_eq!((t.shape, t.side, t.dim), (Shape::Square, 2.0, 0.3));
        assert_eq!(read("limit = 0.5").unwrap().limit, Some(0.5));
        assert_eq!(read("limit = \"0.5\"").unwrap().limit, Some(0.5));
    }

    #[test]
    fn errors_say_what_is_allowed() {
        assert_eq!(
            error("z0 = -5"),
            "tool.z0 must be between 1 and 1000 ohm; got -5"
        );
        assert_eq!(
            error("z0 = nan"),
            "tool.z0 must be between 1 and 1000 ohm; got NaN"
        );
        assert_eq!(
            error("count = 1e300"),
            "tool.count must be a whole number between 1 and 32; got 1e300"
        );
        assert_eq!(
            error("shape = \"star\""),
            "tool.shape must be one of round, square-ish; got \"star\""
        );
        assert_eq!(
            error("limit = 7"),
            "tool.limit must be \"auto\" or between 0 and 1; got 7"
        );
        assert_eq!(
            error("on = 3\nz0 = true").lines().count(),
            2,
            "every error, not the first"
        );
        assert_eq!(
            error("look = 5"),
            "tool.look is a group of settings (dim); got 5"
        );
        assert_eq!(
            error("[[names]]\nname = \"abcdefg\""),
            "tool.names.0.name must be text in quotes, at most 5 letters; got \"abcdefg\""
        );
        let many = "names = [{}, {}, {}, {}]";
        assert_eq!(
            error(many),
            "tool.names must be a list of at most 3 groups; got a list of 4"
        );
    }

    /// `between A and B` holds what can be typed.
    #[test]
    fn limits_in_messages_are_allowed() {
        let ends = |text: &str| -> [f64; 2] {
            let words = text.strip_prefix("between ").unwrap();
            let words = words.strip_suffix(" degrees").unwrap();
            let (lo, hi) = words.split_once(" and ").unwrap();
            [lo.parse().unwrap(), hi.parse().unwrap()]
        };
        let rule = Degrees(0.1..=1.3);
        assert_eq!(Rule::<f64>::allowed(&rule), "between 5.8 and 74.4 degrees");
        for (lo, hi) in [
            (0.1, 1.3),
            (0.02, 80f64.to_radians()),
            (-0.7, 0.7),
            (-1.5, 1.5),
            (-0.8, 0.8),
            (-std::f64::consts::PI, std::f64::consts::PI),
            (1e-5, 2e-5),
        ] {
            let rule = Degrees(lo..=hi);
            for d in ends(&rule.allowed()) {
                assert!(rule.read(&Value::Float(d)).is_some(), "{lo} {hi}: {d}");
            }
            let rule = Degrees(lo as f32..=hi as f32);
            for d in ends(&rule.allowed()) {
                assert!(rule.read(&Value::Float(d)).is_some(), "f32 {lo} {hi}: {d}");
            }
        }
        // whole angles are not cut short
        let rule = Degrees(-85f32.to_radians()..=90f32.to_radians());
        assert_eq!(rule.allowed(), "between -85 and 90 degrees");

        for x in [0.012345, 0.0085971, 12.0, 999.6, 3.4049e-7, 0.3] {
            let read = |text: String| text.parse::<f64>().unwrap();
            for x in [x, -x] {
                let (lo, hi) = (read(at_least(x)), read(at_most(x)));
                assert!(lo >= x && hi <= x, "{x}: {lo} {hi}");
                assert!((lo - hi).abs() < 0.011 * x.abs(), "{x}: {lo} {hi}");
            }
        }
        assert_eq!(
            (at_least(0.012345), at_most(0.012345)),
            ("0.0124".into(), "0.0123".into())
        );
        assert_eq!((at_least(0.3), at_most(0.3)), ("0.3".into(), "0.3".into()));
    }

    /// Items of a list know what they were, and whether they alone change.
    #[test]
    fn a_list_tells_what_is_new_in_it() {
        let now = [(1.0, 2.0), (3.0, 4.0)];
        type Seen = Vec<[bool; 3]>;
        let walk = |s: &mut Fields| {
            let seen = std::cell::RefCell::new(Seen::new());
            s.list("pairs", &now, 5, &(0.0, 0.0), |p, s| {
                let news = [s.is_new("a"), s.is_new("b"), s.is_alone("a")];
                seen.borrow_mut().push(news);
                let any = || Num(-9.0..=9.0, "");
                (s.get("a", p.0, any()), s.get("b", p.1, any()))
            });
            s.get("c", 1.0, Num(0.0..=9.0, ""));
            seen.into_inner()
        };
        let before = save("t", walk);
        let after = |change: fn(&mut Table)| {
            let mut t = before.clone();
            change(&mut t);
            // the first call lists the keys
            let file = load("t", before.clone(), walk, t.clone(), false).unwrap();
            assert!(file.iter().all(|new| !new[2]), "a file is no hand");
            load("t", before.clone(), walk, t, true).unwrap()[1..].to_vec()
        };
        assert_eq!(after(|_| ()), [[false; 3]; 2]);
        let one = after(|t| t["pairs"][1]["a"] = 5.0.into());
        assert_eq!(one, [[false; 3], [true, false, true]]);
        let two = after(|t| {
            t["pairs"][1]["a"] = 5.0.into();
            t["c"] = 2.0.into();
        });
        assert_eq!(two, [[false; 3], [true, false, false]]);
        let more = after(|t| {
            let list = t["pairs"].as_array_mut().unwrap();
            list.push(list[0].clone());
        });
        assert_eq!(more[2], [true, true, false], "it came with the rest");
    }

    #[test]
    fn unknown_keys_name_the_close_ones() {
        assert_eq!(
            error("zo = 75"),
            "tool.zo is not a setting; did you mean tool.z0?"
        );
        assert_eq!(
            error("dim = 0.5"),
            "tool.dim is not a setting; did you mean tool.look.dim?"
        );
        let e = error("[look]\nxyz = 1");
        assert_eq!(e, "tool.look.xyz is not a setting; tool.look has dim");
        let given = "z0 = 75\nzo = 1\n[look]\ndim = 0.5\nnew = 3\n[[names]]\nname = \"b\"\nold = 1";
        let before = save("tool", |s| tool().settings(s));
        let blank = |s: &mut Fields| tool().settings(s);
        let (rest, gone) = known("tool", before, blank, given.parse().unwrap());
        assert_eq!(gone, ["look.new", "names.old", "zo"]);
        let t = read(&toml::to_string(&rest).unwrap()).unwrap();
        assert_eq!((t.z0, t.dim, t.names[0].as_str()), (75.0, 0.5, "b"));
    }

    #[test]
    fn idle_settings_are_known_but_refused() {
        let e = error("side = 3");
        assert_eq!(e, "tool.side only counts with shape = square-ish");
        let before = save("tool", |s| tool().settings(s));
        let blank = |s: &mut Fields| tool().settings(s);
        let (rest, gone) = known("tool", before, blank, "side = 3".parse().unwrap());
        assert_eq!(gone, ["side (only counts with shape = square-ish)"]);
        assert!(rest.is_empty());
        // left over from before the shape changed: no error
        let square = Tool {
            shape: Shape::Square,
            ..tool()
        };
        let mut table = save("tool", |s| square.settings(s));
        let before = table.clone();
        table.insert("shape".into(), "round".into());
        let t = load("tool", before, |s| tool().settings(s), table, true).unwrap();
        assert_eq!(t, tool());
    }

    #[test]
    fn settings_that_wait_say_what_for() {
        let walk = |mode: i32, open: bool| {
            move |s: &mut Fields| {
                let any = || Num(0.0..=9.0, "");
                s.counts((mode == 1, "mode = 1"), |s| {
                    s.get("a", 1.0, any());
                    s.counts((open, "open = true"), |s| s.get("b", 2.0, any()));
                    s.group("clock", |s| s.get("t", 3.0, any()));
                });
                s.get("c", 4.0, any());
            }
        };
        let why = |mode, open, path: &str| resting(path, walk(mode, open));
        assert_eq!(why(1, true, "b"), None);
        assert_eq!(why(1, false, "a"), None);
        assert_eq!(why(1, false, "b").unwrap(), "open = true");
        assert_eq!(why(2, false, "b").unwrap(), "mode = 1 and open = true");
        assert_eq!(why(2, true, "clock.t").unwrap(), "mode = 1");
        assert_eq!((why(2, false, "c"), why(2, false, "nothing")), (None, None));
        // kept and taken all the same
        let saved = save("t", walk(2, false));
        assert_eq!(saved.len(), 4, "{saved}");
        let mut given = saved.clone();
        given["b"] = 5.0.into();
        assert!(load("t", saved, walk(2, false), given, true).is_ok());
    }

    /// Every angle that can be written can be read, the ends too.
    #[test]
    fn angles_read_back_at_the_ends() {
        let far = 80f64.to_radians();
        for (lo, hi) in [(0.1, 1.3), (0.02, far), (-0.7, 0.7), (-0.8, 0.8)] {
            let rule = Degrees(lo..=hi);
            for x in [lo, hi, lo.next_up(), hi.next_down(), 0.3 * lo + 0.7 * hi] {
                let back = rule.read(&rule.write(&x)).expect("reads its own text");
                assert!((back - x).abs() < 1e-15 && (lo..=hi).contains(&back), "{x}");
            }
            for d in [lo.to_degrees() - 1e-6, hi.to_degrees() + 1e-6, f64::NAN] {
                assert_eq!(rule.read(&Value::Float(d)), None, "{d}");
            }
        }
        let e = Rule::<f64>::allowed(&Degrees(0.1..=1.3));
        assert_eq!(e, "between 5.8 and 74.4 degrees");
    }

    #[test]
    fn units_where_a_word_was() {
        let length = Or("auto", Num(0.0..=1.0, "m"));
        let read = |text: &str| length.read(&Value::String(text.into()));
        assert_eq!(read("300mm"), Some(Some(0.3)));
        assert_eq!(read("30 cm"), Some(Some(0.3)));
        assert_eq!(read("Auto"), Some(None));
        assert_eq!((read("300m"), read("a few mm")), (None, None));
        // pascals only where the check is in pascals
        let loud = |text: &str| Num(0.0..=1e6, "Pa").read(&Value::String(text.into()));
        assert_eq!(
            (loud("3Pa"), loud("3 kPa"), loud("3mPa")),
            (Some(3.0), Some(3e3), Some(3e-3))
        );
        assert_eq!(
            (loud("3,5"), loud("3dB"), loud("Pa")),
            (Some(3.5), None, None)
        );
        assert_eq!(Num(0.0..=9.0, "m").read(&Value::String("3Pa".into())), None);
        let full = Or("auto", Num(0.0..=1e6, "Pa"));
        assert_eq!(full.read(&Value::String("3kPa".into())), Some(Some(3e3)));
    }

    #[test]
    fn colours_are_hex() {
        let c = egui::Color32::from_rgb(0, 114, 178);
        assert_eq!(Colour.write(&c), Value::String("#0072b2".into()));
        for c in [c, c.gamma_multiply(0.5), egui::Color32::TRANSPARENT] {
            assert_eq!(Colour.read(&Colour.write(&c)), Some(c));
        }
        for bad in ["blue", "#12", "é", ""] {
            assert_eq!(Colour.read(&Value::String(bad.into())), None);
        }
    }

    /// Parts by name: any number, in and out of a file, faults by their name.
    #[test]
    fn groups_that_somebody_named() {
        type Bag = Vec<(String, f64)>;
        let walk = |bag: &Bag, s: &mut Fields| -> (f64, Bag) {
            let a = s.get("size", 1.0, Num(0.0..=2.0, "m"));
            let each = |x: &f64, s: &mut Fields| s.get("x", *x, Num(0.0..=9.0, "m"));
            (a, s.named(bag, 3, &5.0, each))
        };
        let bag = |list: &[(&str, f64)]| -> Bag {
            list.iter().map(|(n, x)| ((*n).to_owned(), *x)).collect()
        };
        let first = bag(&[("c1", 1.0), ("size", 7.0)]);
        // a name that is a setting is none
        let saved = save("t", |s| walk(&first, s));
        assert_eq!(saved.to_string(), "size = 1.0\n\n[c1]\nx = 1.0\n");
        let read = |text: &str, by_hand| {
            let given = text.parse().unwrap();
            load("t", saved.clone(), |s| walk(&first, s), given, by_hand)
        };
        assert_eq!(read("", false).unwrap().1, bag(&[("c1", 1.0)]));
        let two = read("[a]\nx = 3\n[b]", false).unwrap().1;
        assert_eq!(two, bag(&[("a", 3.0), ("b", 5.0)]));
        assert_eq!(read("[c1]\nx = \"20mm\"", true).unwrap().1[0].1, 0.02);
        let e = read("[a]\nx = 30", false).unwrap_err();
        assert!(e.starts_with("t.a.x must be between 0 and 9 m"), "{e}");
        let e = read("[a]\n[b]\n[c]\n[d]", false).unwrap_err();
        assert!(e.starts_with("t.d is one group too many"), "{e}");
        let e = read("[a]\ny = 1", false).unwrap_err();
        assert!(
            e.starts_with("t.a.y is not a setting; did you mean t.a.x?"),
            "{e}"
        );
        let given = "colour = 1\n[a]\nx = 2\nz = 1".parse().unwrap();
        let (rest, gone) = known("t", saved.clone(), |s| walk(&first, s), given);
        assert_eq!(rest, "[a]\nx = 2".parse().unwrap());
        assert_eq!(gone, ["a.z", "colour"]);
    }
}
