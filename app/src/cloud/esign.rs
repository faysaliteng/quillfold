//! Foxit eSign. https://developersguide.foxitesign.foxit.com/
//! It has no sign-in for people: each account has a key and a secret of its own, which it shows in its settings.
use super::drive::{Client, Person, Place};
use super::net::{enc, plain, Answer, Ask, Res, Trouble};
use super::signin::{Back, Door, Tokens};
use super::signing::{Desk, Doing, Letter, MarkKind, Partner, Sent, Stage};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use serde_json::{json, Value};
use std::sync::Arc;

static DOOR: Door = Door {
    authorize: "",
    token: "https://{place}/api/oauth2/access_token",
    back: Back::Any { host: "127.0.0.1", path: "/" },
    scope: "read-write",
    extra: &[],
    pkce: None,
    secret: true,
    browser: false,
};
/// Each entry of the list is asked for on its own.
const PAGE: usize = 10;

pub struct ESign;

/// The service answers 200 to everything, and says in the answer whether it went well.
fn good(a: Answer) -> Res<Value> {
    let v = a.json();
    let why = v["error_description"].as_str().unwrap_or_default();
    match v["result"].as_str() {
        Some("success") if a.ok() => Ok(v),
        _ if a.status == 429 || a.status >= 500 || a.status == 401 || a.status == 403 => Err(plain(&a)),
        _ if why.is_empty() => Err(plain(&a)),
        _ => Err(Trouble::Other(format!("Foxit eSign says: {}", why.chars().filter(|c| !c.is_control()).take(200).collect::<String>().trim_end_matches('.')) + ".")),
    }
}
fn api(c: &Client, what: &str) -> Res<String> {
    // The account knows its own region, also if another one was chosen since.
    let person = c.cloud.account(c.account).map(|a| a.person).unwrap_or_default();
    let place = person.split_once('|').map_or_else(|| c.place(), |(p, _)| p.to_string());
    Ok(format!("https://{place}/api/folders/{what}"))
}
fn post(c: &Client, what: &str, v: &Value) -> Res<Value> {
    let url = api(c, what)?;
    good(c.ask(|| Ask::post(&url).json(v))?)
}
fn folder(c: &Client, id: &str) -> Res<Value> {
    let url = api(c, &format!("myfolder?folderId={}", enc(id)))?;
    good(c.ask(|| Ask::get(&url))?)
}
fn time(v: &Value) -> Option<String> {
    chrono::DateTime::from_timestamp_millis(v.as_i64()?).map(|t| t.to_rfc3339())
}
fn number(id: &str) -> Res<i64> {
    id.parse().map_err(|_| Trouble::Gone)
}

fn sent(v: &Value) -> Sent {
    let (f, text) = (&v["folder"], |v: &Value| v.as_str().unwrap_or_default().to_string());
    let stage = match f["folderStatus"].as_str().unwrap_or_default() {
        "DRAFT" => Stage::Draft,
        "EXECUTED" => Stage::Done,
        "CANCELLED" | "DELETED" => Stage::Cancelled,
        "DECLINED" => Stage::Declined,
        "EXPIRED" => Stage::Expired,
        _ => Stage::Waiting,
    };
    let mut parties = f["folderRecipientParties"].as_array().cloned().unwrap_or_default();
    parties.sort_by_key(|p| p["partySequence"].as_u64());
    let people = parties.iter().map(|p| {
        // The last thing that this person did tells how far they are.
        let mut last = (Doing::Unknown, None);
        for h in v["Folder History"].as_array().into_iter().flatten().filter(|h| h["changeDoneByParty"] == p["partyId"] && p["partyId"].is_number()) {
            let doing = match h["action"].as_str().unwrap_or_default().to_lowercase() {
                a if a.contains("declin") => Doing::Declined,
                a if a.contains("sign") => Doing::Signed,
                a if a.contains("accept") || a.contains("view") || a.contains("open") => Doing::Seen,
                a if a.contains("invit") => Doing::Asked,
                _ => continue,
            };
            // Somebody who looks at it again after signing has still signed.
            if !matches!(last.0, Doing::Signed | Doing::Declined) {
                last = (doing, time(&h["dateChanged"]));
            }
        }
        if stage == Stage::Done {
            last.0 = Doing::Signed;
        }
        if p["contractPermissions"] == "VIEW_ONLY" {
            last = (Doing::Copy, None);
        }
        let d = &p["partyDetails"];
        Partner { name: format!("{} {}", text(&d["firstName"]), text(&d["lastName"])).trim().into(), email: text(&d["emailId"]), doing: last.0, when: last.1 }
    });
    Sent {
        id: f["folderId"].as_i64().map(|n| n.to_string()).unwrap_or_default(),
        subject: text(&f["folderName"]),
        stage,
        when: time(&f["folderSentDate"]).or_else(|| time(&f["folderCreationDate"])),
        why: None,
        people: people.collect(),
    }
}
fn parties(l: &Letter) -> Res<Vec<Value>> {
    let all = l.people.iter().enumerate().map(|(i, p)| {
        let (first, last) = p.name.rsplit_once(' ').ok_or_else(|| Trouble::Other(format!("Foxit eSign wants a first and a last name. {} has only one.", p.name)))?;
        Ok(json!({ "firstName": first, "lastName": last, "emailId": p.email, "permission": if p.signs { "FILL_FIELDS_AND_SIGN" } else { "VIEW_ONLY" }, "sequence": i + 1, "workflowSequence": i + 1 }))
    });
    all.collect()
}

impl Place for ESign {
    fn door(&self) -> &Door {
        &DOOR
    }
    fn hosts(&self) -> &'static [&'static str] {
        &[".foxitesign.foxit.com"]
    }
    fn who(&self, c: &Client, _: &Tokens) -> Res<Person> {
        let place = c.place();
        let key = c.cloud.program("esign").ok().flatten().map(|p| p.client).unwrap_or_default();
        Ok(Person { id: format!("{place}|{key}"), name: place })
    }
}
impl Desk for ESign {
    fn message(&self) -> bool {
        false
    }
    fn draft(&self, c: &Client, l: &Letter, name: &str, data: &Arc<Vec<u8>>) -> Res<String> {
        let (parties, file) = (parties(l)?, BASE64_STANDARD.encode(&**data));
        // The guide counts in pixels and does not say how many make a page. So the draft is read back: the service tells
        // which part of the page each field takes, and if that is not what was wanted, it is done once more with the right size.
        let mut scale = 1.0;
        for round in 0..3 {
            let px = |v: f64| (v * scale).round().max(0.0) as i64;
            let fields = l.marks.iter().map(|m| {
                let kind = match m.kind {
                    MarkKind::Signature => "signature",
                    MarkKind::Initials => "initial",
                    MarkKind::Date => "date",
                    MarkKind::Text => "text",
                };
                let mut f = json!({ "type": kind, "x": px(m.x), "y": px(m.y), "width": px(m.w).max(1), "height": px(m.h).max(1), "documentNumber": 1, "pageNumber": m.page + 1, "party": m.person + 1, "required": true });
                if m.kind == MarkKind::Date {
                    // Filled in by the service on the day of signing.
                    (f["name"], f["readOnly"], f["systemField"]) = (json!("Date Signed"), json!(true), json!(true));
                }
                f
            });
            let body = json!({ "folderName": l.subject, "inputType": "base64", "base64FileString": [file], "fileNames": [name], "processTextTags": false, "processAcroFields": false, "signInSequence": l.ordered, "sendNow": false, "createEmbeddedSendingSession": false, "createEmbeddedSigningSession": false, "parties": parties, "fields": fields.collect::<Vec<_>>() });
            let url = api(c, "createfolder")?;
            let v = good(c.ask(|| Ask::post(&url).json(&body).counts())?)?;
            let id = v["folder"]["folderId"].as_i64().ok_or_else(|| Trouble::other("Foxit eSign did not take the document."))?.to_string();
            match self.fitted(c, l, &id, scale) {
                Ok(None) => return Ok(id),
                Ok(Some(s)) if round < 2 => scale = s,
                r => {
                    let _ = self.discard(c, &id);
                    return Err(r.err().unwrap_or_else(|| Trouble::other("Foxit eSign puts the fields somewhere else than you did, so it was not sent.")));
                }
            }
            let _ = self.discard(c, &id);
        }
        Err(Trouble::Gone)
    }
    fn send(&self, c: &Client, l: &Letter, id: &str) -> Res<()> {
        let url = api(c, "sendDraftFolder")?;
        let body = json!({ "folderId": number(id)?, "folderName": l.subject, "signInSequence": l.ordered, "sendNow": true, "parties": parties(l)? });
        good(c.ask(|| Ask::post(&url).json(&body).commits())?).map(drop)
    }
    fn discard(&self, c: &Client, id: &str) -> Res<()> {
        post(c, "delete", &json!({ "folderIds": [number(id)?] })).map(drop)
    }
    fn list(&self, c: &Client, next: Option<&str>) -> Res<(Vec<Sent>, Option<String>)> {
        let at = next.and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        let day = |n: i64| (chrono::Utc::now() + chrono::Duration::days(n)).format("%Y-%m-%d").to_string();
        // It wants less than six months at once.
        let url = api(c, &format!("getAllFolderIdsByStatus?dateFrom={}&dateTo={}", day(-175), day(1)))?;
        let v = good(c.ask(|| Ask::get(&url))?)?;
        let mut ids = v["allFolderIds"].as_array().into_iter().flatten().filter_map(|i| i.as_i64()).collect::<Vec<_>>();
        ids.sort_unstable_by(|a, b| b.cmp(a));
        let mut all = vec![];
        for id in ids.iter().skip(at).take(PAGE) {
            match folder(c, &id.to_string()) {
                Ok(v) => all.push(sent(&v)),
                Err(Trouble::Gone | Trouble::Denied | Trouble::Other(_)) => {}
                Err(e) => return Err(e),
            }
        }
        all.retain(|s| s.stage != Stage::Draft);
        Ok((all, (ids.len() > at + PAGE).then(|| (at + PAGE).to_string())))
    }
    fn look(&self, c: &Client, id: &str) -> Res<Sent> {
        Ok(sent(&folder(c, id)?))
    }
    fn fetch(&self, c: &Client, id: &str) -> Res<Vec<u8>> {
        let url = api(c, &format!("document/download?folderId={}&docNumber=1", enc(id)))?;
        let b = c.file(|| Ask::get(&url))?;
        if b.starts_with(b"{") { Err(Trouble::Gone) } else { Ok(b) }
    }
    fn cancel(&self, c: &Client, id: &str, why: &str) -> Res<()> {
        post(c, "cancelFolder", &json!({ "folderId": number(id)?, "reason_for_cancellation": why })).map(drop)
    }
}
impl ESign {
    /// None if all fields lie where they were put, to about two points. Otherwise how many pixels make a point.
    fn fitted(&self, c: &Client, l: &Letter, id: &str, scale: f64) -> Res<Option<f64>> {
        let v = folder(c, id)?;
        let mut there = v["allFields"].as_array().into_iter().flatten().filter_map(|f| {
            let n = |k: &str| f[k].as_f64();
            let page = f["documentPageNumber"].as_u64()?.checked_sub(1)? as usize;
            let (w, h) = *l.pages.get(page)?;
            Some((page, n("coordinateXRatio")? * w, n("coordinateYRatio")? * h, n("elementWidthRatio")? * w, n("elementHeightRatio")? * h))
        }).collect::<Vec<_>>();
        if there.len() != l.marks.len() {
            return Err(Trouble::other("Quillfold cannot see where Foxit eSign has put the fields, so it was not sent."));
        }
        // The sum of all sizes gives the scale better than a single rounded one.
        let (want, got) = (l.marks.iter().map(|m| m.w + m.h).sum::<f64>(), there.iter().map(|t| t.3 + t.4).sum::<f64>());
        if got <= 0.0 {
            return Err(Trouble::other("Quillfold cannot see where Foxit eSign has put the fields, so it was not sent."));
        }
        let fits = l.marks.iter().all(|m| {
            let near = |t: &(usize, f64, f64, f64, f64)| t.0 == m.page && [t.1 - m.x, t.2 - m.y, t.3 - m.w, t.4 - m.h].iter().all(|d| d.abs() < 2.0);
            there.iter().position(near).map(|i| there.swap_remove(i)).is_some()
        });
        Ok((!fits).then_some(scale * want / got))
    }
}
