//! The assistant: questions about a document and new words for it, from the model that the user has chosen, with the
//! user's own key. Everything here runs on threads of its own, so that the window and the engine need not wait.
mod client;
mod formats;
mod prompt;
#[cfg(test)]
mod tests;

use crate::arg;
use crate::keys::{self, Secret};
use anyhow::{anyhow, bail, Context, Result};
use base64::prelude::*;
use client::{Fault, Kind, Place, Stop, Times};
use formats::{Bit, Limits, Provider, Turn, Why};
use prompt::{Change, Mark, Task};
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

/// Under this name the keys are kept.
const SERVICE: &str = "AI";

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

// ---- Text that is ready to be sent

#[derive(Clone, Debug)]
pub struct Piece {
    pub page: usize,
    /// The paragraph, where the piece is one.
    pub id: usize,
    pub text: String,
}
/// Text that the engine has taken from a document. The window is told how much it is, and this is what gets sent.
#[derive(Clone, Default)]
pub struct Basket {
    pub pieces: Vec<Piece>,
    /// Pages without any text.
    pub empty: Vec<usize>,
    /// A picture from a page, as a PNG file. It is asked about alone.
    pub picture: Option<Vec<u8>>,
}
static BASKETS: Mutex<BTreeMap<u32, Basket>> = Mutex::new(BTreeMap::new());
static NEXT: AtomicU32 = AtomicU32::new(1);
/// The window needs no more at a time. Older ones are thrown away.
const MOST: usize = 12;

/// Puts more text into a basket, or into a new one. Tells what is in it now.
pub fn gather(basket: Option<u32>, more: Basket) -> Result<Value> {
    let mut all = lock(&BASKETS);
    let id = basket.unwrap_or_else(|| NEXT.fetch_add(1, SeqCst));
    if basket.is_none() {
        while all.len() >= MOST {
            all.pop_first();
        }
        all.insert(id, Basket::default());
    }
    let b = all.get_mut(&id).context("The text is no longer there. Start again.")?;
    b.pieces.extend(more.pieces);
    b.empty.extend(more.empty);
    b.picture = more.picture.or(b.picture.take());
    let sum = |f: fn(&str) -> usize| b.pieces.iter().map(|p| f(&p.text)).sum::<usize>();
    Ok(json!({ "basket": id, "words": sum(words), "pieces": b.pieces.len(), "empty": b.empty }))
}
fn basket(a: &Value) -> Result<Basket> {
    lock(&BASKETS).get(&arg(a, "basket")?).cloned().context("The text is no longer there. Start again.")
}
/// Chinese and Japanese have no spaces between words, so there each letter counts.
fn words(t: &str) -> usize {
    let dense = |c: char| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}');
    t.chars().filter(|c| dense(*c)).count() + t.split(|c: char| c.is_whitespace() || dense(c)).filter(|w| w.chars().any(char::is_alphanumeric)).count()
}
/// About how many tokens a text is. Each model counts in its own way, so this is on the safe side.
fn tokens(t: &str) -> usize {
    let plain = t.bytes().filter(u8::is_ascii).count();
    plain * 2 / 7 + (t.chars().count() - plain) + 1
}

// ---- Jobs

/// What happened to a piece of text.
#[derive(Clone, Debug, Serialize)]
pub struct Made {
    pub page: usize,
    pub id: usize,
    pub old: String,
    pub new: Option<String>,
}
#[derive(Default)]
struct State {
    text: String,
    thinking: bool,
    step: (usize, usize),
    notes: Vec<String>,
    done: bool,
    error: Option<Fault>,
    used: Option<(u64, u64)>,
    made: Vec<Made>,
    /// For each piece, whether an answer may still come.
    open: Vec<bool>,
}
struct Job {
    state: Mutex<State>,
    stop: Stop,
}
static JOBS: Mutex<BTreeMap<u32, Arc<Job>>> = Mutex::new(BTreeMap::new());

fn job(a: &Value) -> Result<Arc<Job>> {
    lock(&JOBS).get(&arg(a, "job")?).cloned().context("This answer is no longer there.")
}

fn begin(work: impl FnOnce(&Job) -> Result<(), Fault> + Send + 'static) -> Value {
    let id = NEXT.fetch_add(1, SeqCst);
    let job = Arc::new(Job { state: Mutex::default(), stop: Stop::default() });
    let mut all = lock(&JOBS);
    while all.len() >= MOST {
        if let Some((_, old)) = all.pop_first() {
            old.stop.stop();
        }
    }
    all.insert(id, job.clone());
    drop(all);
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&job)));
        let mut s = lock(&job.state);
        s.error = r.unwrap_or_else(|_| Err(Fault::new(Kind::Other, "Something went wrong inside the assistant."))).err();
        s.done = true;
    });
    json!(id)
}

/// Where to, which model, and how much it can take.
struct Talk {
    place: Place,
    model: String,
    limits: Limits,
    /// How many tokens of the document go into one question.
    room: usize,
    times: Times,
}

fn place(a: &Value) -> Result<Place> {
    let provider = Provider::named(&arg::<String>(a, "provider")?).context("Choose a provider first.")?;
    Place::new(provider, &arg::<Option<String>>(a, "url")?.unwrap_or_default())
}
fn with_key(a: &Value) -> Result<Place> {
    let mut p = place(a)?;
    p.key = keys::get(SERVICE, &p.base)?;
    if p.key.is_none() && p.provider.needs_key() {
        bail!("There is no key for {} yet. Enter one in the settings.", p.name());
    }
    Ok(p)
}
fn talk(a: &Value) -> Result<Talk> {
    let model = arg::<Option<String>>(a, "model")?.unwrap_or_default().trim().to_owned();
    if model.is_empty() {
        bail!("Choose a model first.");
    }
    if model.len() > 300 || model.contains("..") || model.chars().any(|c| c.is_control() || c.is_whitespace()) {
        bail!("This is not the name of a model.");
    }
    let place = with_key(a)?;
    let context = arg::<Option<u64>>(a, "context")?.unwrap_or(8192).clamp(1024, 2_000_000);
    let room = match (place.provider, arg::<Option<u64>>(a, "input")?) {
        // A model on this computer holds the text and the answer in the same space.
        (Provider::Ollama | Provider::LmStudio | Provider::Other, _) => context * 55 / 100,
        (_, Some(most)) => (most.min(1 << 40) * 6 / 10).min(60_000),
        _ => 60_000,
    };
    Ok(Talk { place, model, limits: Limits { output: arg::<Option<u64>>(a, "output")?.filter(|n| *n > 0), context }, room: room.max(500) as usize, times: Times::default() })
}

impl Job {
    /// Asks once. `show` puts the answer into the window as it comes.
    fn once(&self, t: &Talk, system: &str, turns: &[Turn], show: bool) -> Result<(String, Why), Fault> {
        let ask = t.place.provider.ask(&t.model, system, turns, t.limits);
        let (mut text, mut now) = (String::new(), (0, 0));
        let before = lock(&self.state).used;
        let why = t.place.talk(&ask, t.times, &self.stop, &mut |b| {
            let mut s = lock(&self.state);
            match b {
                Bit::Text(p) => {
                    s.thinking = false;
                    text += &p;
                    if show {
                        s.text += &p;
                    }
                }
                Bit::Thinking => s.thinking = true,
                // Providers count from the beginning of the answer each time.
                Bit::In(n) => now.0 = n,
                Bit::Out(n) => now.1 = n,
                _ => {}
            }
            if now != (0, 0) {
                let (i, o) = before.unwrap_or_default();
                s.used = Some((i + now.0, o + now.1));
            }
        });
        lock(&self.state).thinking = false;
        let why = why?;
        if t.place.provider == Provider::Ollama && now.0 + now.1 >= t.limits.context {
            self.note("The text and the answer were longer than what the model holds at once, so a part of them may have been left out. Raise that number in the settings, or choose fewer pages.");
        }
        Ok((text, why))
    }
    /// Asks, and asks again after a refusal that will pass. Not when a part of the answer is in the window already.
    fn patiently(&self, t: &Talk, system: &str, turns: &[Turn], show: bool) -> Result<(String, Why), Fault> {
        let shown = lock(&self.state).text.len();
        for wait in [2, 10] {
            match self.once(t, system, turns, show) {
                Err(f) if matches!(f.kind, Kind::Many | Kind::Trouble) && f.wait.unwrap_or(0) <= 60 && lock(&self.state).text.len() == shown => self.stop.pause(Duration::from_secs(f.wait.unwrap_or(wait)))?,
                r => return r,
            }
        }
        self.once(t, system, turns, show)
    }
    fn note(&self, n: impl Into<String>) {
        let (n, mut s) = (n.into(), lock(&self.state));
        if !s.notes.contains(&n) {
            s.notes.push(n);
        }
    }
    fn step(&self, k: usize, n: usize) {
        lock(&self.state).step = (k, n);
    }

    /// Answers a question about a text, in parts where it is too long for one question.
    fn answer(&self, t: &Talk, b: &Basket, task: &Task, before: &[Turn]) -> Result<(), Fault> {
        let mut room = t.room;
        loop {
            match self.answer_in(t, b, task, before, room) {
                // How much a model takes is not always known beforehand.
                Err(f) if f.kind == Kind::Long && room > 1500 && lock(&self.state).text.is_empty() => {
                    room /= 2;
                    lock(&self.state).notes.clear();
                }
                r => return r,
            }
        }
    }
    fn answer_in(&self, t: &Talk, b: &Basket, task: &Task, before: &[Turn], room: usize) -> Result<(), Fault> {
        let m = mark()?;
        let system = prompt::about_text(&m);
        // Of the talk so far, as much goes along as leaves space for the text.
        let (mut left, mut from) = (room / 4, before.len());
        for pair in before.rchunks(2) {
            let n = pair.iter().map(|t| tokens(&t.text)).sum::<usize>();
            if n > left {
                break;
            }
            (left, from) = (left - n, from - pair.len());
        }
        let turns = |text: String| {
            let mut all = before[from..].to_vec();
            all.push(Turn { text, ..Turn::default() });
            all
        };
        if !b.empty.is_empty() {
            self.note(format!("No text was found on {}, so nothing from there was read.", pages(&b.empty)));
        }
        let parts = parts(b, room, &m);
        let n = parts.len();
        if let [one] = &parts[..] {
            let (_, why) = self.once(t, &system, &turns(prompt::whole(&m, &one.text, task)), true)?;
            self.ending(&why);
            return Ok(());
        }
        if task.joined() {
            for (k, p) in parts.iter().enumerate() {
                self.step(k + 1, n);
                if k > 0 {
                    lock(&self.state).text += "\n\n";
                }
                match self.patiently(t, &system, &turns(prompt::part(&m, &p.text, task, k + 1, n)), true) {
                    Ok((_, Why::Done)) => {}
                    Ok((_, why)) => self.note(format!("The part from {} is not complete. {}", pages(&p.pages), ending(&why))),
                    Err(f) => {
                        self.unread(&parts[k..]);
                        return Err(f);
                    }
                }
            }
            return Ok(());
        }
        let mut notes = vec![];
        for (k, p) in parts.iter().enumerate() {
            self.step(k + 1, n + 1);
            match self.patiently(t, &system, &turns(prompt::part(&m, &p.text, task, k + 1, n)), false) {
                Ok((text, why)) => {
                    if why != Why::Done {
                        self.note(format!("What stands on {} was not read to its end. {}", pages(&p.pages), ending(&why)));
                    }
                    if text.trim() != "NOTHING" && !text.trim().is_empty() {
                        notes.push(text.trim().to_owned());
                    }
                }
                Err(f) => {
                    self.unread(&parts[k..]);
                    return Err(f);
                }
            }
        }
        self.step(n + 1, n + 1);
        // Many notes together may again be too long.
        for _ in 0..4 {
            if tokens(&notes.join("\n\n")) <= room || notes.len() < 2 {
                break;
            }
            let mut fewer = vec![];
            for group in groups(&notes, room / 2, |n| tokens(n)) {
                let (text, why) = self.patiently(t, &system, &turns(prompt::shorter(&m, &group.join("\n\n"), task)), false)?;
                if why != Why::Done {
                    self.note("Some notes on the text were cut short, so something may be missing.");
                }
                fewer.push(text);
            }
            notes = fewer;
        }
        self.note(format!("This text was too long for one question. It was read in {n} parts, and the answer was made from notes on them, so small things may be missing."));
        let all = if notes.is_empty() { "In no part was there anything for this.".to_owned() } else { notes.join("\n\n") };
        let (_, why) = self.patiently(t, &system, &turns(prompt::from_notes(&m, &all, task)), true)?;
        self.ending(&why);
        Ok(())
    }
    fn unread(&self, rest: &[Part]) {
        let mut all: Vec<_> = rest.iter().flat_map(|p| p.pages.clone()).collect();
        all.dedup();
        self.note(format!("Not everything was read. What is missing: {}.", pages(&all)));
    }
    fn ending(&self, why: &Why) {
        if *why != Why::Done {
            self.note(ending(why));
        }
    }

    /// Gets new words for pieces of text. What does not come back with its number is asked for again.
    fn change(&self, t: &Talk, b: &Basket, change: &Change) -> Result<(), Fault> {
        {
            let mut s = lock(&self.state);
            s.made = b.pieces.iter().map(|p| Made { page: p.page, id: p.id, old: p.text.clone(), new: None }).collect();
            s.open = vec![true; b.pieces.len()];
            s.step = (0, b.pieces.len());
        }
        let m = mark()?;
        let system = prompt::about_pieces(&m, change);
        let all: Vec<usize> = (0..b.pieces.len()).collect();
        let mut todo: VecDeque<(Vec<usize>, u32)> = groups(&all, t.portion(), |i| size(&b.pieces[*i])).into_iter().map(|g| (g, 0)).collect();
        while let Some((group, tried)) = todo.pop_front() {
            let list: Vec<_> = group.iter().map(|i| (i + 1, b.pieces[*i].text.as_str())).collect();
            let turn = [Turn { text: prompt::pieces(&m, &list), ..Turn::default() }];
            let (text, why) = match self.patiently(t, &system, &turn, false) {
                Err(f) if f.kind == Kind::Long && group.len() > 1 => (String::new(), Why::Full),
                r => r?,
            };
            let wanted: Vec<_> = group.iter().map(|i| i + 1).collect();
            let found = prompt::read_pieces(&m, &text, &wanted);
            let mut s = lock(&self.state);
            for (n, new) in found {
                s.made[n - 1].new = Some(new);
                s.open[n - 1] = false;
            }
            let rest: Vec<_> = group.into_iter().filter(|i| s.open[*i]).collect();
            if tried > 1 || (why == Why::Refused && tried > 0) {
                rest.iter().for_each(|i| s.open[*i] = false);
            } else if !rest.is_empty() {
                // Smaller portions are easier to keep in order.
                for half in rest.chunks(rest.len().div_ceil(2)).rev() {
                    todo.push_front((half.to_vec(), tried + 1));
                }
            }
            s.step.0 = s.open.iter().filter(|o| !**o).count();
        }
        Ok(())
    }
}
impl Talk {
    /// How many tokens of pieces go into one question. In short portions no model loses its place.
    fn portion(&self) -> usize {
        (self.room / 3).min(1500)
    }
}
/// The size of a piece with the line that marks it.
fn size(p: &Piece) -> usize {
    tokens(&p.text) + 12
}

fn mark() -> Result<Mark, Fault> {
    Mark::new().map_err(|_| Fault::new(Kind::Other, "This computer gave no random numbers, so nothing was sent."))
}
fn ending(why: &Why) -> String {
    match why {
        Why::Done => String::new(),
        Why::Full => "The model stopped, because this is the longest answer that it can give.".into(),
        Why::Refused => "The model or its provider did not want to answer this, or stopped in the middle.".into(),
        Why::Other(w) => format!("The model stopped early. The reason given is “{w}”."),
    }
}

/// Pages in words: "page 3" or "pages 1–4, 7".
fn pages(list: &[usize]) -> String {
    let mut runs: Vec<(usize, usize)> = vec![];
    for p in list {
        match runs.last_mut() {
            Some(r) if r.1 == *p => {}
            Some(r) if r.1 + 1 == *p => r.1 = *p,
            _ => runs.push((*p, *p)),
        }
    }
    let text: Vec<_> = runs.iter().map(|(a, b)| if a == b { format!("{}", a + 1) } else { format!("{}–{}", a + 1, b + 1) }).collect();
    format!("{} {}", if runs.len() == 1 && runs[0].0 == runs[0].1 { "page" } else { "pages" }, text.join(", "))
}

struct Part {
    text: String,
    pages: Vec<usize>,
}
/// Puts neighbours together as long as they fit.
fn groups<T: Clone>(all: &[T], room: usize, size: impl Fn(&T) -> usize) -> Vec<Vec<T>> {
    let mut out: Vec<Vec<T>> = vec![];
    let mut full = 0;
    for x in all {
        let n = size(x);
        if out.is_empty() || full + n > room {
            out.push(vec![]);
            full = 0;
        }
        full += n;
        out.last_mut().unwrap().push(x.clone());
    }
    out
}
/// The text with its pages marked, in parts that fit.
fn parts(b: &Basket, room: usize, m: &Mark) -> Vec<Part> {
    let mut small = vec![];
    for p in &b.pieces {
        let mut rest = p.text.trim();
        // A page that is too long by itself is divided, best between lines.
        while tokens(rest) > room {
            let mut n = 0;
            let full = |(_, c): &(usize, char)| {
                n += if c.is_ascii() { 2 } else { 7 };
                n > room * 7
            };
            let cut = rest.char_indices().find(full).map_or(rest.len(), |c| c.0);
            let at = rest[..cut].rfind('\n').or(rest[..cut].rfind(' ')).filter(|a| *a > cut / 2).unwrap_or(cut);
            small.push(Piece { text: rest[..at].to_owned(), ..*p });
            rest = rest[at..].trim_start();
        }
        small.push(Piece { text: rest.to_owned(), ..*p });
    }
    let whole = |g: Vec<Piece>| {
        let mut part = Part { text: String::new(), pages: vec![] };
        for p in g {
            if part.pages.last() != Some(&p.page) {
                part.text += &format!("{}\n", m.line(&format!("page {}", p.page + 1)));
                part.pages.push(p.page);
            }
            part.text += &format!("{}\n", p.text);
        }
        part.text.truncate(part.text.trim_end().len());
        part
    };
    groups(&small, room, size).into_iter().map(whole).collect()
}

// ---- Commands

/// Whether a command is for this module and needs no engine.
pub fn knows(cmd: &str) -> bool {
    matches!(cmd, "ai_look" | "ai_key" | "ai_forget" | "ai_models" | "ai_test" | "ai_ask" | "ai_plan" | "ai_poll" | "ai_made" | "ai_stop")
}

pub fn run(cmd: &str, a: &Value) -> Result<Value> {
    let flag = |k: &str| Ok::<_, anyhow::Error>(arg::<Option<bool>>(a, k)? == Some(true));
    let word = |k: &str| Ok::<_, anyhow::Error>(arg::<Option<String>>(a, k)?.unwrap_or_default());
    Ok(match cmd {
        // Whether there is a key is all that the window gets to know about it.
        "ai_look" => {
            let p = place(a)?;
            json!({ "address": p.base, "host": p.host, "name": p.name(), "here": p.here, "needs": p.provider.needs_key(), "key": keys::has(SERVICE, &p.base)?, "place": keys::PLACE })
        }
        "ai_key" => {
            let p = place(a)?;
            let key = Secret::new(arg::<String>(a, "key").map_err(|_| anyhow!("Enter a key."))?.trim());
            if key.show().is_empty() || !key.show().bytes().all(|b| b.is_ascii_graphic()) {
                bail!("This does not look like a key. A key has no spaces and only plain letters, numbers and signs.");
            }
            keys::set(SERVICE, &p.base, &key)?;
            Value::Null
        }
        "ai_forget" => {
            keys::remove(SERVICE, &place(a)?.base)?;
            Value::Null
        }
        "ai_models" => {
            let times = Times { quiet: Duration::from_secs(30), total: Duration::from_secs(60), ..Times::default() };
            json!(with_key(a)?.models(times, &Stop::default()).map_err(|f| anyhow!(f.text))?)
        }
        "ai_test" => {
            let mut t = talk(a)?;
            t.times = Times { quiet: Duration::from_secs(120), total: Duration::from_secs(180), ..t.times };
            begin(move |j| {
                let turn = [Turn { text: "This is a test of the connection. Answer with the word OK.".into(), ..Turn::default() }];
                let (_, why) = j.once(&t, "Answer as briefly as you can.", &turn, true)?;
                j.ending(&why);
                Ok(())
            })
        }
        "ai_ask" => {
            let (t, b) = (talk(a)?, basket(a)?);
            if let Some(p) = b.picture {
                let turn = [Turn { text: prompt::DESCRIBE.into(), picture: Some(BASE64_STANDARD.encode(p)), ..Turn::default() }];
                let system = prompt::about_picture(&word("to")?)?;
                return Ok(begin(move |j| {
                    let (_, why) = j.once(&t, &system, &turn, true)?;
                    j.ending(&why);
                    Ok(())
                }));
            }
            if b.pieces.is_empty() {
                bail!("There is no text here that could be sent. If these pages are pictures, use Recognise text first.");
            }
            let (task, to) = (word("task")?, word("to")?);
            if flag("change")? {
                let change = Change::named(&task, &to)?;
                begin(move |j| j.change(&t, &b, &change))
            } else {
                let task = Task::named(&task, &word("question")?, &to)?;
                let before = arg::<Option<Vec<Turn>>>(a, "before")?.unwrap_or_default();
                begin(move |j| j.answer(&t, &b, &task, &before))
            }
        }
        // How many questions a text will need.
        "ai_plan" => {
            let (t, b) = (talk(a)?, basket(a)?);
            json!(if flag("change")? { groups(&b.pieces, t.portion(), size).len() } else { parts(&b, t.room, &Mark::new()?).len() })
        }
        "ai_poll" => {
            let (j, from) = (job(a)?, arg::<Option<usize>>(a, "from")?.unwrap_or(0));
            let s = lock(&j.state);
            json!({
                "text": s.text.get(from..).unwrap_or_default(), "at": s.text.len(), "thinking": s.thinking, "step": s.step, "notes": s.notes, "done": s.done, "error": s.error,
                "used": s.used.map(|(i, o)| json!({ "in": i, "out": o })),
            })
        }
        "ai_made" => json!(lock(&job(a)?.state).made),
        "ai_stop" => {
            if let Ok(j) = job(a) {
                j.stop.stop();
            }
            Value::Null
        }
        _ => bail!("unknown command: {cmd}"),
    })
}
