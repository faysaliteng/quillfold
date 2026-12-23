//! Files in the cloud. Nothing here goes online by itself: each request belongs to something that the person has just asked for.
//! The commands run on threads of their own, so that the editor can be used while a file is on its way.
#[path = "box.rs"]
mod box_com;
mod chest;
mod docusign;
mod drive;
mod dropbox;
mod esign;
mod google;
mod graph;
mod net;
mod signin;
mod signing;
#[cfg(test)]
mod tests;

use crate::keys::Secret;
use crate::{arg, Reply, Worker};
use anyhow::{anyhow, bail, Context, Result};
use chest::Store;
use drive::{Client, Drive, Item, Place};
use net::{Job, Net, Res, Trouble};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use signin::Program;
use signing::Desk;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A service that people can connect.
struct Service {
    id: &'static str,
    name: &'static str,
    /// Services of one company share the registration of the program.
    app: &'static str,
    kind: Kind,
    /// Hosts to choose from in Set Up, with their names. The first one counts if none is chosen.
    places: &'static [(&'static str, &'static str)],
}
enum Kind {
    Drive(&'static dyn Drive),
    Desk(&'static dyn Desk),
}
impl Service {
    fn place(&self) -> &'static dyn Place {
        match self.kind {
            Kind::Drive(d) => d,
            Kind::Desk(d) => d,
        }
    }
    fn drive(&self) -> Result<&'static dyn Drive> {
        match self.kind {
            Kind::Drive(d) => Ok(d),
            Kind::Desk(_) => bail!("{} is no place for files.", self.name),
        }
    }
    fn desk(&self) -> Result<&'static dyn Desk> {
        match self.kind {
            Kind::Desk(d) => Ok(d),
            Kind::Drive(_) => bail!("Documents cannot be sent for signature with {}.", self.name),
        }
    }
}
static SERVICES: &[Service] = &[
    Service { id: "onedrive", name: "OneDrive", app: "microsoft", kind: Kind::Drive(&graph::OneDrive), places: &[] },
    Service { id: "sharepoint", name: "SharePoint", app: "microsoft", kind: Kind::Drive(&graph::SharePoint), places: &[] },
    Service { id: "google", name: "Google Drive", app: "google", kind: Kind::Drive(&google::Google), places: &[] },
    Service { id: "dropbox", name: "Dropbox", app: "dropbox", kind: Kind::Drive(&dropbox::Dropbox), places: &[] },
    Service { id: "box", name: "Box", app: "box", kind: Kind::Drive(&box_com::BoxCom), places: &[] },
    Service {
        id: "docusign",
        name: "DocuSign",
        app: "docusign",
        kind: Kind::Desk(&docusign::DocuSign),
        places: &[("account.docusign.com", "Real documents"), ("account-d.docusign.com", "Developer account, for trying out")],
    },
    Service {
        id: "esign",
        name: "Foxit eSign",
        app: "esign",
        kind: Kind::Desk(&esign::ESign),
        places: &[("na1.foxitesign.foxit.com", "United States"), ("eu1.foxitesign.foxit.com", "European Union"), ("na2.foxitesign.foxit.com", "Canada"), ("au1.foxitesign.foxit.com", "Australia")],
    },
];
fn service(id: &str) -> Result<&'static Service> {
    SERVICES.iter().find(|s| s.id == id).context("There is no such service.")
}

/// The ID that a build of Quillfold brings along, with the secret if the service hands one out for programs like this.
/// None lies in the source. The person may enter another one.
fn built_in(app: &str) -> Option<Program> {
    let (client, secret) = match app {
        "microsoft" => (option_env!("QUILLFOLD_MICROSOFT_CLIENT"), None),
        "docusign" => (option_env!("QUILLFOLD_DOCUSIGN_CLIENT"), None),
        "dropbox" => (option_env!("QUILLFOLD_DROPBOX_CLIENT"), None),
        "google" => (option_env!("QUILLFOLD_GOOGLE_CLIENT"), option_env!("QUILLFOLD_GOOGLE_SECRET")),
        _ => (None, None),
    };
    let some = |s: Option<&str>| s.filter(|s| !s.is_empty()).map(String::from);
    Some(Program { client: some(client)?, secret: some(secret).map(Secret::new), place: first_place(app).into() })
}
fn places(app: &str) -> &'static [(&'static str, &'static str)] {
    SERVICES.iter().find(|s| s.app == app).map_or(&[], |s| s.places)
}
fn first_place(app: &str) -> &'static str {
    places(app).first().map_or("", |p| p.0)
}

/// All that is remembered. It lies in the key store of the system, with an entry for each account, and nowhere else.
#[derive(Clone, Default)]
struct Saved {
    apps: BTreeMap<String, App>,
    accounts: Vec<Account>,
}
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct App {
    client: String,
    #[serde(default)]
    secret: Option<String>,
    #[serde(default)]
    place: String,
}
#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Account {
    id: String,
    service: String,
    /// Who it is, for the service.
    person: String,
    name: String,
    /// None once the service has asked to sign in again.
    refresh: Option<String>,
}

/// Where an open document came from.
#[derive(Clone)]
struct Link {
    account: String,
    item: Item,
}

/// A file that is about to be opened. What was signed belongs to no folder, so that it has no link.
struct Fetched {
    data: Vec<u8>,
    name: String,
    link: Option<Link>,
}

pub struct Cloud {
    net: Net,
    programs: Store,
    people: Store,
    saved: Mutex<Option<Saved>>,
    /// The short-lived permissions, with the time they end.
    passes: Mutex<HashMap<String, (Secret, Instant)>>,
    /// Two requests at once must not both use up the token that brings a new one.
    renewing: Mutex<()>,
    jobs: Mutex<HashMap<String, Arc<Job>>>,
    links: Mutex<HashMap<u32, Link>>,
    /// Files that were fetched and are about to be opened.
    waiting: Mutex<HashMap<u32, Fetched>>,
    browser: Box<dyn Fn(&str) -> Res<()> + Send + Sync>,
}
static COUNT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
impl Default for Cloud {
    fn default() -> Cloud {
        // Tests run side by side in one program, so each has entries of its own.
        let more = if cfg!(test) { format!(" {}", COUNT.fetch_add(1, SeqCst)) } else { String::new() };
        Cloud {
            net: Net::default(),
            programs: Store(format!("cloud programs{more}")),
            people: Store(format!("cloud{more}")),
            saved: Mutex::default(),
            passes: Mutex::default(),
            renewing: Mutex::default(),
            jobs: Mutex::default(),
            links: Mutex::default(),
            waiting: Mutex::default(),
            browser: Box::new(show),
        }
    }
}

#[cfg(not(any(test, feature = "devserver")))]
fn show(url: &str) -> Res<()> {
    crate::open_address(url).map_err(|_| Trouble::other("The browser could not be opened."))
}
/// In the test server no browser is opened. The server that plays the services plays the person as well: it answers with
/// the way back at once.
#[cfg(any(test, feature = "devserver"))]
fn show(url: &str) -> Res<()> {
    let at = Net::default().place(url)?;
    std::thread::spawn(move || {
        let agent: ureq::Agent = ureq::Agent::config_builder().max_redirects(0).max_redirects_will_error(false).http_status_as_error(false).build().into();
        let to = agent.get(&at).call().ok().and_then(|r| r.headers().get("Location")?.to_str().ok().map(String::from));
        if let Some(to) = to.filter(|t| t.starts_with("http://127.0.0.1:") || t.starts_with("http://localhost:")) {
            let _ = agent.get(&to.replace("//localhost:", "//127.0.0.1:")).call();
        }
    });
    Ok(())
}

/// A name that every system takes as the name of a file.
fn tidy(name: &str) -> String {
    let mut s = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { '_' } else { c }).collect::<String>();
    s = s.trim().trim_end_matches(['.', ' ']).to_string();
    let (stem, end) = match s.len().checked_sub(4).filter(|&i| s.is_char_boundary(i) && s[i..].eq_ignore_ascii_case(".pdf")) {
        Some(i) => (&s[..i], &s[i..]),
        None => (&s[..], ".pdf"),
    };
    let mut stem = stem.to_string();
    while stem.len() > 200 {
        stem.pop();
    }
    let first = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |p: &str| first.strip_prefix(p).is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit());
    if stem.is_empty() || matches!(&first[..], "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT") {
        stem.insert(0, '_');
    }
    format!("{stem}{end}")
}
/// `name`, then `name 2` and so on.
fn numbered(name: &str, n: usize) -> String {
    match (n, name.len().checked_sub(4).filter(|&i| name.is_char_boundary(i))) {
        (0 | 1, _) | (_, None) => name.into(),
        (n, Some(i)) => format!("{} {n}{}", &name[..i], &name[i..]),
    }
}

/// An entry that cannot be understood counts as none. The person can then connect again.
fn entry<T: serde::de::DeserializeOwned>(s: &Store, name: &str) -> Result<Option<T>> {
    Ok(chest::read(s, name)?.and_then(|d| serde_json::from_str(d.show()).ok()))
}
fn packed(v: &impl Serialize) -> Result<Secret> {
    Ok(Secret::new(serde_json::to_string(v)?))
}

impl Cloud {
    /// Looks at what is remembered, and may change it. The key store is read only the first time.
    fn saved<T>(&self, f: impl FnOnce(&mut Saved) -> T) -> Result<T> {
        let mut s = self.saved.lock().unwrap();
        if s.is_none() {
            let mut all = Saved::default();
            for n in chest::names(&self.programs)? {
                all.apps.extend(entry(&self.programs, &n)?.map(|a| (n, a)));
            }
            for n in chest::names(&self.people)? {
                all.accounts.extend(entry::<Account>(&self.people, &n)?);
            }
            *s = Some(all);
        }
        let now = s.as_mut().unwrap();
        let before = now.clone();
        let v = f(now);
        if let Err(e) = self.store(&before, now) {
            *now = before;
            return Err(e);
        }
        Ok(v)
    }
    /// Brings the key store from one state to the other.
    fn store(&self, before: &Saved, now: &Saved) -> Result<()> {
        for (n, a) in now.apps.iter().filter(|(n, a)| before.apps.get(*n) != Some(a)) {
            chest::write(&self.programs, n, &packed(a)?)?;
        }
        for a in now.accounts.iter().filter(|a| !before.accounts.contains(a)) {
            chest::write(&self.people, &a.id, &packed(a)?)?;
        }
        for n in before.apps.keys().filter(|n| !now.apps.contains_key(*n)) {
            chest::clear(&self.programs, n)?;
        }
        for a in before.accounts.iter().filter(|a| now.accounts.iter().all(|b| b.id != a.id)) {
            chest::clear(&self.people, &a.id)?;
        }
        Ok(())
    }
    fn account(&self, id: &str) -> Result<Account> {
        self.saved(|s| s.accounts.iter().find(|a| a.id == id).cloned())?.context("This connection is no longer there. Connect the service again.")
    }
    fn program(&self, app: &str) -> Result<Option<Program>> {
        let own = self.saved(|s| s.apps.get(app).cloned())?;
        Ok(match own {
            Some(a) => Some(Program { client: a.client, secret: a.secret.map(Secret::new), place: if a.place.is_empty() { first_place(app).into() } else { a.place } }),
            None => built_in(app),
        })
    }

    /// The permission of an account. `bad` is one that the service has just refused.
    fn pass(&self, account: &str, job: &Arc<Job>, bad: Option<&Secret>) -> Res<Secret> {
        let _one = self.renewing.lock().unwrap();
        if let Some((s, end)) = self.passes.lock().unwrap().get(account) {
            if bad.is_none_or(|b| b.show() != s.show()) && *end > Instant::now() {
                return Ok(s.clone());
            }
        }
        let text = |e: anyhow::Error| Trouble::other(format!("{e:#}"));
        let a = self.account(account).map_err(text)?;
        let s = service(&a.service).map_err(text)?;
        let program = self.program(s.app).map_err(text)?.ok_or_else(|| Trouble::other(format!("{} needs setting up first. Open Cloud and choose Set Up.", s.name)))?;
        let refresh = a.refresh.map(Secret::new).ok_or(Trouble::SignIn)?;
        let door = s.place().door();
        match if door.browser { signin::renew(&self.net, job, door, &program, &refresh) } else { signin::by_key(&self.net, job, door, &program) } {
            Ok(t) => {
                self.keep(account, &t);
                if let Some(r) = t.refresh {
                    // If the key store fails now, the new one still works until the app is closed.
                    let _ = self.saved(|s| {
                        let a = s.accounts.iter_mut().find(|a| a.id == account);
                        a.into_iter().for_each(|a| a.refresh = Some(r.show().into()))
                    });
                }
                Ok(t.access)
            }
            Err(Trouble::SignIn) => {
                self.passes.lock().unwrap().remove(account);
                let _ = self.saved(|s| s.accounts.iter_mut().filter(|a| a.id == account).for_each(|a| a.refresh = None));
                Err(Trouble::SignIn)
            }
            Err(e) => Err(e),
        }
    }
    fn keep(&self, account: &str, t: &signin::Tokens) {
        // A little less than the service says, for the time on the way.
        let lasts = t.lasts.saturating_sub(Duration::from_secs(60)).max(t.lasts / 2);
        self.passes.lock().unwrap().insert(account.into(), (t.access.clone(), Instant::now() + lasts));
    }

    fn connect(&self, service: &'static Service, job: &Arc<Job>, extra: &[(&str, &str)]) -> Result<Value> {
        let say = |t: Trouble| anyhow!(t.say(service.name));
        let program = self.program(service.app)?.with_context(|| format!("{} needs setting up first.", service.name))?;
        let door = service.place().door();
        if door.secret && program.secret.is_none() {
            bail!("{} wants to see the secret as well. Enter it in Set Up.", service.name);
        }
        let t = if door.browser { signin::sign_in(&self.net, job, door, &program, extra, &*self.browser) } else { signin::by_key(&self.net, job, door, &program) }.map_err(say)?;
        // The account is new as long as nobody knows who it is.
        let id = format!("{}-{}", service.id, chrono::Utc::now().timestamp_micros());
        self.keep(&id, &t);
        let c = Client { cloud: self, account: &id, service, job };
        let who = match service.place().who(&c, &t) {
            Ok(w) => w,
            Err(e) => {
                self.passes.lock().unwrap().remove(&id);
                return Err(say(e));
            }
        };
        // An account with a key of its own needs nothing else to be asked again.
        let refresh = if door.browser { t.refresh.as_ref().map(|r| r.show().to_string()) } else { Some(String::new()) };
        let name = who.name.clone();
        // The same person again: the old entry stays, with its open documents.
        let used = self.saved(|s| {
            match s.accounts.iter_mut().find(|a| a.service == service.id && a.person == who.id) {
                Some(a) => {
                    (a.refresh, a.name) = (refresh.clone(), who.name);
                    a.id.clone()
                }
                None => {
                    s.accounts.push(Account { id: id.clone(), service: service.id.into(), person: who.id, name: who.name, refresh: refresh.clone() });
                    id.clone()
                }
            }
        });
        let mut passes = self.passes.lock().unwrap();
        let pass = passes.remove(&id);
        let used = used?;
        if let Some(p) = pass {
            passes.insert(used.clone(), p);
        }
        Ok(json!({ "account": used, "name": name, "chosen": google::chosen(&t) }))
    }
    fn disconnect(&self, id: &str) -> Result<Value> {
        let a = self.account(id)?;
        let s = service(&a.service)?;
        let job = Arc::default();
        // The entry goes in any case, also if the service cannot be reached.
        let told = a.refresh.is_some() && s.place().revoke(&Client { cloud: self, account: id, service: s, job: &job }).is_ok();
        self.saved(|s| s.accounts.retain(|a| a.id != id))?;
        self.passes.lock().unwrap().remove(id);
        Ok(json!({ "told": told }))
    }

    fn state(&self) -> Result<Value> {
        let saved = self.saved(|s| s.clone())?;
        Ok(json!({
            "services": SERVICES.iter().map(|s| {
                let own = saved.apps.get(s.app);
                json!({ "id": s.id, "name": s.name, "app": s.app, "ready": own.is_some() || built_in(s.app).is_some(), "client": own.map(|a| &a.client), "secret": own.is_some_and(|a| a.secret.is_some()), "built": built_in(s.app).is_some(),
                    "signs": matches!(s.kind, Kind::Desk(_)), "message": s.desk().is_ok_and(|d| d.message()), "places": s.places, "place": own.map(|a| &a.place) })
            }).collect::<Vec<_>>(),
            "accounts": saved.accounts.iter().map(|a| json!({ "id": a.id, "service": a.service, "name": a.name, "asleep": a.refresh.is_none() && !self.passes.lock().unwrap().contains_key(&a.id) })).collect::<Vec<_>>(),
        }))
    }
    fn set_up(&self, app: &str, client: &str, secret: Option<&str>, place: Option<&str>) -> Result<Value> {
        let client = client.trim();
        if !SERVICES.iter().any(|s| s.app == app) {
            bail!("There is no such service.");
        }
        if client.len() > 300 || client.chars().any(|c| c.is_whitespace() || c.is_control()) {
            bail!("This is not a client ID. Copy it from the page of the service, without spaces.");
        }
        let place = place.filter(|p| !p.is_empty()).unwrap_or(first_place(app)).to_string();
        if !place.is_empty() && !places(app).iter().any(|p| p.0 == place) {
            bail!("There is no such region.");
        }
        self.saved(|s| {
            let old = s.apps.remove(app).and_then(|a| a.secret);
            if !client.is_empty() {
                // An empty field for the secret means that the old one stays.
                let secret = secret.map(str::trim).filter(|s| !s.is_empty()).map(String::from).or(old);
                s.apps.insert(app.into(), App { client: client.into(), secret, place });
            }
        })?;
        Ok(Value::Null)
    }

    /// The fetched file with this number, for the editor to open.
    pub fn take(&self, ticket: u32) -> Result<(Vec<u8>, String)> {
        let w = self.waiting.lock().unwrap();
        let f = w.get(&ticket).context("This file is no longer there. Open it from the cloud again.")?;
        Ok((f.data.clone(), tidy(&f.name)))
    }
    /// It was opened as this document.
    pub fn opened(&self, ticket: u32, doc: u32) -> Value {
        let Some(link) = self.waiting.lock().unwrap().remove(&ticket).and_then(|f| f.link) else { return Value::Null };
        let v = self.about(&link);
        self.links.lock().unwrap().insert(doc, link);
        v
    }
    pub fn closed(&self, doc: u32) {
        self.links.lock().unwrap().remove(&doc);
    }
    /// What the window shows of the place that a document came from.
    fn about(&self, l: &Link) -> Value {
        let a = self.account(&l.account).ok();
        let s = a.as_ref().and_then(|a| service(&a.service).ok());
        json!({ "account": l.account, "person": a.as_ref().map(|a| &a.name), "service": s.map(|s| s.id), "where": s.map(|s| s.name), "id": l.item.id, "name": l.item.name, "folder": l.item.parent })
    }

    /// Runs one command. The editor is only asked for the document itself.
    pub fn command(&self, worker: &Worker, cmd: &str, a: &Value) -> Result<Reply> {
        let text = |k: &str| arg::<String>(a, k);
        let maybe = |k: &str| arg::<Option<String>>(a, k);
        let v = match cmd {
            "cloud_state" => self.state()?,
            "cloud_setup" => self.set_up(&text("app")?, &text("client")?, maybe("secret")?.as_deref(), maybe("place")?.as_deref())?,
            "cloud_disconnect" => self.disconnect(&text("account")?)?,
            "cloud_progress" => match self.jobs.lock().unwrap().get(&text("job")?) {
                Some(j) => json!({ "done": j.done.load(SeqCst), "total": j.total.load(SeqCst), "say": j.told() }),
                None => Value::Null,
            },
            "cloud_stop" => {
                if let Some(j) = self.jobs.lock().unwrap().get(&text("job")?) {
                    j.stop();
                }
                Value::Null
            }
            "cloud_forget" => {
                self.waiting.lock().unwrap().remove(&arg(a, "ticket")?);
                Value::Null
            }
            _ => {
                // These can be watched and stopped under a name that the window gives them.
                let (name, job) = (text("job")?, Arc::<Job>::default());
                self.jobs.lock().unwrap().insert(name.clone(), job.clone());
                let r = self.watched(worker, cmd, a, &job);
                self.jobs.lock().unwrap().remove(&name);
                r?
            }
        };
        Ok(Reply::Json(v))
    }

    fn watched(&self, worker: &Worker, cmd: &str, a: &Value, job: &Arc<Job>) -> Result<Value> {
        let text = |k: &str| arg::<String>(a, k);
        let maybe = |k: &str| arg::<Option<String>>(a, k);
        if cmd == "cloud_connect" {
            let s = service(&text("service")?)?;
            // Google shows its page for choosing files as a part of signing in.
            let choose = s.id == "google" && arg::<Option<bool>>(a, "choose")? == Some(true);
            return self.connect(s, job, if choose { google::CHOOSE } else { &[] });
        }
        let doc = || arg::<u32>(a, "doc");
        let link = || self.links.lock().unwrap().get(&doc()?).cloned().context("This document does not come from the cloud.");
        let account = if cmd == "cloud_save" { link()?.account } else { text("account")? };
        let s = service(&self.account(&account)?.service)?;
        let c = Client { cloud: self, account: &account, service: s, job };
        let say = |t: Trouble| anyhow!(t.say(s.name));
        Ok(match cmd {
            "cloud_list" => json!(s.drive()?.list(&c, maybe("folder")?.as_deref(), maybe("next")?.as_deref()).map_err(say)?),
            "cloud_search" => json!(s.drive()?.search(&c, maybe("folder")?.as_deref(), &text("text")?, maybe("next")?.as_deref()).map_err(say)?),
            "cloud_check" => {
                if s.id != "sharepoint" {
                    bail!("Only SharePoint can check files out.");
                }
                json!(graph::check(&c, &text("id")?, &text("way")?, &text("comment")?).map_err(say)?)
            }
            "cloud_fetch" => {
                job.tell("Opening…");
                let item = s.drive()?.look(&c, &text("id")?).map_err(say)?;
                job.total.store(item.size.unwrap_or(0), SeqCst);
                let data = s.drive()?.fetch(&c, &item).map_err(say)?;
                self.lay_ready(Fetched { data, name: item.name.clone(), link: Some(Link { account: account.clone(), item }) })
            }
            "cloud_save" => {
                let doc = doc()?;
                let mut link = link()?;
                let (rev, data) = document(worker, doc)?;
                job.tell("Saving…");
                job.total.store(data.len() as u64, SeqCst);
                let over = maybe("over")?.unwrap_or(link.item.version.clone());
                match s.drive()?.replace(&c, &link.item.id, &over, &Arc::new(data)) {
                    Ok((item, between)) => {
                        // The folder is known from the time it was opened, and the answer may lack it.
                        link.item = Item { parent: item.parent.clone().or(link.item.parent), ..item };
                        let v = self.about(&link);
                        stored(worker, doc, rev, &link.item.name)?;
                        self.links.lock().unwrap().insert(doc, link);
                        json!({ "rev": rev, "cloud": v, "between": between })
                    }
                    Err(Trouble::Changed { by, when, version }) => json!({ "changed": { "by": by, "when": when, "version": version } }),
                    Err(e) => return Err(say(e)),
                }
            }
            "cloud_copy" => {
                let doc = doc()?;
                let (rev, data) = document(worker, doc)?;
                job.tell("Saving a copy…");
                job.total.store(data.len() as u64, SeqCst);
                let (folder, name, data) = (text("folder")?, tidy(&text("name")?), Arc::new(data));
                match self.new_file(s.drive()?, &c, &folder, &name, &data, arg::<Option<bool>>(a, "free")? == Some(true)) {
                    Err(Trouble::Taken) => json!({ "taken": name }),
                    Err(e) => return Err(say(e)),
                    // The document lives there from now on, if it is to.
                    Ok(item) if arg::<Option<bool>>(a, "adopt")? == Some(true) => {
                        let link = Link { account: account.clone(), item: Item { parent: Some(folder), ..item } };
                        let v = self.about(&link);
                        stored(worker, doc, rev, &link.item.name)?;
                        self.links.lock().unwrap().insert(doc, link);
                        json!({ "rev": rev, "cloud": v })
                    }
                    Ok(item) => json!({ "name": item.name }),
                }
            }
            // Puts a version of somebody else, that came in between, next to the file.
            "cloud_keep" => {
                let data = Arc::new(s.drive()?.fetch_version(&c, &text("id")?, &text("version")?).map_err(say)?);
                json!({ "name": self.new_file(s.drive()?, &c, &text("folder")?, &tidy(&text("name")?), &data, true).map_err(say)?.name })
            }
            "cloud_sign_send" => {
                let (_, data) = document(worker, doc()?)?;
                if locked(&data) {
                    bail!("The signing services cannot open a PDF that is protected. Take the protection off a copy first.");
                }
                job.total.store(data.len() as u64 * 4 / 3, SeqCst);
                let name = tidy(&text("name")?);
                json!(signing::send(s.desk()?, &c, arg(a, "letter")?, &name, &Arc::new(data)).map_err(say)?)
            }
            "cloud_sign_list" => {
                let (items, next) = s.desk()?.list(&c, maybe("next")?.as_deref()).map_err(say)?;
                json!({ "items": items, "next": next })
            }
            "cloud_sign_fetch" => {
                job.tell("Fetching…");
                let data = s.desk()?.fetch(&c, &text("id")?).map_err(say)?;
                self.lay_ready(Fetched { data, name: tidy(&format!("{} (signed).pdf", text("subject")?)), link: None })
            }
            "cloud_sign_cancel" => {
                s.desk()?.cancel(&c, &text("id")?, &text("why")?).map_err(say)?;
                Value::Null
            }
            _ => bail!("unknown command: {cmd}"),
        })
    }
    /// Keeps a file until the editor opens it, and tells the window under which number.
    fn lay_ready(&self, f: Fetched) -> Value {
        let mut w = self.waiting.lock().unwrap();
        let ticket = w.keys().max().map_or(1, |k| k + 1);
        let v = json!({ "ticket": ticket, "name": f.name });
        w.insert(ticket, f);
        v
    }
    /// Makes a new file. With `free` it gets a number if the name is taken.
    fn new_file(&self, d: &dyn Drive, c: &Client, folder: &str, name: &str, data: &Arc<Vec<u8>>, free: bool) -> Res<Item> {
        for n in 1..if free { 50 } else { 2 } {
            c.job.done.store(0, SeqCst);
            match d.create(c, folder, &numbered(name, n), data) {
                Err(Trouble::Taken) => {}
                r => return r,
            }
        }
        Err(Trouble::Taken)
    }
}

/// Whether a file is encrypted. The entry stands in plain text even then.
fn locked(data: &[u8]) -> bool {
    data.windows(9).enumerate().any(|(i, w)| w == b"/Encrypt " && data.get(i + 9).is_some_and(u8::is_ascii_digit))
}

/// Asks the engine thread and waits.
fn engine(worker: &Worker, cmd: &str, a: Value) -> Result<Reply> {
    let (tx, rx) = std::sync::mpsc::channel();
    worker.send(cmd.into(), a, move |r| drop(tx.send(r)));
    rx.recv().context("The editor is closing.")?.map_err(|e| anyhow!(e))
}
/// The document as it is now, with the number of this state.
fn document(worker: &Worker, doc: u32) -> Result<(u64, Vec<u8>)> {
    let Reply::Bytes(mut b) = engine(worker, "document_bytes", json!({ "doc": doc }))? else { bail!("no document") };
    let rev = b.split_off(b.len() - 8);
    Ok((u64::from_le_bytes(rev.try_into().unwrap()), b))
}
/// Tells the document that this state of it lies safely somewhere else.
fn stored(worker: &Worker, doc: u32, rev: u64, name: &str) -> Result<()> {
    engine(worker, "document_stored", json!({ "doc": doc, "rev": rev, "name": tidy(name) })).map(drop)
}
