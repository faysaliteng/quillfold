//! Dropbox. https://docs.dropboxapi.com/dropbox-api
//! Files are known by their id, which stays the same when they are moved. Folders are known by their path; the first is `/`.
use super::drive::{Between, Client, Drive, Item, Listing, Person, Place};
use super::net::{plain, Answer, Ask, Res, Trouble};
use super::signin::{Back, Door, Tokens};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;
use std::time::Duration;

const API: &str = "https://api.dropboxapi.com/2";
const CONTENT: &str = "https://content.dropboxapi.com/2";
/// Pieces are best a multiple of 4 MiB, the size that the checksum is made of.
const PIECE: usize = if cfg!(test) { 1 << 20 } else { 8 << 20 };

static DOOR: Door = Door {
    authorize: "https://www.dropbox.com/oauth2/authorize",
    token: "https://api.dropboxapi.com/oauth2/token",
    // Dropbox compares the whole address with the ones that were registered.
    back: Back::Fixed { ports: PORTS, host: "localhost", path: "/" },
    scope: "account_info.read files.metadata.read files.content.read files.content.write",
    extra: &[("token_access_type", "offline")],
    pkce: Some("S256"),
    secret: false,
    browser: true,
};
/// The window shows these addresses in the steps for setting up.
pub const PORTS: &[u16] = &[47814, 47815];

pub struct Dropbox;

/// What went wrong, as Dropbox writes it: a path like `path/conflict/file`.
fn summary(a: &Answer) -> String {
    a.json()["error_summary"].as_str().unwrap_or_default().to_string()
}
fn wrong(a: &Answer) -> Trouble {
    let s = summary(a);
    let has = |w: &str| s.contains(w);
    match a.status {
        _ if has("insufficient_space") => Trouble::Full,
        _ if has("no_write_permission") || has("no_permission") || has("team_folder") || has("access_error") => Trouble::Denied,
        _ if has("disallowed_name") || has("malformed_path") => Trouble::BadName,
        _ if has("too_many_write_operations") || has("too_many_requests") => Trouble::Busy(0),
        _ if has("locked") => Trouble::Locked(String::new()),
        _ if has("missing_scope") => Trouble::other("Dropbox did not give Quillfold all the rights that it needs. Look at the rights in Set Up, then connect again."),
        409 if has("conflict") => Trouble::Taken,
        409 if has("not_found") || has("not_file") => Trouble::Gone,
        _ => plain(a),
    }
}
/// The part of Dropbox that everything is looked up in. People in a firm may have one that holds the folders of the team.
fn root(c: &Client) -> Option<String> {
    let person = c.cloud.account(c.account).ok()?.person;
    person.split_once('|').map(|(_, ns)| json!({ ".tag": "root", "root": ns }).to_string())
}
fn rooted(a: Ask, root: &Option<String>) -> Ask {
    match root {
        Some(r) => a.head("Dropbox-API-Path-Root", r),
        None => a,
    }
}
fn call(c: &Client, what: &str, arg: &Value) -> Res<Value> {
    let root = root(c);
    let a = c.ask(|| rooted(Ask::post(format!("{API}/{what}")).json(arg).again(), &root))?;
    if a.ok() { Ok(a.json()) } else { Err(wrong(&a)) }
}
/// Arguments that go into a header: everything beyond plain letters is written as \uXXXX.
pub fn header(v: &Value) -> String {
    let mut out = String::new();
    for ch in v.to_string().chars() {
        match ch {
            ' '..='~' => out.push(ch),
            _ => ch.encode_utf16(&mut [0; 2]).iter().for_each(|u| out += &format!("\\u{u:04x}")),
        }
    }
    out
}
/// The checksum that Dropbox keeps: that of the checksums of all blocks of 4 MiB.
/// https://www.dropbox.com/developers/reference/content-hash
pub fn hash(data: &[u8]) -> String {
    let mut all = Sha256::new();
    data.chunks(4 << 20).for_each(|b| all.update(Sha256::digest(b)));
    all.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn item(v: &Value) -> Item {
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    let folder = v[".tag"] == "folder";
    let path = v["path_display"].as_str().or(v["path_lower"].as_str());
    Item {
        id: if folder { s("path_lower") } else { s("id") },
        name: s("name"),
        folder,
        size: v["size"].as_u64(),
        changed: v["server_modified"].as_str().map(Into::into),
        version: s("rev"),
        locked: (v["file_lock_info"]["created"].is_string() && v["file_lock_info"]["is_lockholder"] != true).then(|| v["file_lock_info"]["lockholder_name"].as_str().unwrap_or_default().into()),
        parent: path.and_then(|p| p.rsplit_once('/')).map(|(p, _)| if p.is_empty() { "/".into() } else { p.into() }),
        by: None,
    }
}
fn page<'a>(entries: impl Iterator<Item = &'a Value>, v: &Value) -> Listing {
    let mut l = Listing::default();
    entries.filter(|e| e[".tag"] == "file" || e[".tag"] == "folder").for_each(|e| l.add(item(e)));
    // Dropbox gives them in no order.
    l.items.sort_by_cached_key(|i| (!i.folder, i.name.to_lowercase()));
    l.next = v["cursor"].as_str().filter(|_| v["has_more"] == true).map(Into::into);
    l
}
/// The file as it is now, with its path and the checksum of its content.
fn look(c: &Client, path: &str) -> Res<(Item, String, String)> {
    let v = call(c, "files/get_metadata", &json!({ "path": path }))?;
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    if v[".tag"] == "folder" {
        return Err(Trouble::Gone);
    }
    Ok((item(&v), s("path_lower"), s("content_hash")))
}
fn them(i: Item) -> Trouble {
    Trouble::Changed { by: String::new(), when: i.changed.unwrap_or_default(), version: i.version }
}
/// How far Dropbox has come, if it says that a piece was sent for the wrong place.
fn offset(a: &Answer) -> Option<usize> {
    let e = &a.json()["error"];
    [&e["correct_offset"], &e["lookup_failed"]["correct_offset"]].iter().find_map(|v| v.as_u64()).map(|n| n as usize)
}

/// Sends a file: at once if it is small, otherwise in pieces. `mode` says what it may replace.
/// None if the connection broke at the end, so that it is not known whether the file has arrived.
fn send(c: &Client, commit: &Value, data: &Arc<Vec<u8>>) -> Res<Option<Item>> {
    let root = root(c);
    let ask = |what: &str, arg: &Value, r: std::ops::Range<usize>, last: bool| {
        let a = c.ask(|| {
            let a = rooted(Ask::post(format!("{CONTENT}/files/{what}")), &root).head("Dropbox-API-Arg", header(arg)).head("Content-Type", "application/octet-stream").pieces(vec![(data.clone(), r.clone())]).counts();
            if last { a.commits() } else { a }
        });
        match a {
            Err(Trouble::Offline) => Ok(None),
            Ok(a) if a.status >= 500 => Ok(None),
            Ok(a) => Ok(Some(a)),
            Err(e) => Err(e),
        }
    };
    let done = |a: Option<Answer>| match a {
        Some(a) if a.ok() => {
            let mut v = a.json();
            v[".tag"] = json!("file");
            Ok(Some(item(&v)))
        }
        Some(a) => Err(wrong(&a)),
        None => Ok(None),
    };
    c.job.done.store(0, SeqCst);
    if data.len() <= PIECE {
        c.job.check()?;
        let mut arg = commit.clone();
        arg["content_hash"] = json!(hash(data));
        return done(ask("upload", &arg, 0..data.len(), true)?);
    }
    // How often it broke since the last piece arrived.
    let vain = std::cell::Cell::new(0);
    let wait = || {
        vain.set(vain.get() + 1);
        if vain.get() > 5 {
            return Err(Trouble::Offline);
        }
        c.job.sleep(Duration::from_millis(if cfg!(test) { 5 } else { 1000 } * vain.get()))
    };
    let (mut session, mut from) = (String::new(), 0);
    loop {
        c.job.done.store(from as u64, SeqCst);
        if session.is_empty() {
            match ask("upload_session/start", &json!({ "close": false }), 0..PIECE, false)? {
                Some(a) if a.ok() => (session, from) = (a.json()["session_id"].as_str().unwrap_or_default().into(), PIECE),
                Some(a) => return Err(wrong(&a)),
                None => wait()?,
            }
            continue;
        }
        let cursor = json!({ "session_id": session, "offset": from });
        let last = data.len() - from <= PIECE;
        let a = if last {
            c.job.check()?;
            ask("upload_session/finish", &json!({ "cursor": cursor, "commit": commit }), from..data.len(), true)?
        } else {
            ask("upload_session/append_v2", &json!({ "cursor": cursor, "close": false }), from..from + PIECE, false)?
        };
        match a {
            Some(a) if a.ok() && last => return done(Some(a)),
            Some(a) if a.ok() => {
                from += PIECE;
                vain.set(0);
            }
            Some(a) if offset(&a).is_some_and(|n| n > from && n < data.len()) => {
                from = offset(&a).unwrap_or(from);
                vain.set(0);
            }
            Some(a) if offset(&a).is_some_and(|n| n < data.len()) => {
                from = offset(&a).unwrap_or(from);
                wait()?;
            }
            // The session has ended. It begins anew.
            Some(a) if a.status == 409 && ["not_found", "closed"].iter().any(|w| summary(&a).starts_with(w) || summary(&a).starts_with(&format!("lookup_failed/{w}"))) => {
                (session, from) = (String::new(), 0);
                wait()?;
            }
            Some(a) => return Err(wrong(&a)),
            None if last => return Ok(None),
            // The piece is sent once more. If it had arrived, Dropbox says how far it is.
            None => wait()?,
        }
    }
}
fn lost() -> Trouble {
    Trouble::other("The connection broke at the very end, so it is not known whether the file arrived. Look at it in Dropbox before you save again.")
}

impl Place for Dropbox {
    fn door(&self) -> &Door {
        &DOOR
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["api.dropboxapi.com", "content.dropboxapi.com"]
    }
    fn who(&self, c: &Client, _: &Tokens) -> Res<Person> {
        let v = call(c, "users/get_current_account", &Value::Null)?;
        let s = |v: &Value| v.as_str().filter(|s| !s.is_empty()).map(String::from);
        let id = s(&v["account_id"]).ok_or_else(|| Trouble::other("Dropbox did not say who signed in, so nothing was connected."))?;
        let (root, home) = (s(&v["root_info"]["root_namespace_id"]), s(&v["root_info"]["home_namespace_id"]));
        let id = if root != home { format!("{id}|{}", root.unwrap_or_default()) } else { id };
        Ok(Person { id, name: s(&v["email"]).or(s(&v["name"]["display_name"])).unwrap_or("Dropbox account".into()) })
    }
    fn revoke(&self, c: &Client) -> Res<()> {
        call(c, "auth/token/revoke", &Value::Null).map(drop)
    }
}
impl Drive for Dropbox {
    fn list(&self, c: &Client, folder: Option<&str>, next: Option<&str>) -> Res<Listing> {
        let path = folder.unwrap_or("/");
        let v = match next {
            Some(n) => call(c, "files/list_folder/continue", &json!({ "cursor": n }))?,
            None => call(c, "files/list_folder", &json!({ "path": if path == "/" { "" } else { path }, "limit": 1000, "include_non_downloadable_files": false }))?,
        };
        Ok(Listing { here: Some(path.into()), ..page(v["entries"].as_array().into_iter().flatten(), &v) })
    }
    fn search(&self, c: &Client, folder: Option<&str>, text: &str, next: Option<&str>) -> Res<Listing> {
        let path = folder.filter(|f| *f != "/").unwrap_or("");
        let v = match next {
            Some(n) => call(c, "files/search/continue_v2", &json!({ "cursor": n }))?,
            None => call(c, "files/search_v2", &json!({ "query": text, "options": { "path": path, "max_results": 200, "filename_only": true, "file_extensions": ["pdf"] } }))?,
        };
        Ok(page(v["matches"].as_array().into_iter().flatten().map(|m| &m["metadata"]["metadata"]), &v))
    }
    fn look(&self, c: &Client, id: &str) -> Res<Item> {
        Ok(look(c, id)?.0)
    }
    fn fetch(&self, c: &Client, i: &Item) -> Res<Vec<u8>> {
        // The very version that was looked at, so that a file which is saved in the middle of it is not put together from two.
        let (root, arg) = (root(c), header(&json!({ "path": format!("rev:{}", i.version) })));
        c.file(|| rooted(Ask::post(format!("{CONTENT}/files/download")), &root).head("Dropbox-API-Arg", &arg).head("Content-Type", "application/octet-stream").again())
    }
    fn replace(&self, c: &Client, id: &str, version: &str, data: &Arc<Vec<u8>>) -> Res<(Item, Option<Between>)> {
        let mine = hash(data);
        for _ in 0..3 {
            let (now, path, there) = look(c, id)?;
            if now.version != version {
                // After a break: the file had arrived.
                return if there == mine { Ok((now, None)) } else { Err(them(now)) };
            }
            // Dropbox itself refuses if the version is another one by the time that the file arrives.
            let commit = json!({ "path": path, "mode": { ".tag": "update", "update": version }, "autorename": false, "strict_conflict": true });
            match send(c, &commit, data) {
                Ok(Some(i)) => return Ok((i, None)),
                Ok(None) => c.job.sleep(Duration::from_millis(if cfg!(test) { 5 } else { 2000 }))?,
                Err(Trouble::Taken) => return Err(them(look(c, id)?.0)),
                Err(e) => return Err(e),
            }
        }
        Err(lost())
    }
    fn create(&self, c: &Client, folder: &str, name: &str, data: &Arc<Vec<u8>>) -> Res<Item> {
        let path = format!("{}/{name}", folder.trim_end_matches('/'));
        let commit = json!({ "path": path, "mode": { ".tag": "add" }, "autorename": false, "strict_conflict": true });
        for round in 0..3 {
            match send(c, &commit, data) {
                Ok(Some(i)) => return Ok(i),
                Ok(None) => c.job.sleep(Duration::from_millis(if cfg!(test) { 5 } else { 2000 }))?,
                // After a break this may be our own file.
                Err(Trouble::Taken) if round > 0 => return look(c, &path).and_then(|(i, _, there)| if there == hash(data) { Ok(i) } else { Err(Trouble::Taken) }),
                Err(e) => return Err(e),
            }
        }
        Err(lost())
    }
}
