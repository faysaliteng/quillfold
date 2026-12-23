//! What buttons and boxes of a form do when they are clicked, and which scripts of a form do not run.
//!
//! No script is ever run. A few plain statements that forms often use are recognized by their text, and mean the same here
//! as the actions that PDF has without scripts.
use crate::fields::*;
use crate::file::{self, dict, get, name};
use crate::sums::{self, Arg};
use crate::{formdata, Doc, Result};
use anyhow::{anyhow, bail, Context};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::Duration;

/// What a click does.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Action {
    #[default]
    None,
    /// Sets fields back to how they were at the start: all of them, only these, or all except these.
    Reset {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        of: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        except: bool,
    },
    /// Opens a web address.
    Web { url: String },
    /// Goes to another page: first, previous, next, last, or a number that counts from 1.
    Go { to: String },
    /// Asks for the printer.
    Print,
    /// Shows or hides fields. A name can also stand for a group.
    Show { of: Vec<String>, hide: bool },
    /// Sends what is filled in to a web address, as fdf, xfdf, html (the way web pages do it) or the whole pdf.
    Submit {
        url: String,
        format: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        of: Vec<String>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        except: bool,
    },
    /// More than one of these, one after the other.
    Several { list: Vec<Action> },
    /// Something else that another program put there. It stays as it is, and does nothing here.
    Other,
}

/// A script that does nothing here.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Unrun {
    /// The field, or nothing if the script belongs to the document or a page.
    pub field: String,
    /// What it is there for, in a few words that go on after the name.
    pub job: String,
    pub page: Option<usize>,
    pub id: Option<usize>,
    pub script: String,
}

const STEPS: [(&str, &str); 4] = [("first", "FirstPage"), ("previous", "PrevPage"), ("next", "NextPage"), ("last", "LastPage")];
/// Bits of the /Flags entry of an action that sends the form.
const ALL_BUT: i64 = 1;
const AS_HTML: i64 = 1 << 2;
const AS_XFDF: i64 = 1 << 5;
const AS_PDF: i64 = 1 << 8;

// ---- Reading

/// The whole name of a field.
pub(crate) fn full_name(d: &Document, id: ObjectId) -> String {
    let mut parts = vec![];
    let mut at = Some(id);
    for _ in 0..64 {
        let Some(x) = at.and_then(|i| node(d, i)) else { break };
        let t = text_of(d, x, "T");
        if !t.is_empty() {
            parts.insert(0, t);
        }
        at = x.get(b"Parent").and_then(Object::as_reference).ok();
    }
    parts.join(".")
}
/// The fields that an action names, by name or by object.
fn named(d: &Document, x: &Dictionary, key: &str) -> Vec<String> {
    let one = |o: &Object| match o {
        Object::Reference(r) => match d.get_object(*r) {
            Ok(o @ Object::String(..)) => text(o),
            _ => full_name(d, *r),
        },
        o => text(o),
    };
    let all = match x.get(key.as_bytes()) {
        Ok(Object::Reference(r)) => match d.get_object(*r) {
            Ok(Object::Array(a)) => a.iter().map(one).collect(),
            _ => vec![one(&Object::Reference(*r))],
        },
        Ok(Object::Array(a)) => a.iter().map(one).collect(),
        Ok(o) => vec![one(o)],
        Err(_) => vec![],
    };
    all.into_iter().filter(|n: &String| !n.is_empty()).collect()
}
/// An address, which is kept as text or in the description of a file.
fn address(d: &Document, x: &Dictionary, key: &str) -> String {
    match get(d, x, key) {
        Some(Object::Dictionary(f)) => { let t = text_of(d, f, "F"); if t.is_empty() { text_of(d, f, "UF") } else { t } }
        Some(o) => text(o),
        None => String::new(),
    }
}
/// What an action with everything that follows it does. If one part is not known, none of it is done: half of it could be
/// worse than nothing.
pub(crate) fn read(d: &Document, a: &Dictionary) -> Action {
    let (mut todo, mut out) = (vec![a.clone()], vec![]);
    while let Some(x) = todo.pop() {
        if out.len() >= 20 {
            return Action::Other;
        }
        match get(d, &x, "Next") {
            Some(Object::Array(a)) => todo.extend(a.iter().rev().filter_map(|n| d.dereference(n).ok()?.1.as_dict().ok().cloned())),
            Some(Object::Dictionary(n)) => todo.push(n.clone()),
            _ => {}
        }
        match single(d, &x) {
            Some(v) => out.extend(v),
            None => return Action::Other,
        }
    }
    if out.len() > 1 { Action::Several { list: out } } else { out.pop().unwrap_or_default() }
}
fn single(d: &Document, x: &Dictionary) -> Option<Vec<Action>> {
    let except = int(d, x, "Flags") & ALL_BUT != 0;
    Some(vec![match name(d, x, "S").as_str() {
        "ResetForm" => { let of = named(d, x, "Fields"); Action::Reset { except: except && !of.is_empty(), of } }
        "URI" => Action::Web { url: get(d, x, "URI").map(text)? },
        "Named" => {
            let n = name(d, x, "N");
            if n == "Print" { Action::Print } else { Action::Go { to: STEPS.iter().find(|s| s.1 == n)?.0.into() } }
        }
        "GoTo" => {
            let mut holder = Dictionary::new();
            holder.set("A", x.clone());
            let to = file::place(d, &holder, &file::named_places(d))?;
            let page = match to.as_array().ok()?.first()? {
                Object::Reference(r) => d.page_iter().position(|p| p == *r)?,
                o => usize::try_from(o.as_i64().ok()?).ok()?,
            };
            Action::Go { to: (page + 1).to_string() }
        }
        "Hide" => Action::Show { of: Some(named(d, x, "T")).filter(|v| !v.is_empty())?, hide: get(d, x, "H").and_then(|h| h.as_bool().ok()).unwrap_or(true) },
        "SubmitForm" => {
            let f = int(d, x, "Flags");
            let of = named(d, x, "Fields");
            Action::Submit { url: address(d, x, "F"), format: if f & AS_PDF != 0 { "pdf" } else if f & AS_XFDF != 0 { "xfdf" } else if f & AS_HTML != 0 { "html" } else { "fdf" }.into(), except: except && !of.is_empty(), of }
        }
        "JavaScript" => return script(&text_of(d, x, "JS")),
        _ => return None,
    }])
}
/// The meaning of a script that is made only of plain statements that are known.
fn script(js: &str) -> Option<Vec<Action>> {
    if js.len() > 5000 {
        return None;
    }
    let mut out = vec![];
    for line in lines(js)? {
        let line = line.trim();
        if line.is_empty() || line.starts_with("//") && !line.contains('\n') {
            continue;
        }
        out.push(statement(line.strip_prefix("this.").unwrap_or(line))?);
    }
    (!out.is_empty() && out.len() <= 20).then_some(out)
}
/// Takes a script apart at the ends of its statements, but not inside of texts.
fn lines(js: &str) -> Option<Vec<String>> {
    let mut out = vec![String::new()];
    let (mut inside, mut skip, mut remark) = (None, false, false);
    let mut all = js.chars().peekable();
    while let Some(c) = all.next() {
        if remark {
            remark = !matches!(c, '\n' | '\r');
            continue;
        }
        match inside {
            None if c == '/' && all.peek() == Some(&'/') => remark = true,
            None if matches!(c, ';' | '\n' | '\r') => out.push(String::new()),
            None => {
                inside = matches!(c, '"' | '\'').then_some(c);
                out.last_mut()?.push(c);
            }
            Some(q) => {
                if c == q && !skip {
                    inside = None;
                }
                skip = c == '\\' && !skip;
                out.last_mut()?.push(c);
            }
        }
    }
    inside.is_none().then_some(out)
}
fn statement(t: &str) -> Option<Action> {
    let tight: String = t.chars().filter(|c| !c.is_whitespace()).collect();
    match tight.as_str() {
        "pageNum++" | "++pageNum" | "pageNum+=1" => return Some(Action::Go { to: "next".into() }),
        "pageNum--" | "--pageNum" | "pageNum-=1" => return Some(Action::Go { to: "previous".into() }),
        _ => {}
    }
    if let Some(n) = tight.strip_prefix("pageNum=") {
        return Some(Action::Go { to: (n.parse::<usize>().ok().filter(|n| *n < 1_000_000)? + 1).to_string() });
    }
    if let Some(r) = t.strip_prefix("getField(") {
        let (field, r) = sums::quoted(r.trim_start())?;
        let r: String = r.chars().filter(|c| !c.is_whitespace()).collect();
        let hide = match r.as_str() {
            ").display=display.hidden" | ").hidden=true" => true,
            ").display=display.visible" | ").hidden=false" => false,
            _ => return None,
        };
        return Some(Action::Show { of: vec![field], hide });
    }
    let (name, a) = sums::call(t.strip_prefix("app.launchURL").map(|r| format!("launchURL{r}")).as_deref().unwrap_or(t))?;
    match (name.as_str(), &a[..]) {
        ("resetForm", []) => Some(Action::Reset { of: vec![], except: false }),
        ("resetForm", [Arg::List(of)]) if !of.is_empty() => Some(Action::Reset { of: of.clone(), except: false }),
        ("resetForm", [Arg::Text(one)]) => Some(Action::Reset { of: vec![one.clone()], except: false }),
        ("print", _) => Some(Action::Print),
        ("launchURL", [Arg::Text(url), ..]) if t.starts_with("app.") => Some(Action::Web { url: url.clone() }),
        ("submitForm", [Arg::Text(url)]) => Some(Action::Submit { url: url.clone(), format: "fdf".into(), of: vec![], except: false }),
        _ => None,
    }
}
/// What a click on this place of a field does. Many programs keep it with the actions for the mouse.
pub(crate) fn click(d: &Document, widget: &Dictionary) -> Action {
    let up = dict(d, widget, "AA").and_then(|a| dict(d, a, "U"));
    match (dict(d, widget, "A").map(|a| read(d, a)), up.map(|a| read(d, a))) {
        (None, None) => Action::None,
        (Some(a), None) | (None, Some(a)) => a,
        (Some(Action::Other), _) | (_, Some(Action::Other)) => Action::Other,
        (Some(a), Some(b)) => {
            let flat = |a: Action| match a { Action::Several { list } => list, a => vec![a] };
            Action::Several { list: flat(b).into_iter().chain(flat(a)).collect() }
        }
    }
}

// ---- Writing

fn check_url(url: &str, schemes: &[&str]) -> Result<String> {
    let url = url.trim();
    let fine = schemes.iter().any(|p| url.to_lowercase().starts_with(p) && url.len() > p.len());
    if !fine || !url.chars().all(|c| c.is_ascii_graphic()) {
        bail!("Give a whole web address, for example https://example.com.");
    }
    Ok(url.into())
}
fn check_names(d: &Document, of: &[String]) -> Result<Vec<Object>> {
    let all: Vec<String> = nodes(d).into_iter().map(|n| n.name).collect();
    if let Some(n) = of.iter().find(|n| !used(all.iter(), n)) {
        bail!("There is no field called “{n}”.");
    }
    Ok(of.iter().map(|n| text_string(n)).collect())
}
/// Makes the action of a button. None takes it out.
pub(crate) fn write(d: &Document, a: &Action) -> Result<Option<Dictionary>> {
    let act = |s: &str| dictionary! { "Type" => "Action", "S" => s };
    let some = |mut x: Dictionary, of: &[String], except: bool| -> Result<Dictionary> {
        let v = check_names(d, of)?;
        if !v.is_empty() {
            x.set("Fields", v);
            if except {
                x.set("Flags", int(d, &x, "Flags") | ALL_BUT);
            }
        }
        Ok(x)
    };
    Ok(Some(match a {
        Action::None => return Ok(None),
        Action::Other => bail!("This action cannot be made here."),
        Action::Reset { of, except } => some(act("ResetForm"), of, *except)?,
        Action::Web { url } => {
            let mut x = act("URI");
            x.set("URI", Object::string_literal(check_url(url, &["http://", "https://", "mailto:"])?));
            x
        }
        Action::Print => {
            let mut x = act("Named");
            x.set("N", "Print");
            x
        }
        Action::Go { to } => match STEPS.iter().find(|s| s.0 == to) {
            Some(s) => {
                let mut x = act("Named");
                x.set("N", s.1);
                x
            }
            None => {
                let page = to.trim().parse::<usize>().ok().filter(|n| *n > 0).and_then(|n| d.page_iter().nth(n - 1)).context("Give the number of a page that is there.")?;
                let mut x = act("GoTo");
                x.set("D", vec![page.into(), "Fit".into()]);
                x
            }
        },
        Action::Show { of, hide } => {
            if of.is_empty() {
                bail!("Choose the fields to show or hide.");
            }
            let mut x = act("Hide");
            x.set("T", check_names(d, of)?);
            x.set("H", *hide);
            x
        }
        Action::Submit { url, format, of, except } => {
            let flags = match format.as_str() { "fdf" => 0, "xfdf" => AS_XFDF, "html" => AS_HTML, "pdf" => AS_PDF, _ => bail!("The form cannot be sent in this way.") };
            let mut x = act("SubmitForm");
            x.set("F", dictionary! { "Type" => "Filespec", "FS" => "URL", "F" => Object::string_literal(check_url(url, &["http://", "https://"])?) });
            x.set("Flags", flags);
            some(x, of, *except)?
        }
        Action::Several { list } => {
            // Each one points to the next.
            let mut next: Option<Dictionary> = None;
            for a in list.iter().rev() {
                let Some(mut x) = write(d, a)? else { continue };
                if let Some(n) = next {
                    x.set("Next", n);
                }
                next = Some(x);
            }
            return Ok(next);
        }
    }))
}

/// Gives the fields that an action names, and all that follows it, their new names. An action that only named fields that
/// are gone goes too, because without names it would mean all fields.
fn rename_all(d: &Document, x: &Dictionary, to: &dyn Fn(&str) -> Option<String>, depth: usize) -> Option<Dictionary> {
    let mut x = x.clone();
    let mut keep = true;
    if depth < 30 {
        let next: Vec<Dictionary> = match get(d, &x, "Next") {
            Some(Object::Array(a)) => a.iter().filter_map(|n| d.dereference(n).ok()?.1.as_dict().ok()).filter_map(|n| rename_all(d, n, to, depth + 1)).collect(),
            Some(Object::Dictionary(n)) => rename_all(d, n, to, depth + 1).into_iter().collect(),
            _ => vec![],
        };
        x.remove(b"Next");
        match next.len() {
            0 => {}
            1 => x.set("Next", next[0].clone()),
            _ => x.set("Next", next.into_iter().map(Object::from).collect::<Vec<_>>()),
        }
    }
    let key = match name(d, &x, "S").as_str() { "Hide" => "T", "ResetForm" | "SubmitForm" => "Fields", _ => "" };
    if !key.is_empty() && x.has(key.as_bytes()) {
        let old = named(d, &x, key);
        let new: Vec<String> = old.iter().filter_map(|n| to(n)).collect();
        if new.is_empty() && !old.is_empty() {
            // Of a list of exceptions nothing is left, so that it means all fields now.
            if key == "Fields" && int(d, &x, "Flags") & ALL_BUT != 0 {
                x.remove(b"Fields");
                x.set("Flags", int(d, &x, "Flags") & !ALL_BUT);
            } else {
                keep = false;
            }
        } else if new != old {
            x.set(key, new.iter().map(|n| text_string(n)).collect::<Vec<_>>());
        }
    }
    if keep {
        return Some(x);
    }
    // What came after it is still done.
    let next = x.get(b"Next").ok()?;
    match next {
        Object::Dictionary(n) => Some(n.clone()),
        Object::Array(a) => {
            let mut first = a.first()?.as_dict().ok()?.clone();
            if !first.has(b"Next") {
                first.set("Next", a[1..].to_vec());
            }
            Some(first)
        }
        _ => None,
    }
}
/// The same for all actions of one place of a field.
pub(crate) fn rename(d: &mut Document, widget: ObjectId, to: &dyn Fn(&str) -> Option<String>) -> Result<()> {
    let Some(old) = node(d, widget).filter(|w| w.has(b"A") || w.has(b"AA")) else { return Ok(()) };
    let mut w = old.clone();
    if let Some(a) = dict(d, old, "A") {
        match rename_all(d, a, to, 0) { Some(a) => w.set("A", a), None => drop(w.remove(b"A")) }
    }
    if let Some(aa) = dict(d, old, "AA") {
        let mut new = aa.clone();
        for key in ["U", "D", "E", "X", "Fo", "Bl"] {
            if let Some(a) = dict(d, aa, key) {
                match rename_all(d, a, to, 0) { Some(a) => new.set(key, a), None => drop(new.remove(key.as_bytes())) }
            }
        }
        if new.is_empty() { drop(w.remove(b"AA")) } else { w.set("AA", new) }
    }
    if w != *old {
        d.objects.insert(widget, w.into());
    }
    Ok(())
}
/// Keeps the actions of all fields right after fields got other names, or none if they were deleted.
pub(crate) fn renamed(d: &mut Document, names: &HashMap<String, Option<String>>) -> Result<()> {
    if names.is_empty() {
        return Ok(());
    }
    for n in nodes(d) {
        for p in &n.places {
            rename(d, p.id, &|o| names.get(o).cloned().unwrap_or(Some(o.into())))?;
        }
    }
    Ok(())
}

// ---- Doing

/// Whether a name of a list stands for this field, itself or as the group that it is in.
fn stands_for(of: &[String], field: &str) -> bool {
    of.iter().any(|n| field.strip_prefix(n.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('.')))
}
fn meant(of: &[String], except: bool, field: &str) -> bool {
    of.is_empty() || stands_for(of, field) != except
}

/// What a form sends: what kind of data it is, and the data.
pub struct Letter {
    pub mime: &'static str,
    pub data: Vec<u8>,
    /// The names of the fields in it.
    pub names: Vec<String>,
}

impl Doc {
    /// Sets some fields back to how they were at the start.
    pub fn reset_fields(&mut self, of: &[String], except: bool) -> Result<()> {
        self.reform("Reset form", crate::lock::FILL, |d, e| {
            formdata::without_copy(d)?;
            formdata::start_over(d, e, &|n| meant(of, except, &n.name))
        })
    }
    /// Shows or hides fields, as a button of the form asks for. A name can also stand for a group.
    pub fn show_fields(&mut self, of: &[String], hide: bool) -> Result<()> {
        self.reform(if hide { "Hide fields" } else { "Show fields" }, crate::lock::FILL, |d, _| {
            for n in nodes(d) {
                if helper(d, n.id) || !stands_for(of, &n.name) {
                    continue;
                }
                for p in &n.places {
                    let x = d.get_dictionary_mut(p.id)?;
                    let f = x.get(b"F").and_then(Object::as_i64).unwrap_or(4);
                    x.set("F", if hide { f | HIDDEN } else { f & !(HIDDEN | NO_VIEW) });
                }
            }
            Ok(())
        })
    }
    /// What a button that sends the form would send. Nothing is sent here.
    pub fn letter(&mut self, format: &str, of: &[String], except: bool) -> Result<Letter> {
        let mut data: Vec<_> = self.form_data()?.into_iter().filter(|f| f.kind != "signature" && !f.password).collect();
        data.retain(|f| meant(of, except, &f.name));
        let names = data.iter().map(|f| f.name.clone()).collect();
        let file = self.info().name;
        let (mime, data) = match format {
            "fdf" => ("application/vnd.fdf", formdata::write_fdf(&data, &file)),
            "xfdf" => ("application/vnd.adobe.xfdf", formdata::write_xfdf(&data, &file).into_bytes()),
            "html" => {
                let code = |t: &str| t.bytes().map(|b| match b { b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'*' => (b as char).to_string(), b' ' => "+".into(), _ => format!("%{b:02X}") }).collect::<String>();
                let pairs: Vec<String> = data.iter().flat_map(|f| f.values.iter().map(|v| format!("{}={}", code(&f.name), code(&v.replace('\n', "\r\n"))))).collect();
                ("application/x-www-form-urlencoded", pairs.join("&").into_bytes())
            }
            "pdf" => ("application/pdf", self.to_bytes()?),
            _ => bail!("The form cannot be sent in this way."),
        };
        Ok(Letter { mime, data, names })
    }
    /// The scripts of the document that do nothing here.
    pub fn unrun(&mut self) -> Result<Vec<Unrun>> {
        let mut d = self.parsed()?;
        tidy(&mut d)?;
        Ok(unrun(&d))
    }
}
/// Sends the data of a form. The window has asked the person before. Returns what the server says about it.
pub fn send(url: &str, l: &Letter) -> Result<String> {
    let url = check_url(url, &["http://", "https://"])?;
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    // The person agreed to one address, so the data is not handed on to another.
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).http_status_as_error(false).max_redirects(0).max_redirects_will_error(false).tls_config(tls).build().into();
    let reply = agent.post(&url).header("Content-Type", l.mime).send(&l.data[..]).map_err(|e| anyhow!("The form could not be sent: {e}."))?;
    let s = reply.status();
    match s.as_u16() {
        200..=299 => Ok(format!("The form was sent. The server took it ({}).", s.as_u16())),
        // Web forms often answer by sending the reader on to another page.
        301..=303 => Ok(format!("The form was sent. The server answered with the address of another page, which was not opened ({}).", s.as_u16())),
        n => bail!("The server did not take the form ({n}{}).", s.canonical_reason().map(|r| format!(", {r}")).unwrap_or_default()),
    }
}

// ---- What does not run

pub(crate) fn unrun(d: &Document) -> Vec<Unrun> {
    let mut out = vec![];
    let is = |x: Option<&Dictionary>| x.is_some_and(|a| name(d, a, "S") == "JavaScript");
    for n in nodes(d).iter().filter(|n| !helper(d, n.id)) {
        let at = n.places.first();
        let mut say = |job: &str, js: String| out.push(Unrun { field: n.name.clone(), job: job.into(), page: at.map(|p| p.page), id: at.map(|p| p.at), script: js.chars().take(2000).collect() });
        // A barcode of another program is kept up to date by a script.
        for (key, job) in [("K", "checks what is typed"), ("F", "changes how the value is shown"), ("V", "checks the value"), ("C", "works out the value")] {
            let Some(js) = sums::script(d, n.id, key).filter(|s| !s.trim().is_empty()) else { continue };
            let known = match key {
                "K" => sums::known_typing(&js),
                "F" => sums::formatted(d, n.id) || kind(d, n.id) != "text" && sums::known_showing(&js),
                "V" => sums::allowed(d, n.id).is_some(),
                _ => sums::simple(d, n.id).is_some() || sums::formula(d, n.id).is_some(),
            };
            if !known {
                say(job, js);
            }
        }
        for p in &n.places {
            let Some(w) = node(d, p.id) else { continue };
            for a in [dict(d, w, "A"), dict(d, w, "AA").and_then(|a| dict(d, a, "U"))].into_iter().flatten().filter(|a| is(Some(a)) && read(d, a) == Action::Other) {
                say("does something when it is clicked", text_of(d, a, "JS"));
            }
            for (key, job) in [("D", "does something when the mouse is pressed on it"), ("E", "does something when the mouse comes over it"), ("X", "does something when the mouse leaves it"), ("Fo", "does something when it is entered"), ("Bl", "does something when it is left")] {
                if let Some(a) = dict(d, w, "AA").and_then(|a| dict(d, a, key)).filter(|a| is(Some(a))) {
                    say(job, text_of(d, a, "JS"));
                }
            }
        }
    }
    let mut say = |job: &str, page: Option<usize>, js: String| out.push(Unrun { field: String::new(), job: job.into(), page, id: None, script: js.chars().take(2000).collect() });
    if let Ok(c) = d.catalog() {
        if let Some(t) = dict(d, c, "Names").and_then(|n| dict(d, n, "JavaScript")) {
            for js in named_scripts(d, t, 0) {
                say("is there for the other scripts, or runs when the document is opened", None, js);
            }
        }
        if let Some(a) = dict(d, c, "OpenAction").filter(|a| is(Some(a))) {
            say("runs when the document is opened", None, text_of(d, a, "JS"));
        }
        for (key, job) in [("WC", "runs when the document is closed"), ("WS", "runs before the document is saved"), ("DS", "runs when the document was saved"), ("WP", "runs before the document is printed"), ("DP", "runs when the document was printed")] {
            if let Some(a) = dict(d, c, "AA").and_then(|a| dict(d, a, key)).filter(|a| is(Some(a))) {
                say(job, None, text_of(d, a, "JS"));
            }
        }
    }
    for (i, p) in d.page_iter().enumerate() {
        for (key, job) in [("O", "runs when the page is shown"), ("C", "runs when the page is left")] {
            if let Some(a) = node(d, p).and_then(|p| dict(d, p, "AA")).and_then(|a| dict(d, a, key)).filter(|a| is(Some(a))) {
                say(job, Some(i), text_of(d, a, "JS"));
            }
        }
    }
    out
}
fn named_scripts(d: &Document, x: &Dictionary, depth: usize) -> Vec<String> {
    let mut out: Vec<String> = file::list(d, x, "Names").chunks_exact(2).filter_map(|p| d.dereference(&p[1]).ok()?.1.as_dict().ok()).map(|a| text_of(d, a, "JS")).collect();
    if depth < 32 {
        out.extend(file::refs(d, x, "Kids").into_iter().filter_map(|k| node(d, k)).flat_map(|k| named_scripts(d, k, depth + 1)));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_statements_are_known() {
        let go = |t: &str| Action::Go { to: t.into() };
        let show = |f: &str, hide| Action::Show { of: vec![f.into()], hide };
        for (js, want) in [
            ("this.resetForm();", vec![Action::Reset { of: vec![], except: false }]),
            ("resetForm(['a', \"b;c\"])", vec![Action::Reset { of: vec!["a".into(), "b;c".into()], except: false }]),
            ("this.pageNum++; // on we go\n", vec![go("next")]),
            ("this.pageNum = 3", vec![go("4")]),
            ("this.getField(\"x\").display = display.hidden;\nthis.getField('y').hidden = false", vec![show("x", true), show("y", false)]),
            ("this.print(true);", vec![Action::Print]),
            ("app.launchURL(\"https://example.com\", true);", vec![Action::Web { url: "https://example.com".into() }]),
        ] {
            assert_eq!(script(js), Some(want), "{js}");
        }
        for js in ["", ";;", "// nothing", "app.alert('x')", "this.pageNum = x", "if (a) this.resetForm()", "this.resetForm(); app.beep()", "getField('a').value = 1", "launchURL('https://example.com')", "resetForm('a", "this.this.resetForm()", "eval(\"this.resetForm()\")"] {
            assert_eq!(script(js), None, "{js}");
        }
    }
}
