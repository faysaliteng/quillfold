//! Box. https://developer.box.com/reference
//! Box gives every program a secret and has no PKCE, so that each firm or person uses a registration of its own.
use super::drive::{Between, Client, Drive, Item, Listing, Person, Place};
use super::net::{enc, piece, plain, Answer, Ask, Res, Trouble};
use super::signin::{Back, Door, Tokens};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::time::Duration;

const API: &str = "https://api.box.com/2.0";
const UPLOAD: &str = "https://upload.box.com/api/2.0";
const FIELDS: &str = "id,type,name,size,etag,sha1,modified_at,modified_by,parent,lock,extension,trashed_at";
/// From this size on, Box takes a file in pieces.
const LARGE: usize = 20 << 20;
const PAGE: usize = 200;

static DOOR: Door = Door {
    authorize: "https://account.box.com/api/oauth2/authorize",
    token: "https://api.box.com/oauth2/token",
    // Box ignores the port of an address on this computer.
    back: Back::Any { host: "127.0.0.1", path: "/box" },
    scope: "",
    extra: &[],
    pkce: None,
    secret: true,
    browser: true,
};

pub struct BoxCom;

fn wrong(a: &Answer) -> Trouble {
    let v = a.json();
    let code = v["code"].as_str().unwrap_or_default();
    match code {
        "item_name_in_use" => Trouble::Taken,
        "storage_limit_exceeded" | "file_size_limit_exceeded" => Trouble::Full,
        "item_name_invalid" | "item_name_too_long" => Trouble::BadName,
        "access_denied_item_locked" => Trouble::Locked(String::new()),
        "access_denied_insufficient_permissions" | "insufficient_scope" => Trouble::Denied,
        "operation_blocked_temporary" => Trouble::Busy(0),
        _ if a.status == 412 => nobody(),
        _ => plain(a),
    }
}
/// Another version is there. Who saved it is looked up afterwards.
fn nobody() -> Trouble {
    Trouble::Changed { by: String::new(), when: String::new(), version: String::new() }
}
fn good(a: Answer) -> Res<Value> {
    if a.ok() { Ok(a.json()) } else { Err(wrong(&a)) }
}
fn get(c: &Client, url: &str) -> Res<Value> {
    good(c.ask(|| Ask::get(url))?)
}
fn item(v: &Value) -> Item {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    Item {
        id: s(&v["id"]),
        name: s(&v["name"]),
        folder: v["type"] == "folder",
        size: v["size"].as_u64(),
        changed: v["modified_at"].as_str().map(Into::into),
        by: v["modified_by"]["name"].as_str().map(Into::into),
        version: s(&v["etag"]),
        locked: v["lock"].is_object().then(|| s(&v["lock"]["created_by"]["name"])),
        parent: v["parent"]["id"].as_str().map(Into::into),
    }
}
/// A page of a list. Box counts from the start and says how many there are in all.
fn page(c: &Client, url: &str, next: Option<&str>) -> Res<Listing> {
    let at = next.and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
    let v = get(c, &format!("{url}&limit={PAGE}&offset={at}&fields={}", enc(FIELDS)))?;
    let mut l = Listing::default();
    v["entries"].as_array().into_iter().flatten().filter(|e| e["type"] == "file" || e["type"] == "folder").for_each(|e| l.add(item(e)));
    let more = at + PAGE;
    l.next = v["total_count"].as_u64().is_some_and(|n| n as usize > more).then(|| more.to_string());
    Ok(l)
}
/// The file as it is now, with the checksum of its content.
fn look(c: &Client, id: &str) -> Res<(Item, String)> {
    let v = get(c, &format!("{API}/files/{}?fields={}", enc(id), enc(FIELDS)))?;
    if v["trashed_at"].is_string() {
        return Err(Trouble::Gone);
    }
    Ok((item(&v), v["sha1"].as_str().unwrap_or_default().into()))
}
fn them(i: Item) -> Trouble {
    Trouble::Changed { by: i.by.unwrap_or_default(), when: i.changed.unwrap_or_default(), version: i.version }
}
fn hex(data: &[u8]) -> String {
    Sha1::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}
/// The checksum as Box wants it in a header.
fn digest(data: &[u8]) -> String {
    format!("sha={}", BASE64_STANDARD.encode(Sha1::digest(data)))
}
/// The answer to a sent file: a list with the one entry.
fn first(v: &Value) -> Item {
    item(&v["entries"][0])
}

/// What a file is sent for: a new version of a file with this id and version, or a new file in this folder with this name.
#[derive(Clone, Copy)]
enum For<'a> {
    Version(&'a str, &'a str),
    New(&'a str, &'a str),
}
/// None if the connection broke, so that it is not known whether the file has arrived.
fn send(c: &Client, what: For, data: &Arc<Vec<u8>>) -> Res<Option<Item>> {
    c.job.done.store(0, SeqCst);
    if data.len() < LARGE { small(c, what, data) } else { large(c, what, data) }
}
fn small(c: &Client, what: For, data: &Arc<Vec<u8>>) -> Res<Option<Item>> {
    let (url, about) = match what {
        For::Version(id, _) => (format!("{UPLOAD}/files/{}/content?fields={}", enc(id), enc(FIELDS)), json!({})),
        For::New(folder, name) => (format!("{UPLOAD}/files/content?fields={}", enc(FIELDS)), json!({ "name": name, "parent": { "id": folder } })),
    };
    let mut line = [0u8; 16];
    getrandom::fill(&mut line).map_err(|_| Trouble::other("This computer gave no random numbers."))?;
    let line = format!("quillfold-{}", line.iter().map(|b| format!("{b:02x}")).collect::<String>());
    // Box wants the description in front of the file.
    let start = format!("--{line}\r\nContent-Disposition: form-data; name=\"attributes\"\r\n\r\n{about}\r\n--{line}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"file.pdf\"\r\nContent-Type: application/pdf\r\n\r\n");
    let end = format!("\r\n--{line}--\r\n");
    c.job.check()?;
    let a = c.ask(|| {
        let a = Ask::post(&url)
            .head("Content-Type", format!("multipart/form-data; boundary={line}"))
            .head("Content-MD5", hex(data))
            .pieces(vec![piece(start.clone().into_bytes()), (data.clone(), 0..data.len()), piece(end.clone().into_bytes())])
            .counts()
            .commits();
        match what {
            For::Version(_, version) => a.head("If-Match", version),
            For::New(..) => a,
        }
    });
    match a {
        Err(Trouble::Offline) => Ok(None),
        Ok(a) if a.status >= 500 => Ok(None),
        a => good(a?).map(|v| Some(first(&v))),
    }
}
fn large(c: &Client, what: For, data: &Arc<Vec<u8>>) -> Res<Option<Item>> {
    let session = match what {
        For::Version(id, _) => c.ask(|| Ask::post(format!("{UPLOAD}/files/{}/upload_sessions", enc(id))).json(&json!({ "file_size": data.len() })).again())?,
        For::New(folder, name) => c.ask(|| Ask::post(format!("{UPLOAD}/files/upload_sessions")).json(&json!({ "folder_id": folder, "file_size": data.len(), "file_name": name })).again())?,
    };
    let s = good(session)?;
    // Box says where the pieces go. The permission is sent there only if it is a host of Box.
    let place = |k: &str| s["session_endpoints"][k].as_str().map(String::from).ok_or_else(|| Trouble::other("Box gave no place to send the file to."));
    let (url, commit, end) = (place("upload_part")?, place("commit")?, place("abort")?);
    let size = s["part_size"].as_u64().filter(|n| *n > 0).unwrap_or(8 << 20) as usize;
    let r = parts(c, &url, &commit, size, what, data);
    if r.is_err() {
        // Nothing is left lying about there. Otherwise it would end by itself after some days.
        let calm = Arc::default();
        let _ = Client { cloud: c.cloud, account: c.account, service: c.service, job: &calm }.ask(|| Ask::delete(&end));
    }
    r
}
fn parts(c: &Client, url: &str, commit: &str, size: usize, what: For, data: &Arc<Vec<u8>>) -> Res<Option<Item>> {
    let mut all = vec![];
    for from in (0..data.len()).step_by(size) {
        let to = (from + size).min(data.len());
        let sum = digest(&data[from..to]);
        let mut vain = 0;
        let part = loop {
            c.job.done.store(from as u64, SeqCst);
            // The same piece may arrive twice. Box then says so again.
            let a = c.ask(|| Ask::put(url).head("Digest", &sum).head("Content-Range", format!("bytes {from}-{}/{}", to - 1, data.len())).head("Content-Type", "application/octet-stream").pieces(vec![(data.clone(), from..to)]).counts());
            match a {
                Ok(a) if a.ok() => break a.json()["part"].clone(),
                Ok(a) if a.status < 500 => return Err(wrong(&a)),
                Ok(_) | Err(Trouble::Offline) => {}
                Err(e) => return Err(e),
            }
            vain += 1;
            if vain > 5 {
                return Err(Trouble::Offline);
            }
            c.job.sleep(Duration::from_millis(if cfg!(test) { 5 } else { 1000 } * vain))?;
        };
        all.push(part);
    }
    c.job.check()?;
    let whole = digest(data);
    // Box may still be busy putting the pieces together. Then it says when to ask again.
    for _ in 0..30 {
        let a = c.ask(|| {
            let a = Ask::post(commit).head("Digest", &whole).json(&json!({ "parts": all })).commits();
            match what {
                For::Version(_, version) => a.head("If-Match", version),
                For::New(..) => a,
            }
        });
        let a = match a {
            Err(Trouble::Offline) => return Ok(None),
            a => a?,
        };
        match a.status {
            202 => {
                let wait = a.header("Retry-After").and_then(|w| w.parse().ok()).unwrap_or(2u64).min(60);
                std::thread::sleep(Duration::from_millis(if cfg!(test) { 5 } else { 1000 } * wait));
            }
            500.. => return Ok(None),
            _ => return good(a).map(|v| Some(first(&v))),
        }
    }
    Ok(None)
}
fn lost() -> Trouble {
    Trouble::other("The connection broke at the very end, so it is not known whether the file arrived. Look at it in Box before you save again.")
}

impl Place for BoxCom {
    fn door(&self) -> &Door {
        &DOOR
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[".box.com"]
    }
    fn who(&self, c: &Client, _: &Tokens) -> Res<Person> {
        let v = get(c, &format!("{API}/users/me?fields=id,name,login"))?;
        let id = v["id"].as_str().ok_or_else(|| Trouble::other("Box did not say who signed in, so nothing was connected."))?;
        Ok(Person { id: id.into(), name: v["login"].as_str().or(v["name"].as_str()).unwrap_or("Box account").into() })
    }
    fn revoke(&self, c: &Client) -> Res<()> {
        let (Some(t), Some(p)) = (c.token(), c.cloud.program("box").ok().flatten()) else { return Ok(()) };
        let secret = p.secret.as_ref().map(|s| s.show()).unwrap_or_default();
        good(c.net().ask(Ask::post("https://api.box.com/oauth2/revoke").form(&[("client_id", &p.client), ("client_secret", secret), ("token", t.show())]), c.job)?).map(drop)
    }
}
impl Drive for BoxCom {
    fn list(&self, c: &Client, folder: Option<&str>, next: Option<&str>) -> Res<Listing> {
        let id = folder.unwrap_or("0");
        Ok(Listing { here: Some(id.into()), ..page(c, &format!("{API}/folders/{}/items?sort=name&direction=ASC", enc(id)), next)? })
    }
    fn search(&self, c: &Client, folder: Option<&str>, text: &str, next: Option<&str>) -> Res<Listing> {
        let inside = folder.map(|f| format!("&ancestor_folder_ids={}", enc(f))).unwrap_or_default();
        page(c, &format!("{API}/search?query={}&type=file&file_extensions=pdf&content_types=name{inside}", enc(text)), next)
    }
    fn look(&self, c: &Client, id: &str) -> Res<Item> {
        Ok(look(c, id)?.0)
    }
    fn fetch(&self, c: &Client, i: &Item) -> Res<Vec<u8>> {
        for _ in 0..3 {
            let before = look(c, &i.id)?;
            if before.0.version != i.version {
                return Err(them(before.0));
            }
            // This leads to another host, which does not get the permission of the person.
            let b = c.file(|| Ask::get(format!("{API}/files/{}/content", enc(&i.id))))?;
            // Saved by somebody else in the middle of it, it would be another file than was looked at.
            if before.1.is_empty() || before.1 == hex(&b) {
                return Ok(b);
            }
        }
        Err(Trouble::Offline)
    }
    fn replace(&self, c: &Client, id: &str, version: &str, data: &Arc<Vec<u8>>) -> Res<(Item, Option<Between>)> {
        let mine = hex(data);
        for _ in 0..3 {
            let (now, there) = look(c, id)?;
            if now.version != version {
                // After a break: the file had arrived.
                return if there == mine { Ok((now, None)) } else { Err(them(now)) };
            }
            // Box itself refuses if the version is another one by the time that the file arrives.
            match send(c, For::Version(id, version), data) {
                Ok(Some(i)) => return Ok((i, None)),
                Ok(None) => c.job.sleep(Duration::from_millis(if cfg!(test) { 5 } else { 2000 }))?,
                Err(Trouble::Changed { .. }) => return Err(them(look(c, id)?.0)),
                Err(e) => return Err(e),
            }
        }
        Err(lost())
    }
    fn create(&self, c: &Client, folder: &str, name: &str, data: &Arc<Vec<u8>>) -> Res<Item> {
        if name.chars().any(|c| c as u32 > 0xFFFF) {
            return Err(Trouble::BadName);
        }
        for round in 0..3 {
            match send(c, For::New(folder, name), data) {
                Ok(Some(i)) => return Ok(i),
                Ok(None) => c.job.sleep(Duration::from_millis(if cfg!(test) { 5 } else { 2000 }))?,
                // After a break this may be our own file.
                Err(Trouble::Taken) if round > 0 => return Err(lost()),
                Err(e) => return Err(e),
            }
        }
        Err(lost())
    }
}
