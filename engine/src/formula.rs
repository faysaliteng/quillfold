//! Sums with several steps between fields, such as `Price * Amount * 1.2`.
//!
//! Other programs keep them as a script. Only scripts that are one sum and nothing else are read, and they are worked out
//! here: no script runs. What cannot be read stays as it is.
use crate::Result;
use anyhow::{bail, Context};

/// Longer scripts, and sums inside of more brackets than this, are not read.
const LONGEST: usize = 20_000;
const DEEPEST: usize = 60;
/// What can be used besides + - * / and brackets, as people write it. Scripts have `Math.` in front.
const HELPERS: [&str; 6] = ["round", "min", "max", "abs", "floor", "ceil"];

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Sum {
    Number(f64),
    /// What a field holds. A script takes it as a number if it looks like one, and as text otherwise.
    Field(String),
    /// Something that is made into a number, where nothing counts as 0.
    Made(Box<Sum>),
    Minus(Box<Sum>),
    Two(char, Box<Sum>, Box<Sum>),
    Help(String, Vec<Sum>),
}
/// Scripts add numbers but join texts, so both have to be told apart.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    Number(f64),
    Text(String),
}
impl Value {
    fn number(&self) -> f64 {
        match self {
            Value::Number(n) => *n,
            Value::Text(t) if t.trim().is_empty() => 0.0,
            Value::Text(t) => t.trim().parse().unwrap_or(f64::NAN),
        }
    }
    fn text(&self) -> String {
        match self {
            Value::Number(n) => crate::sums::plain(*n),
            Value::Text(t) => t.clone(),
        }
    }
}

struct Reader<'a> {
    left: &'a str,
    script: bool,
}
impl Reader<'_> {
    fn eat(&mut self, t: &str) -> bool {
        self.left = self.left.trim_start();
        match self.left.strip_prefix(t) {
            Some(r) => { self.left = r; true }
            None => false,
        }
    }
    fn need(&mut self, t: &str) -> Result<()> {
        if !self.eat(t) {
            bail!("“{t}” is missing.");
        }
        Ok(())
    }
    fn sum(&mut self, deep: usize) -> Result<Sum> {
        let mut a = self.product(deep)?;
        loop {
            let op = if self.eat("+") { '+' } else if self.eat("-") { '-' } else { return Ok(a) };
            a = Sum::Two(op, Box::new(a), Box::new(self.product(deep)?));
        }
    }
    fn product(&mut self, deep: usize) -> Result<Sum> {
        let mut a = self.one(deep)?;
        loop {
            let op = if self.eat("*") { '*' } else if self.eat("/") { '/' } else { return Ok(a) };
            a = Sum::Two(op, Box::new(a), Box::new(self.one(deep)?));
        }
    }
    fn list(&mut self, deep: usize) -> Result<Vec<Sum>> {
        let mut out = vec![self.sum(deep)?];
        while self.eat(",") {
            out.push(self.sum(deep)?);
        }
        self.need(")")?;
        Ok(out)
    }
    fn one(&mut self, deep: usize) -> Result<Sum> {
        if deep > DEEPEST {
            bail!("There are too many brackets.");
        }
        if self.eat("(") {
            let s = self.sum(deep + 1)?;
            self.need(")")?;
            return Ok(s);
        }
        if self.eat("-") {
            return Ok(Sum::Minus(Box::new(self.one(deep + 1)?)));
        }
        if self.eat("+") {
            // In a script this makes a number of what follows.
            return Ok(Sum::Made(Box::new(self.one(deep + 1)?)));
        }
        self.left = self.left.trim_start();
        if self.left.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
            let n = self.left.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(self.left.len());
            let (t, r) = self.left.split_at(n);
            self.left = r;
            return t.parse().map(Sum::Number).ok().with_context(|| format!("“{t}” is not a number."));
        }
        if self.script { self.scripted(deep) } else { self.named(deep) }
    }
    /// The parts of a script that stand for a value.
    fn scripted(&mut self, deep: usize) -> Result<Sum> {
        for name in ["AFMakeNumber(", "Number(", "parseFloat("] {
            if self.eat(name) {
                let s = self.sum(deep + 1)?;
                self.need(")")?;
                return Ok(Sum::Made(Box::new(s)));
            }
        }
        if self.eat("Math.") {
            let h = HELPERS.iter().find(|h| self.eat(&format!("{h}("))).context("not known")?;
            return Ok(Sum::Help((*h).into(), self.list(deep + 1)?));
        }
        self.eat("this.");
        self.need("getField(")?;
        self.left = self.left.trim_start();
        let (name, rest) = crate::sums::quoted(self.left).context("no name")?;
        self.left = rest;
        self.need(")")?;
        self.need(".value")?;
        if self.left.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '.') {
            bail!("not known");
        }
        Ok(Sum::Field(name))
    }
    /// The same as people write it: the name of a field, in square brackets if it is not one plain word.
    fn named(&mut self, deep: usize) -> Result<Sum> {
        let of = |n: &str| Sum::Made(Box::new(Sum::Field(n.into())));
        if self.eat("[") {
            let n = self.left.find(']').context("“]” is missing behind the name of a field.")?;
            let (name, r) = self.left.split_at(n);
            self.left = &r[1..];
            return Ok(of(name.trim()));
        }
        let n = self.left.find(|c: char| !c.is_alphanumeric() && c != '_' && c != '.').unwrap_or(self.left.len());
        let (name, r) = self.left.split_at(n);
        if name.is_empty() {
            match self.left.chars().next() {
                Some(c) => bail!("“{c}” cannot stand here."),
                None => bail!("The formula is not complete."),
            }
        }
        self.left = r;
        if HELPERS.contains(&name) && self.eat("(") {
            let mut v = self.list(deep + 1)?;
            if matches!(name, "min" | "max") || v.len() == 1 {
                return Ok(Sum::Help(name.into(), v));
            }
            // Scripts can only round to whole numbers, so more digits are made by moving the point.
            let (2, "round", Some(&Sum::Number(n))) = (v.len(), name, v.get(1)) else { bail!("“{name}” takes one value{}.", if name == "round" { ", and how many decimals to keep" } else { "" }) };
            if n.fract() != 0.0 || n > 10.0 {
                bail!("The number of decimals has to be a whole number from 0 to 10.");
            }
            let by = || Box::new(Sum::Number(10f64.powi(n as i32)));
            let whole = Sum::Help(name.into(), vec![Sum::Two('*', Box::new(v.swap_remove(0)), by())]);
            return Ok(Sum::Two('/', Box::new(whole), by()));
        }
        Ok(of(name))
    }
}
fn whole(t: &str, script: bool) -> Result<Sum> {
    if t.len() > LONGEST {
        bail!("The formula is too long.");
    }
    let mut r = Reader { left: t, script };
    let s = r.sum(0)?;
    if script {
        r.eat(";");
    }
    if let Some(c) = r.left.trim_start().chars().next() {
        bail!("“{c}” cannot stand here.");
    }
    Ok(s)
}
/// Reads what a person typed.
pub(crate) fn typed(t: &str) -> Result<Sum> {
    if t.trim().is_empty() {
        bail!("Give a formula, for example Price * Amount.");
    }
    whole(t, false)
}
/// Reads a script, if it is nothing but one sum.
pub(crate) fn scripted(js: &str) -> Option<Sum> {
    let mut t = js.trim_start();
    // Some programs write the sum a second time in a remark in front of it.
    while let Some(r) = t.strip_prefix("/*") {
        t = r.split_once("*/")?.1.trim_start();
    }
    let t = t.strip_prefix("event.value")?.trim_start().strip_prefix('=').filter(|r| !r.starts_with('='))?;
    whole(t, true).ok()
}

impl Sum {
    /// The names of all fields in it, each once.
    pub fn names(&self) -> Vec<String> {
        fn go(s: &Sum, out: &mut Vec<String>) {
            match s {
                Sum::Field(n) => if !out.contains(n) { out.push(n.clone()) },
                Sum::Made(a) | Sum::Minus(a) => go(a, out),
                Sum::Two(_, a, b) => { go(a, out); go(b, out) }
                Sum::Help(_, v) => v.iter().for_each(|a| go(a, out)),
                Sum::Number(_) => {}
            }
        }
        let mut out = vec![];
        go(self, &mut out);
        out
    }
    pub fn rename(&mut self, to: &dyn Fn(&str) -> String) {
        match self {
            Sum::Field(n) => *n = to(n),
            Sum::Made(a) | Sum::Minus(a) => a.rename(to),
            Sum::Two(_, a, b) => { a.rename(to); b.rename(to) }
            Sum::Help(_, v) => v.iter_mut().for_each(|a| a.rename(to)),
            Sum::Number(_) => {}
        }
    }
    fn work(&self, of: &dyn Fn(&str) -> String) -> Value {
        use Value::*;
        match self {
            Sum::Number(n) => Number(*n),
            Sum::Field(n) => {
                let t = of(n);
                match t.trim().parse::<f64>().ok().filter(|v| v.is_finite()) { Some(v) => Number(v), None => Text(t) }
            }
            Sum::Made(a) => match a.work(of) {
                Number(n) => Number(n),
                Text(t) => Number(crate::sums::number_of(&t).unwrap_or(0.0)),
            },
            Sum::Minus(a) => Number(-a.work(of).number()),
            Sum::Two(op, a, b) => {
                let (a, b) = (a.work(of), b.work(of));
                match op {
                    '+' if matches!((&a, &b), (Number(_), Number(_))) => Number(a.number() + b.number()),
                    '+' => Text(a.text() + &b.text()),
                    '-' => Number(a.number() - b.number()),
                    '*' => Number(a.number() * b.number()),
                    _ => Number(a.number() / b.number()),
                }
            }
            Sum::Help(h, v) => {
                let v: Vec<f64> = v.iter().map(|a| a.work(of).number()).collect();
                Number(match h.as_str() {
                    // Halves go up, also below zero.
                    "round" => (v[0] + 0.5).floor(),
                    "min" => v.iter().copied().fold(f64::INFINITY, |a, b| if a.is_nan() || b.is_nan() { f64::NAN } else { a.min(b) }),
                    "max" => v.iter().copied().fold(f64::NEG_INFINITY, |a, b| if a.is_nan() || b.is_nan() { f64::NAN } else { a.max(b) }),
                    "abs" => v[0].abs(),
                    "floor" => v[0].floor(),
                    _ => v[0].ceil(),
                })
            }
        }
    }
    /// The result as it is stored. Something divided by nothing has none.
    pub fn result(&self, of: &dyn Fn(&str) -> String) -> String {
        match self.work(of) {
            Value::Number(n) if n.is_finite() => crate::sums::plain(n),
            Value::Number(_) => String::new(),
            Value::Text(t) => t,
        }
    }
    fn write(&self, script: bool) -> String {
        // A part that binds less than what is around it needs brackets.
        let rank = |s: &Sum| match s { Sum::Two('+' | '-', ..) => 1, Sum::Two(..) => 2, Sum::Minus(_) => 3, _ => 4 };
        let within = |s: &Sum, least: u8| if rank(s) < least { format!("({})", s.write(script)) } else { s.write(script) };
        match self {
            Sum::Number(n) => crate::sums::plain(*n),
            Sum::Field(n) if script => format!("getField({}).value", crate::sums::quote(n)),
            Sum::Field(n) => {
                let bare = n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') && !n.starts_with(|c: char| c.is_ascii_digit() || c == '.') && !HELPERS.contains(&n.as_str());
                if bare { n.clone() } else { format!("[{n}]") }
            }
            Sum::Made(a) if script => format!("AFMakeNumber({})", a.write(true)),
            Sum::Made(a) => if rank(a) < 4 { format!("({})", a.write(false)) } else { a.write(false) },
            Sum::Minus(a) => format!("-{}", within(a, 4)),
            Sum::Two(op, a, b) => {
                let r = rank(self);
                format!("{} {op} {}", within(a, r), within(b, r + 1))
            }
            Sum::Help(h, v) => format!("{}{h}({})", if script { "Math." } else { "" }, v.iter().map(|a| a.write(script)).collect::<Vec<_>>().join(", ")),
        }
    }
    pub fn words(&self) -> String {
        self.write(false)
    }
    pub fn script(&self) -> String {
        format!("event.value = {};", self.write(true))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(n: &str) -> String {
        match n { "A" => "10", "B" => "4", "unit price" => "2.5", "word" => "abc", _ => "" }.into()
    }

    #[test]
    fn typed_formulas() {
        for (t, want, again) in [
            ("A + B * 2", "18", "A + B * 2"), ("(A + B) * 2", "28", "(A + B) * 2"), ("A - B - 1", "5", "A - B - 1"), ("A - (B - 1)", "7", "A - (B - 1)"), ("[unit price]*B/2", "5", "[unit price] * B / 2"),
            ("-A + 1", "-9", "-A + 1"), ("round(A / B)", "3", "round(A / B)"), ("round(A / 3, 2)", "3.33", "round(A / 3 * 100) / 100"), ("max(A, B, 12) + min(A,B)", "16", "max(A, B, 12) + min(A, B)"), ("A * empty", "0", "A * empty"), ("A / empty", "", "A / empty"), ("A + empty", "10", "A + empty"), (".5*A", "5", "0.5 * A"), ("word + 1", "1", "word + 1"),
        ] {
            let s = typed(t).unwrap_or_else(|e| panic!("{t}: {e}"));
            assert_eq!((s.result(&of).as_str(), s.words().as_str()), (want, again), "{t}");
            // Written as a script and read again it is the same sum.
            assert_eq!(scripted(&s.script()).as_ref(), Some(&s), "{}", s.script());
        }
        for bad in ["", "  ", "A +", "* A", "(A", "A)", "[A", "A B", "1.2.3", "A; B", "A = 1", "getField(\"A\").value", "round()", "abs(A, B)", "round(A, B)", "round(A, 1.5)", "round(A, 11)", &"(".repeat(100_000), &"-".repeat(19_000)] {
            assert!(typed(bad).is_err(), "{}", &bad[..bad.len().min(30)]);
        }
    }
    #[test]
    fn scripts_as_other_programs_write_them() {
        for (js, want) in [
            (r#"event.value = this.getField("A").value * this.getField("B").value;"#, "40"),
            (r#"/** BVCALC A * B EVCALC **/ event.value=AFMakeNumber(getField("A").value) * AFMakeNumber(getField("B").value)"#, "40"),
            (r#"event.value = Math.round(this.getField('A').value / this.getField('B').value * 100) / 100"#, "2.5"),
            // Plus joins what is no number, as it does in the script.
            (r#"event.value = getField("A").value + getField("B").value"#, "14"),
            (r#"event.value = getField("A").value + getField("word").value"#, "10abc"),
            (r#"event.value = +getField("A").value + +getField("none").value"#, "10"),
        ] {
            assert_eq!(scripted(js).unwrap_or_else(|| panic!("{js}")).result(&of), want, "{js}");
        }
        for js in ["", "event.value", "event.value == 1", "event.value = x", "var a = 1; event.value = a", "event.value = 1; app.alert(1)", "event.value = getField(\"A\").valueAsString", "event.value = getField(\"A\").value.length", "event.value = 1 ? 2 : 3", "/* event.value = 1", "event.value = (function(){while(1);})()", "event.value = 'a'"] {
            assert_eq!(scripted(js), None, "{js}");
        }
    }
}
