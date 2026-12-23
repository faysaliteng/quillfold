//! Google Drive. Quillfold asks for the smallest right there is: it sees only files that it has made, or that the person has
//! chosen for it on Google's own page. https://developers.google.com/workspace/drive/api/guides/api-specific-auth
use super::drive::{pieces, Between, Client, Drive, Item, Listing, Person, Place, Step, Way};
use super::net::{enc, plain, Answer, Ask, Res, Trouble};
use super::signin::{Back, Door, Tokens};
use md5::{Digest, Md5};
use serde_json::{json, Value};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::Arc;

const API: &str = "https://www.googleapis.com/drive/v3";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3";
const FIELDS: &str = "id,name,mimeType,size,modifiedTime,lastModifyingUser(displayName),headRevisionId,parents,md5Checksum,trashed";
const FOLDER: &str = "application/vnd.google-apps.folder";
/// Pieces have to be a multiple of 256 KiB.
const PIECE: usize = 20 * 256 * 1024;

static DOOR: Door = Door {
    authorize: "https://accounts.google.com/o/oauth2/v2/auth",
    token: "https://oauth2.googleapis.com/token",
    back: Back::Any { host: "127.0.0.1", path: "" },
    scope: "https://www.googleapis.com/auth/drive.file",
    extra: &[("access_type", "offline"), ("prompt", "consent")],
    pkce: Some("S256"),
    // Google hands one out for desktop programs and wants to see it.
    secret: true,
    browser: true,
};
/// Shows Google's own page for choosing files, right after the sign-in. The answer names them.
/// https://developers.google.com/workspace/drive/picker/guides/overview-desktop
pub const CHOOSE: &[(&str, &str)] = &[("trigger_onepick", "true"), ("allow_multiple", "true"), ("allow_folder_selection", "true"), ("mimetypes", "application/pdf,application/vnd.google-apps.folder")];
/// The files that were chosen there.
pub fn chosen(t: &Tokens) -> Vec<String> {
    t.more.iter().filter(|(k, _)| k == "picked_file_ids").flat_map(|(_, v)| v.split(',')).map(str::trim).filter(|s| !s.is_empty()).map(Into::into).collect()
}

pub struct Google;

fn wrong(a: &Answer) -> Trouble {
    let v = a.json();
    let why = v["error"]["errors"][0]["reason"].as_str().unwrap_or_default();
    match why {
        "storageQuotaExceeded" | "teamDriveFileLimitExceeded" | "numChildrenInNonRootLimitExceeded" => Trouble::Full,
        "rateLimitExceeded" | "userRateLimitExceeded" | "sharingRateLimitExceeded" | "dailyLimitExceeded" => Trouble::Busy(0),
        "appNotAuthorizedToFile" => Trouble::other("Google opens this file for Quillfold only after you have chosen it. Open Cloud and choose it in Google Drive."),
        "accessNotConfigured" => Trouble::other("The Google Drive API is not switched on for this client ID. Look at the steps in Set Up."),
        _ => plain(a),
    }
}
fn good(a: Answer) -> Res<Value> {
    if a.ok() { Ok(a.json()) } else { Err(wrong(&a)) }
}
fn get(c: &Client, url: &str) -> Res<Value> {
    good(c.ask(|| Ask::get(url))?)
}
fn item(v: &Value) -> Item {
    let s = |k: &str| v[k].as_str().unwrap_or_default().to_string();
    Item {
        id: s("id"),
        name: s("name"),
        folder: v["mimeType"] == FOLDER,
        size: v["size"].as_str().and_then(|n| n.parse().ok()).or(v["size"].as_u64()),
        changed: v["modifiedTime"].as_str().map(Into::into),
        by: v["lastModifyingUser"]["displayName"].as_str().map(Into::into),
        version: s("headRevisionId"),
        locked: None,
        parent: v["parents"][0].as_str().map(Into::into),
    }
}
/// The file as it is now, with the checksum of its content.
fn look(c: &Client, id: &str) -> Res<(Item, String)> {
    let v = get(c, &format!("{API}/files/{}?supportsAllDrives=true&fields={}", enc(id), enc(FIELDS)))?;
    if v["trashed"] == true {
        return Err(Trouble::Gone);
    }
    Ok((item(&v), v["md5Checksum"].as_str().unwrap_or_default().into()))
}
fn them(i: Item) -> Trouble {
    Trouble::Changed { by: i.by.unwrap_or_default(), when: i.changed.unwrap_or_default(), version: i.version }
}
/// A text inside a question to Google Drive.
fn quoted(s: &str) -> String {
    format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"))
}
fn ask(c: &Client, q: &str, here: Option<String>, next: Option<&str>) -> Res<Listing> {
    let q = format!("trashed = false and (mimeType = 'application/pdf' or mimeType = '{FOLDER}'){q}");
    let page = next.map(|n| format!("&pageToken={}", enc(n))).unwrap_or_default();
    let v = get(c, &format!("{API}/files?pageSize=200&orderBy=folder,name_natural&supportsAllDrives=true&includeItemsFromAllDrives=true&fields={}&q={}{page}", enc(&format!("nextPageToken,files({FIELDS})")), enc(&q)))?;
    // Google says what a file is. Its name need not end with .pdf.
    Ok(Listing { items: v["files"].as_array().into_iter().flatten().map(item).collect(), next: v["nextPageToken"].as_str().map(Into::into), others: 0, here })
}
/// The checksum that Google keeps for every file.
pub fn hash(data: &[u8]) -> String {
    Md5::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

fn step(a: &Answer, _status: bool) -> Step {
    match a.status {
        200 | 201 => Step::Done(item(&a.json())),
        // Without a range, nothing has arrived yet.
        308 => Step::From(a.header("Range").and_then(|r| r.rsplit('-').next()?.trim().parse::<usize>().ok()).map_or(0, |n| n + 1)),
        404 | 410 => Step::Gone,
        500.. => Step::Broke,
        _ => Step::Bad(wrong(a)),
    }
}
fn status(url: &str, len: usize) -> Ask {
    Ask::put(url).head("Content-Range", format!("bytes */{len}")).again()
}
/// Sends a file. `known` is the file that it replaces, and its version.
fn send(c: &Client, known: Option<(&str, &str)>, body: &Value, data: &Arc<Vec<u8>>) -> Res<Item> {
    let more = format!("uploadType=resumable&supportsAllDrives=true&fields={}", enc(FIELDS));
    let mine = known.map(|_| hash(data));
    // Google has no way to say “only if nobody has changed it”, so this is asked right before.
    let check = || match known {
        Some((id, version)) => {
            let now = look(c, id)?;
            if now.0.version == version { Ok(None) } else if Some(&now.1) == mine.as_ref() { Ok(Some(now.0)) } else { Err(them(now.0)) }
        }
        None => Ok(None),
    };
    for round in 0..3 {
        c.job.done.store(0, SeqCst);
        if let Some(there) = check()? {
            return Ok(there);
        }
        let a = c.ask(|| {
            let a = match known {
                Some((id, _)) => Ask::patch(format!("{UPLOAD}/files/{}?{more}", enc(id))),
                None => Ask::post(format!("{UPLOAD}/files?{more}")),
            };
            a.json(body).head("X-Upload-Content-Type", "application/pdf").head("X-Upload-Content-Length", data.len().to_string()).again()
        })?;
        if !a.ok() {
            return Err(wrong(&a));
        }
        let url = a.header("Location").ok_or_else(|| Trouble::other("Google gave no place to send the file to."))?.to_string();
        // The address itself is the permission. The one of the person is not sent.
        let way = Way { url: &url, piece: PIECE, status, step };
        match pieces(c, &way, data, &|| check().map(drop)) {
            Ok(Some(i)) => return Ok(i),
            // The place is gone. The next round sees whether the file has arrived.
            Ok(None) if known.is_none() && round > 0 => break,
            Ok(None) => {}
            Err(e) => {
                let _ = c.net().ask(Ask::delete(&url), &Arc::default());
                return Err(e);
            }
        }
    }
    Err(Trouble::other("The connection broke at the very end, so it is not known whether the file arrived. Look at it in Google Drive before you save again."))
}
/// Whether somebody else has saved between the version that was opened and the one that was just sent.
fn between(c: &Client, base: &Item, now: &Item) -> Option<Between> {
    let v = get(c, &format!("{API}/files/{}/revisions?pageSize=1000&fields={}", enc(&now.id), enc("revisions(id,modifiedTime,lastModifyingUser(displayName))"))).ok()?;
    let all = v["revisions"].as_array()?;
    let s = |r: &Value, k: &str| r[k].as_str().unwrap_or_default().to_string();
    let mine = all.iter().position(|r| s(r, "id") == now.version)?;
    let since = match all.iter().position(|r| s(r, "id") == base.version) {
        Some(i) => &all[(i + 1).min(mine)..mine],
        // Google may have put it away. The times are written alike, so that they can be compared as they are.
        None => &all[all[..mine].iter().position(|r| base.changed.as_ref().is_some_and(|t| s(r, "modifiedTime") > *t)).unwrap_or(mine)..mine],
    };
    since.last().map(|r| Between { by: r["lastModifyingUser"]["displayName"].as_str().unwrap_or_default().into(), when: s(r, "modifiedTime"), version: s(r, "id") })
}

impl Place for Google {
    fn door(&self) -> &Door {
        &DOOR
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["www.googleapis.com"]
    }
    fn who(&self, c: &Client, t: &Tokens) -> Res<Person> {
        // On Google's page the right can be left out with a tick.
        if t.scope.as_ref().is_some_and(|s| !s.split_whitespace().any(|x| x == DOOR.scope)) {
            return Err(Trouble::other("Google did not give Quillfold the right to use files, so nothing was connected. Leave the tick for Google Drive on when you sign in."));
        }
        let v = get(c, &format!("{API}/about?fields=user(permissionId,displayName,emailAddress)"))?;
        let u = &v["user"];
        let id = u["permissionId"].as_str().ok_or_else(|| Trouble::other("Google did not say who signed in, so nothing was connected."))?;
        Ok(Person { id: id.into(), name: u["emailAddress"].as_str().or(u["displayName"].as_str()).unwrap_or("Google account").into() })
    }
    fn revoke(&self, c: &Client) -> Res<()> {
        let Some(t) = c.token() else { return Ok(()) };
        good(c.net().ask(Ask::post("https://oauth2.googleapis.com/revoke").form(&[("token", t.show())]), c.job)?).map(drop)
    }
}
impl Drive for Google {
    fn list(&self, c: &Client, folder: Option<&str>, next: Option<&str>) -> Res<Listing> {
        match folder {
            Some(f) => ask(c, &format!(" and {} in parents", quoted(f)), Some(f.into()), next),
            // All that is open to Quillfold, wherever it lies.
            None => ask(c, "", Some("root".into()), next),
        }
    }
    fn search(&self, c: &Client, _: Option<&str>, text: &str, next: Option<&str>) -> Res<Listing> {
        ask(c, &format!(" and name contains {}", quoted(text)), None, next)
    }
    fn look(&self, c: &Client, id: &str) -> Res<Item> {
        Ok(look(c, id)?.0)
    }
    fn fetch(&self, c: &Client, i: &Item) -> Res<Vec<u8>> {
        // The revision is asked for, so that a file which is saved in the middle of it is not put together from two.
        let url = match &i.version[..] {
            "" => format!("{API}/files/{}?alt=media&supportsAllDrives=true", enc(&i.id)),
            v => format!("{API}/files/{}/revisions/{}?alt=media", enc(&i.id), enc(v)),
        };
        match c.file(|| Ask::get(&url)) {
            // Who may only read a file does not get to see its revisions.
            Err(Trouble::Denied | Trouble::Gone) if !i.version.is_empty() => c.file(|| Ask::get(format!("{API}/files/{}?alt=media&supportsAllDrives=true", enc(&i.id)))),
            r => r,
        }
    }
    fn replace(&self, c: &Client, id: &str, version: &str, data: &Arc<Vec<u8>>) -> Res<(Item, Option<Between>)> {
        let base = look(c, id)?.0;
        if base.version != version {
            return Err(them(base));
        }
        let now = send(c, Some((id, version)), &json!({}), data)?;
        let b = between(c, &base, &now);
        Ok((now, b))
    }
    fn create(&self, c: &Client, folder: &str, name: &str, data: &Arc<Vec<u8>>) -> Res<Item> {
        // Google allows two files with one name. For people that is a trap, so Quillfold asks first.
        if !ask(c, &format!(" and name = {} and {} in parents", quoted(name), quoted(folder)), None, None)?.items.is_empty() {
            return Err(Trouble::Taken);
        }
        send(c, None, &json!({ "name": name, "parents": [folder], "mimeType": "application/pdf" }), data)
    }
    fn fetch_version(&self, c: &Client, id: &str, version: &str) -> Res<Vec<u8>> {
        c.file(|| Ask::get(format!("{API}/files/{}/revisions/{}?alt=media", enc(id), enc(version))))
    }
}
