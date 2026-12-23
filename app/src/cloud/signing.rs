//! Sending a document to people who sign it: what all signing services have in common.
//! First a draft is made there, which nobody is told of. Only then it is sent, so that a broken connection never leaves it
//! open whether people got it twice.
use super::drive::{Client, Place};
use super::net::{Res, Trouble};
use serde::{Deserialize, Serialize};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::time::Duration;

/// Where somebody signs or fills in something. In points, from the top left corner of the page as it is seen.
#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Mark {
    pub kind: MarkKind,
    /// Whose it is, as a place in the list of people.
    pub person: usize,
    /// Counted from 0.
    pub page: usize,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum MarkKind {
    Signature,
    Initials,
    Date,
    Text,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Signer {
    pub name: String,
    pub email: String,
    /// Otherwise the person only gets a copy.
    pub signs: bool,
}
#[derive(Clone, Debug, Deserialize)]
pub struct Letter {
    pub subject: String,
    #[serde(default)]
    pub message: String,
    pub people: Vec<Signer>,
    /// One after the other, in the order of the list.
    pub ordered: bool,
    pub marks: Vec<Mark>,
    /// Width and height of all pages, in points.
    pub pages: Vec<(f64, f64)>,
}
impl Letter {
    /// The place of a person in the order. People who are asked at once share the first.
    pub fn turn(&self, person: usize) -> usize {
        if self.ordered { person + 1 } else { 1 }
    }
    /// Looks over everything before anything goes online.
    pub fn check(&mut self) -> Res<()> {
        let bad = |s: String| Err(Trouble::Other(s));
        self.subject = self.subject.split_whitespace().collect::<Vec<_>>().join(" ");
        if self.subject.is_empty() {
            return bad("Write a subject for the message first.".into());
        }
        if self.subject.chars().count() > 100 {
            return bad("The subject is too long. It can have 100 characters.".into());
        }
        if !self.people.iter().any(|p| p.signs) {
            return bad("Name at least one person who signs.".into());
        }
        for p in &mut self.people {
            p.name = p.name.split_whitespace().collect::<Vec<_>>().join(" ");
            p.email = p.email.trim().into();
            if p.name.is_empty() {
                return bad("Somebody in the list has no name yet.".into());
            }
            let good = p.email.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.starts_with('.') && !b.ends_with('.') && !b.contains('@'));
            if !good || p.email.chars().any(|c| c.is_whitespace() || c.is_control() || "<>,;\"".contains(c)) || p.name.chars().count() > 100 || p.email.len() > 100 {
                return bad(format!("The email address of {} is not complete.", p.name));
            }
        }
        for (i, p) in self.people.iter().enumerate().filter(|(_, p)| p.signs) {
            if !self.marks.iter().any(|m| m.person == i && m.kind == MarkKind::Signature) {
                return bad(format!("{} has no place to sign yet. Put a signature on a page for each person who signs.", p.name));
            }
        }
        let fits = |m: &Mark| {
            let on = self.pages.get(m.page).is_some_and(|(w, h)| m.x >= 0.0 && m.y >= 0.0 && m.w > 0.0 && m.h > 0.0 && m.x + m.w <= w + 1.0 && m.y + m.h <= h + 1.0);
            on && self.people.get(m.person).is_some_and(|p| p.signs)
        };
        if self.marks.iter().all(fits) { Ok(()) } else { bad("One of the fields does not lie on a page, or belongs to nobody.".into()) }
    }
}

/// How far a document is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Draft,
    Waiting,
    Done,
    Declined,
    Cancelled,
    Expired,
}
/// What one person has done so far.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Doing {
    /// It is not yet the turn of this person.
    Later,
    Asked,
    Seen,
    Signed,
    Declined,
    /// Only gets a copy.
    Copy,
    Unknown,
}
#[derive(Debug, Serialize)]
pub struct Partner {
    pub name: String,
    pub email: String,
    pub doing: Doing,
    pub when: Option<String>,
}
#[derive(Debug, Serialize)]
pub struct Sent {
    pub id: String,
    pub subject: String,
    pub stage: Stage,
    pub when: Option<String>,
    /// Why it was declined or cancelled.
    pub why: Option<String>,
    pub people: Vec<Partner>,
}

pub trait Desk: Place {
    /// Whether a message of one's own goes along.
    fn message(&self) -> bool;
    /// Brings the document there. Nobody is told of it yet. Gives its id.
    fn draft(&self, c: &Client, l: &Letter, name: &str, data: &Arc<Vec<u8>>) -> Res<String>;
    /// Sends the draft to the people. Not stopped once it is on its way.
    fn send(&self, c: &Client, l: &Letter, id: &str) -> Res<()>;
    fn discard(&self, c: &Client, id: &str) -> Res<()>;
    /// What was sent, the newest first.
    fn list(&self, c: &Client, next: Option<&str>) -> Res<(Vec<Sent>, Option<String>)>;
    fn look(&self, c: &Client, id: &str) -> Res<Sent>;
    /// The document as it is there now.
    fn fetch(&self, c: &Client, id: &str) -> Res<Vec<u8>>;
    fn cancel(&self, c: &Client, id: &str, why: &str) -> Res<()>;
}

/// Sends a document. If it fails, the draft is thrown away, and the message says for certain whether people got it.
pub fn send(d: &dyn Desk, c: &Client, mut l: Letter, name: &str, data: &Arc<Vec<u8>>) -> Res<Sent> {
    l.check()?;
    let service = c.service.name;
    c.job.tell("Preparing…");
    let id = d.draft(c, &l, name, data)?;
    // From here on, stopping and breaks must not keep the tidying up from happening.
    let calm = Arc::default();
    let quiet = Client { cloud: c.cloud, account: c.account, service: c.service, job: &calm };
    let undone = |e: Trouble| {
        let left = match d.discard(&quiet, &id) {
            Ok(()) => String::new(),
            Err(_) => format!(" A draft is left in {service}, which nobody else can see."),
        };
        match e {
            Trouble::Stopped if left.is_empty() => Trouble::Stopped,
            Trouble::Stopped => Trouble::Other(format!("Stopped. Nothing was sent.{left}")),
            e => Trouble::Other(format!("{} Nothing was sent.{left}", e.say(service))),
        }
    };
    c.job.check().map_err(undone)?;
    c.job.tell("Sending…");
    c.job.done.store(c.job.total.load(SeqCst), SeqCst);
    let sent = d.send(&quiet, &l, &id);
    // Only these say for certain that it was not sent.
    if let Err(e @ (Trouble::Denied | Trouble::Full | Trouble::SignIn | Trouble::Gone)) = sent {
        return Err(undone(e));
    }
    // After a break or any other fault, the service knows whether it was sent.
    for round in 0..4 {
        match d.look(&quiet, &id) {
            Ok(s) if s.stage != Stage::Draft => return Ok(s),
            Ok(_) if round == 3 => return Err(undone(sent.err().unwrap_or(Trouble::Busy(0)))),
            Ok(_) => {}
            Err(_) if sent.is_ok() => return Ok(Sent { id, subject: l.subject.clone(), stage: Stage::Waiting, when: None, why: None, people: vec![] }),
            Err(_) => {}
        }
        std::thread::sleep(Duration::from_millis(if cfg!(test) { 5 } else { 1500 }));
    }
    Err(Trouble::Other(format!("The connection broke while it was being sent, so it is not known whether the people got it. Look at Sent for Signature in a while, before you send it again. {service} shows it there if it was sent.")))
}
