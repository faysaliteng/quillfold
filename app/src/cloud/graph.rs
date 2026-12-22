//! OneDrive, OneDrive for Business and SharePoint, through Microsoft Graph.
//! https://learn.microsoft.com/en-us/graph/api/resources/onedrive
use super::drive::{Between, Client, Drive, Item, Listing, Person};
use super::net::{enc, plain, Answer, Ask, Res, Trouble};
use super::signin::{Back, Door, Tokens};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use serde_json::{json, Value};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::time::Duration;

const API: &str = "https://graph.microsoft.com/v1.0";
const HOSTS: &[&str] = &["graph.microsoft.com"];
const FIELDS: &str = "id,name,size,file,folder,package,parentReference,lastModifiedDateTime,lastModifiedBy,cTag,publication,remoteItem";
/// Pieces have to be a multiple of 320 KiB.
const PIECE: usize = 16 * 320 * 1024;

const fn door(scope: &'static str) -> Door {
    Door {
        authorize: "https://login.microsoftonline.com/common/oauth2/v2.0/authorize",
        token: "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        // Microsoft ignores the port of this address.
        back: Back::Any { host: "localhost", path: "" },
        scope,
        extra: &[("prompt", "select_account"), ("response_mode", "query")],
        pkce: true,
    }
}
static ONEDRIVE: Door = door("openid profile offline_access Files.ReadWrite");
static SHAREPOINT: Door = door("openid profile offline_access Files.ReadWrite.All Sites.Read.All");

pub struct OneDrive;
pub struct SharePoint;

/// Files and folders are named by their drive and their own id.
fn ids(id: &str) -> Res<(&str, &str)> {
    id.split_once('|').filter(|(d, i)| !d.is_empty() && !i.is_empty()).ok_or(Trouble::Gone)
}
fn at(id: &str) -> Res<String> {
    let (drive, item) = ids(id)?;
    Ok(format!("{API}/drives/{}/items/{}", enc(drive), enc(item)))
}
fn wrong(a: &Answer) -> Trouble {
    let v = a.json();
    let codes = [&v["error"]["code"], &v["error"]["innerError"]["code"], &v["error"]["innererror"]["code"]].map(|c| c.as_str().unwrap_or_default().to_ascii_lowercase());
    let is = |c: &str| codes.iter().any(|x| x == c);
    if is("namealreadyexists") {
        return Trouble::Taken;
    }
    if is("quotalimitreached") || is("insufficientstorage") {
        return Trouble::Full;
    }
    if is("resourcelocked") || is("lockmismatch") || is("resourcecheckedout") {
        return Trouble::Locked(String::new());
    }
    let words = v["error"]["message"].as_str().unwrap_or_default().to_ascii_lowercase();
    if a.status == 400 && (is("invalidname") || words.contains("name contains") || words.contains("name is not valid") || words.contains("name provided")) {
        return Trouble::BadName;
    }
    plain(a)
}
fn good(a: Answer) -> Res<Value> {
    if a.ok() { Ok(a.json()) } else { Err(wrong(&a)) }
}
fn item(v: &Value) -> Item {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    // Something that others have shared lies in another drive.
    let real = if v["remoteItem"].is_object() { &v["remoteItem"] } else { v };
    let drive = s(&real["parentReference"]["driveId"]);
    let by = |v: &Value| ["user", "application"].iter().find_map(|k| v[k]["displayName"].as_str().or(v[k]["email"].as_str())).map(String::from);
    Item {
        id: format!("{drive}|{}", s(&real["id"])),
        name: s(&v["name"]),
        folder: real["folder"].is_object(),
        size: real["size"].as_u64(),
        changed: real["lastModifiedDateTime"].as_str().map(Into::into),
        by: by(&real["lastModifiedBy"]),
        version: s(&real["cTag"]),
        locked: (v["publication"]["level"] == "checkout").then(|| by(&v["publication"]["checkedOutBy"]).unwrap_or_default()),
        parent: real["parentReference"]["id"].as_str().map(|p| format!("{drive}|{p}")),
    }
}
fn page(v: &Value, here: Option<String>) -> Listing {
    let mut l = Listing { next: v["@odata.nextLink"].as_str().map(Into::into), here, ..Default::default() };
    for i in v["value"].as_array().into_iter().flatten().filter(|i| !i["package"].is_object()) {
        l.add(item(i));
    }
    l
}
fn get(c: &Client, url: &str) -> Res<Value> {
    good(c.ask(|| Ask::get(url))?)
}
/// What is in a folder of a drive.
fn folder(c: &Client, id: &str) -> Res<Listing> {
    Ok(page(&get(c, &format!("{}/children?$top=200&$orderby=name&$select={FIELDS}", at(id)?))?, Some(id.into())))
}
/// The first folder of a drive.
fn root(c: &Client, drive: &str) -> Res<Listing> {
    let v = get(c, &format!("{API}/drives/{}/root?$select=id", enc(drive)))?;
    folder(c, &format!("{drive}|{}", v["id"].as_str().ok_or(Trouble::Gone)?))
}
fn find(c: &Client, drive: &str, text: &str) -> Res<Listing> {
    let mut l = page(&get(c, &format!("{API}/drives/{}/root/search(q='{}')?$top=100&$select={FIELDS}", enc(drive), enc(&text.replace('\'', "''"))))?, None);
    // What was found may not say its drive.
    for i in &mut l.items {
        for id in [Some(&mut i.id), i.parent.as_mut()].into_iter().flatten().filter(|id| id.starts_with('|')) {
            id.insert_str(0, drive);
        }
    }
    Ok(l)
}
fn person(t: &Tokens) -> Res<Person> {
    let s = |k: &str| t.person[k].as_str().filter(|s| !s.is_empty());
    let id = s("oid").or(s("sub")).ok_or_else(|| Trouble::other("Microsoft did not say who signed in, so nothing was connected."))?;
    Ok(Person { id: format!("{} {id}", s("tid").unwrap_or_default()), name: s("preferred_username").or(s("email")).or(s("name")).unwrap_or("Microsoft account").into() })
}
/// Whether the rights that are needed were given.
fn allowed(t: &Tokens, right: &str) -> Res<()> {
    // Microsoft may leave the list out or write full addresses in it.
    match &t.scope {
        Some(s) if !s.split_whitespace().any(|x| x.rsplit('/').next().is_some_and(|x| x.eq_ignore_ascii_case(right))) => Err(Trouble::other("Microsoft did not give Quillfold the right to use your files, so nothing was connected.")),
        _ => Ok(()),
    }
}

/// Sends a file in pieces, and goes on where the connection broke off. `known` is the file that it replaces, and its version.
fn send(c: &Client, session: &str, known: Option<(&str, &str)>, data: &Arc<Vec<u8>>) -> Res<Item> {
    for round in 0..3 {
        c.job.done.store(0, SeqCst);
        let body = match known {
            Some(_) => json!({}),
            None => json!({ "item": { "@microsoft.graph.conflictBehavior": "fail" } }),
        };
        let a = c.ask(|| {
            let a = Ask::post(session).json(&body).again();
            match known {
                Some((_, version)) => a.head("If-Match", version),
                None => a,
            }
        })?;
        if a.status == 412 {
            return Err(changed(c, known.map_or("", |k| k.0))?);
        }
        let v = good(a)?;
        let url = v["uploadUrl"].as_str().ok_or_else(|| Trouble::other("Microsoft gave no place to send the file to."))?.to_string();
        match pieces(c, &url, known, data) {
            Ok(Some(i)) => return Ok(i),
            // The place is gone. If that is because the file arrived, it is there now.
            Ok(None) => {
                if let Some((id, version)) = known {
                    let now = look(c, id)?;
                    if now.0.version != version {
                        return if now.1 == hash(data) { Ok(now.0) } else { Err(them(now.0)) };
                    }
                } else if round > 0 {
                    return Err(lost());
                }
            }
            Err(e) => {
                // Nothing is left lying about there. This may fail as well, and then it ends by itself after some days.
                let calm = Arc::default();
                let _ = c.net().ask(Ask::delete(&url), &calm);
                return Err(e);
            }
        }
    }
    Err(lost())
}
fn lost() -> Trouble {
    Trouble::other("The connection broke at the very end, so it is not known whether the file arrived. Look at it in the cloud before you save again.")
}
/// None if the service does not know the place any more.
fn pieces(c: &Client, url: &str, known: Option<(&str, &str)>, data: &Arc<Vec<u8>>) -> Res<Option<Item>> {
    let (mut from, mut vain) = (0, 0);
    loop {
        let to = (from + PIECE).min(data.len());
        let last = to == data.len();
        c.job.done.store(from as u64, SeqCst);
        if last {
            // Somebody may have saved while the pieces were on their way.
            if let Some((id, version)) = known {
                let now = look(c, id)?.0;
                if now.version != version {
                    return Err(them(now));
                }
            }
            c.job.check()?;
        }
        // The address itself is the permission here. The one of the person is not sent.
        let ask = Ask::put(url).head("Content-Range", format!("bytes {from}-{}/{}", to - 1, data.len())).pieces(vec![(data.clone(), from..to)]).counts();
        let r = c.net().ask(if last { ask.commits() } else { ask }, c.job);
        let next = match r {
            Ok(a) if matches!(a.status, 200 | 201) => return Ok(Some(item(&a.json()))),
            Ok(a) if a.status == 202 => expected(&a),
            Ok(a) if a.status == 404 => return Ok(None),
            Ok(a) if a.status == 412 => return Err(changed(c, known.map_or("", |k| k.0))?),
            Ok(a) if a.status == 409 && known.is_none() => return Err(Trouble::Taken),
            Ok(a) if a.status == 416 || a.status >= 500 && a.status != 507 => None,
            Ok(a) => return Err(wrong(&a)),
            Err(Trouble::Offline) => None,
            Err(e) => return Err(e),
        };
        from = match next {
            Some(n) if n > from => {
                vain = 0;
                n
            }
            _ => {
                // It broke. The service says how much has arrived.
                vain += 1;
                if vain > 4 {
                    return Err(Trouble::Offline);
                }
                c.job.sleep(Duration::from_millis(if cfg!(test) { 5 } else { 1000 } * vain))?;
                match c.net().ask(Ask::get(url), c.job) {
                    Ok(a) if a.ok() => expected(&a).unwrap_or(from),
                    Ok(a) if a.status == 404 => return Ok(None),
                    Ok(a) => return Err(wrong(&a)),
                    Err(Trouble::Offline) => from,
                    Err(e) => return Err(e),
                }
            }
        };
        if from >= data.len() {
            return Ok(None);
        }
    }
}
fn expected(a: &Answer) -> Option<usize> {
    a.json()["nextExpectedRanges"][0].as_str()?.split('-').next()?.parse().ok()
}
/// The file as it is now, with the checksum of its content.
fn look(c: &Client, id: &str) -> Res<(Item, String)> {
    let v = get(c, &format!("{}?$select={FIELDS}", at(id)?))?;
    Ok((item(&v), v["file"]["hashes"]["quickXorHash"].as_str().unwrap_or_default().into()))
}
fn them(i: Item) -> Trouble {
    Trouble::Changed { by: i.by.unwrap_or_default(), when: i.changed.unwrap_or_default(), version: i.version }
}
fn changed(c: &Client, id: &str) -> Res<Trouble> {
    Ok(them(look(c, id)?.0))
}

/// The checksum that Microsoft keeps for every file.
/// https://learn.microsoft.com/en-us/onedrive/developer/code-snippets/quickxorhash
pub fn hash(data: &[u8]) -> String {
    let mut out = [0u8; 20];
    for (i, b) in data.iter().enumerate() {
        // Every byte is put 11 bits further on, round and round in 160 bits.
        let bit = i * 11 % 160;
        let two = (*b as u16) << (bit % 8);
        out[bit / 8] ^= two as u8;
        out[(bit / 8 + 1) % 20] ^= (two >> 8) as u8;
    }
    for (o, l) in out[12..].iter_mut().zip((data.len() as u64).to_le_bytes()) {
        *o ^= l;
    }
    BASE64_STANDARD.encode(out)
}

fn fetch(c: &Client, i: &Item) -> Res<Vec<u8>> {
    let url = format!("{}/content", at(&i.id)?);
    for _ in 0..3 {
        let before = look(c, &i.id)?;
        let b = c.file(|| Ask::get(&url))?;
        // Saved by somebody else in the middle of it, it may be put together from two versions.
        if before.0.version == look(c, &i.id)?.0.version && before.0.version == i.version && before.0.size.is_none_or(|n| n == b.len() as u64 || before.1 == hash(&b)) {
            return Ok(b);
        }
        if before.0.version != i.version {
            return Err(them(before.0));
        }
    }
    Err(Trouble::Offline)
}

macro_rules! same {
    () => {
        fn hosts(&self) -> &'static [&'static str] {
            HOSTS
        }
        fn look(&self, c: &Client, id: &str) -> Res<Item> {
            Ok(look(c, id)?.0)
        }
        fn fetch(&self, c: &Client, i: &Item) -> Res<Vec<u8>> {
            fetch(c, i)
        }
        fn replace(&self, c: &Client, id: &str, version: &str, data: &Arc<Vec<u8>>) -> Res<(Item, Option<Between>)> {
            Ok((send(c, &format!("{}/createUploadSession", at(id)?), Some((id, version)), data)?, None))
        }
        fn create(&self, c: &Client, folder: &str, name: &str, data: &Arc<Vec<u8>>) -> Res<Item> {
            send(c, &format!("{}:/{}:/createUploadSession", at(folder)?, enc(name)), None, data)
        }
    };
}

impl Drive for OneDrive {
    fn door(&self) -> &Door {
        &ONEDRIVE
    }
    fn who(&self, _: &Client, t: &Tokens) -> Res<Person> {
        allowed(t, "Files.ReadWrite")?;
        person(t)
    }
    fn list(&self, c: &Client, id: Option<&str>, next: Option<&str>) -> Res<Listing> {
        match (id, next) {
            (_, Some(n)) => Ok(page(&get(c, n)?, id.map(Into::into))),
            (Some(id), _) => folder(c, id),
            _ => root(c, &own(c)?),
        }
    }
    fn search(&self, c: &Client, _: Option<&str>, text: &str, next: Option<&str>) -> Res<Listing> {
        match next {
            Some(n) => Ok(page(&get(c, n)?, None)),
            None => find(c, &own(c)?, text),
        }
    }
    same!();
}
/// The drive of the person.
fn own(c: &Client) -> Res<String> {
    match get(c, &format!("{API}/me/drive?$select=id")) {
        Err(Trouble::Gone) => Err(Trouble::other("This account has no OneDrive.")),
        v => Ok(v?["id"].as_str().ok_or(Trouble::Gone)?.into()),
    }
}

/// Folders above the files: `site:` and the id of a site, and `drive:` and that of one of its libraries.
impl Drive for SharePoint {
    fn door(&self) -> &Door {
        &SHAREPOINT
    }
    fn who(&self, _: &Client, t: &Tokens) -> Res<Person> {
        allowed(t, "Files.ReadWrite.All")?;
        person(t)
    }
    fn list(&self, c: &Client, id: Option<&str>, next: Option<&str>) -> Res<Listing> {
        let kind = |i: Option<&str>| i.and_then(|i| i.split_once(':')).map(|(k, i)| (k.to_string(), i.to_string()));
        let v = |url: String| get(c, next.unwrap_or(&url));
        match kind(id) {
            None if id.is_none() => Ok(sites(&v(format!("{API}/me/followedSites?$select=id,displayName,name"))?)),
            Some((k, site)) if k == "site" => Ok(rows(&v(format!("{API}/sites/{}/drives?$select=id,name", enc(&site)))?, "drive:")),
            Some((k, drive)) if k == "drive" && next.is_none() => root(c, &drive),
            _ => match (id, next) {
                (id, Some(n)) => Ok(page(&get(c, n)?, id.map(Into::into))),
                (Some(id), _) => folder(c, id),
                _ => Err(Trouble::Gone),
            },
        }
    }
    /// Looks for files inside a library, and for sites everywhere else.
    fn search(&self, c: &Client, id: Option<&str>, text: &str, next: Option<&str>) -> Res<Listing> {
        let drive = id.and_then(|i| i.strip_prefix("drive:").or(ids(i).ok().map(|i| i.0)));
        match (next, drive) {
            (Some(n), Some(_)) => Ok(page(&get(c, n)?, None)),
            (Some(n), None) => Ok(sites(&get(c, n)?)),
            (None, Some(d)) => find(c, d, text),
            (None, None) => Ok(sites(&get(c, &format!("{API}/sites?search={}", enc(text)))?)),
        }
    }
    same!();
}
fn rows(v: &Value, kind: &str) -> Listing {
    let items = v["value"].as_array().into_iter().flatten().filter_map(|i| Some(Item { id: format!("{kind}{}", i["id"].as_str()?), name: i["displayName"].as_str().or(i["name"].as_str())?.into(), folder: true, ..Default::default() })).collect();
    Listing { items, next: v["@odata.nextLink"].as_str().map(Into::into), ..Default::default() }
}
fn sites(v: &Value) -> Listing {
    rows(v, "site:")
}

/// Takes a file of SharePoint out, so that nobody else can change it, or gives it back.
pub fn check(c: &Client, id: &str, way: &str, comment: &str) -> Res<Item> {
    let url = match way {
        "out" => format!("{}/checkout", at(id)?),
        "in" => format!("{}/checkin", at(id)?),
        _ => format!("{}/discardCheckout", at(id)?),
    };
    let a = c.ask(|| if way == "in" { Ask::post(&url).json(&json!({ "comment": comment })) } else { Ask::post(&url) })?;
    if !a.ok() {
        return Err(wrong(&a));
    }
    Ok(look(c, id)?.0)
}
