//! What all places for files have in common.
use crate::keys::Secret;
use super::net::{Answer, Ask, Job, Net, Res, Trouble};
use super::signin::{Door, Tokens};
use super::{Cloud, Service};
use serde::Serialize;
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Debug, Default, Serialize)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub folder: bool,
    pub size: Option<u64>,
    /// When it was changed, as the service writes it (RFC 3339).
    pub changed: Option<String>,
    pub by: Option<String>,
    /// Changes with every new content.
    #[serde(skip)]
    pub version: String,
    /// Who has it checked out.
    pub locked: Option<String>,
    /// The folder it lies in, if the service says so.
    pub parent: Option<String>,
}
#[derive(Default, Serialize)]
pub struct Listing {
    pub items: Vec<Item>,
    /// Asks for the next page.
    pub next: Option<String>,
    /// How many files are left out because they are no PDFs.
    pub others: usize,
    /// The id of the folder itself, where files can be put. None where only folders lie.
    pub here: Option<String>,
}
impl Listing {
    /// Adds an entry, or only counts it.
    pub fn add(&mut self, i: Item) {
        if i.folder || i.name.to_lowercase().ends_with(".pdf") {
            self.items.push(i);
        } else {
            self.others += 1;
        }
    }
}
/// A version of somebody else that came in between, where the service cannot keep that from happening.
#[derive(Debug, Serialize)]
pub struct Between {
    pub by: String,
    pub when: String,
    pub version: String,
}

/// The way to one account.
pub struct Client<'a> {
    pub cloud: &'a Cloud,
    pub account: &'a str,
    pub service: &'static Service,
    pub job: &'a Arc<Job>,
}
impl Client<'_> {
    pub fn net(&self) -> &Net {
        &self.cloud.net
    }
    /// Whether a host belongs to the service. A name that begins with a dot stands for all hosts below it.
    fn knows(&self, host: &str) -> bool {
        self.service.place().hosts().iter().any(|h| if h.starts_with('.') { host.ends_with(h) } else { host == *h })
    }
    /// The host that was chosen in Set Up, for a service that has several.
    pub fn place(&self) -> String {
        self.cloud.program(self.service.app).ok().flatten().map(|p| p.place).unwrap_or_default()
    }
    /// The lasting permission, to withdraw it.
    pub fn token(&self) -> Option<Secret> {
        self.cloud.account(self.account).ok()?.refresh.map(Secret::new)
    }
    /// Asks with the permission of the person, and gets a new one if it has run out.
    pub fn ask(&self, make: impl Fn() -> Ask) -> Res<Answer> {
        let mut bad = None;
        loop {
            let ask = make();
            // An address may come from an answer of the service, or from the window. The permission goes to the service only.
            if !ask.host().is_some_and(|h| self.knows(h)) {
                return Err(Trouble::other("The address does not belong to the service, so nothing was sent there."));
            }
            let pass = self.cloud.pass(self.account, self.job, bad.as_ref())?;
            let a = self.net().ask(ask.bearer(&pass), self.job)?;
            if a.status != 401 || bad.is_some() {
                return Ok(a);
            }
            bad = Some(pass);
        }
    }
    /// Fetches a file, in several goes if the connection breaks.
    pub fn file(&self, make: impl Fn() -> Ask) -> Res<Vec<u8>> {
        let (mut last, mut renewed) = (Secret::new(""), false);
        loop {
            let r = self.net().file(self.job, || {
                let ask = make();
                if !ask.host().is_some_and(|h| self.knows(h)) {
                    return Err(Trouble::other("The address does not belong to the service, so nothing was sent there."));
                }
                last = self.cloud.pass(self.account, self.job, None)?;
                Ok(ask.bearer(&last))
            });
            match r {
                Err(Trouble::SignIn) if !renewed => {
                    renewed = true;
                    self.cloud.pass(self.account, self.job, Some(&last))?;
                }
                r => return r,
            }
        }
    }
}

/// What an answer means while a file is sent in pieces.
pub enum Step {
    Done(Item),
    /// So many bytes are there.
    From(usize),
    /// The service does not know the place any more.
    Gone,
    Broke,
    Bad(Trouble),
}
/// How a service takes a file in pieces. The address is the permission, so that the one of the person is not sent.
pub struct Way<'a> {
    pub url: &'a str,
    pub piece: usize,
    /// Asks how much has arrived, of so many bytes.
    pub status: fn(&str, usize) -> Ask,
    /// Reads the answer to a piece, or to that question.
    pub step: fn(&Answer, bool) -> Step,
}
/// Sends a file, and goes on where the connection broke off. `last` looks once more before the last piece makes it final.
/// None if the place is gone.
pub fn pieces(c: &Client, way: &Way, data: &Arc<Vec<u8>>, last: &dyn Fn() -> Res<()>) -> Res<Option<Item>> {
    let (mut from, mut vain) = (0, 0);
    let ask = |a: Ask, status: bool| match c.net().ask(a, c.job) {
        Ok(a) => Ok((way.step)(&a, status)),
        Err(Trouble::Offline) => Ok(Step::Broke),
        Err(e) => Err(e),
    };
    loop {
        let to = (from + way.piece).min(data.len());
        let end = to == data.len();
        c.job.done.store(from as u64, SeqCst);
        if end {
            last()?;
            c.job.check()?;
        }
        let put = Ask::put(way.url).head("Content-Range", format!("bytes {from}-{}/{}", to - 1, data.len())).pieces(vec![(data.clone(), from..to)]).counts();
        match ask(if end { put.commits() } else { put }, false)? {
            Step::Done(i) => return Ok(Some(i)),
            Step::Gone => return Ok(None),
            Step::Bad(e) => return Err(e),
            Step::From(n) if n > from => (from, vain) = (n, 0),
            // It broke. The service says how much has arrived.
            Step::From(_) | Step::Broke => {
                vain += 1;
                if vain > 4 {
                    return Err(Trouble::Offline);
                }
                c.job.sleep(Duration::from_millis(if cfg!(test) { 5 } else { 1000 } * vain))?;
                match ask((way.status)(way.url, data.len()), true)? {
                    Step::Done(i) => return Ok(Some(i)),
                    Step::Gone => return Ok(None),
                    Step::Bad(e) => return Err(e),
                    Step::From(n) => from = n,
                    Step::Broke => {}
                }
            }
        }
        if from >= data.len() {
            return Ok(None);
        }
    }
}

/// Who signed in: an id that stays the same, and a name to show.
pub struct Person {
    pub id: String,
    pub name: String,
}

/// Any service that can be connected.
pub trait Place: Sync {
    fn door(&self) -> &Door;
    /// The hosts that get the permission of the person.
    fn hosts(&self) -> &'static [&'static str];
    fn who(&self, c: &Client, t: &Tokens) -> Res<Person>;
    /// Withdraws the permission at the service, where it has a way for that.
    fn revoke(&self, _c: &Client) -> Res<()> {
        Ok(())
    }
}
/// A place for files.
pub trait Drive: Place {
    /// What is in a folder. Without one, where everything begins.
    fn list(&self, c: &Client, folder: Option<&str>, next: Option<&str>) -> Res<Listing>;
    fn search(&self, c: &Client, folder: Option<&str>, text: &str, next: Option<&str>) -> Res<Listing>;
    fn look(&self, c: &Client, id: &str) -> Res<Item>;
    fn fetch(&self, c: &Client, item: &Item) -> Res<Vec<u8>>;
    /// Puts a new version in place of `version`. If there is another one by now, it says so and changes nothing.
    fn replace(&self, c: &Client, id: &str, version: &str, data: &Arc<Vec<u8>>) -> Res<(Item, Option<Between>)>;
    /// Makes a new file. If the name is taken, it says so and changes nothing.
    fn create(&self, c: &Client, folder: &str, name: &str, data: &Arc<Vec<u8>>) -> Res<Item>;
    /// Fetches an older version, where `replace` can report one that came in between.
    fn fetch_version(&self, _c: &Client, _id: &str, _version: &str) -> Res<Vec<u8>> {
        Err(Trouble::Gone)
    }
}
