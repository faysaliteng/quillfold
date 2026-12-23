//! DocuSign. https://developers.docusign.com/docs/esign-rest-api/reference/
//! The description of all calls: https://github.com/docusign/OpenAPI-Specifications
use super::drive::{Client, Person, Place};
use super::net::{enc, plain, Answer, Ask, Res, Trouble};
use super::signin::{Back, Door, Tokens};
use super::signing::{Desk, Doing, Letter, MarkKind, Partner, Sent, Stage};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use serde_json::{json, Value};
use std::sync::Arc;

static DOOR: Door = Door {
    authorize: "https://{place}/oauth/auth",
    token: "https://{place}/oauth/token",
    // DocuSign compares the whole address with the ones that were registered.
    back: Back::Fixed { ports: &[47814, 47815], host: "localhost", path: "/" },
    scope: "signature extended",
    extra: &[],
    pkce: Some("s256"),
    secret: false,
    browser: true,
};
const PAGE: usize = 25;
/// A request can have 25 MB, and base64 makes a file a third larger.
const MOST: usize = 18 << 20;

pub struct DocuSign;

fn wrong(a: &Answer) -> Trouble {
    let v = a.json();
    match v["errorCode"].as_str().unwrap_or_default() {
        "ENVELOPE_DOES_NOT_EXIST" | "ENVELOPE_NOT_IN_FOLDER" => Trouble::Gone,
        "USER_LACKS_PERMISSIONS" | "USER_NOT_ENVELOPE_SENDER" | "USER_DOES_NOT_BELONG_TO_SPECIFIED_ACCOUNT" => Trouble::Denied,
        "HOURLY_APIINVOCATION_LIMIT_EXCEEDED" | "BURST_APIINVOCATION_LIMIT_EXCEEDED" => Trouble::Busy(60),
        "ENVELOPE_ALLOWANCE_EXCEEDED" => Trouble::other("Your DocuSign plan has no more documents left for now."),
        "INVALID_EMAIL_ADDRESS_FOR_RECIPIENT" => Trouble::other("DocuSign does not take one of the email addresses."),
        "UNABLE_TO_CONVERT_DOCUMENT" | "UNABLE_TO_LOAD_DOCUMENT" | "PDF_VALIDATION_FAILED" => Trouble::other("DocuSign cannot read this document."),
        _ => plain(a),
    }
}
fn good(a: Answer) -> Res<Value> {
    if a.ok() { Ok(a.json()) } else { Err(wrong(&a)) }
}
/// Everything about an account lies on the host that DocuSign named when the person signed in.
fn base(c: &Client) -> Res<String> {
    let person = c.cloud.account(c.account).map_err(|e| Trouble::other(e.to_string()))?.person;
    let mut p = person.splitn(3, '|').skip(1);
    match (p.next(), p.next()) {
        (Some(id), Some(host)) => Ok(format!("{host}/restapi/v2.1/accounts/{}", enc(id))),
        _ => Err(Trouble::SignIn),
    }
}
fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().into()
}
fn sent(v: &Value) -> Sent {
    let stage = match v["status"].as_str().unwrap_or_default() {
        "created" => Stage::Draft,
        "completed" => Stage::Done,
        "declined" => Stage::Declined,
        "voided" if v["voidedReason"].as_str().is_some_and(|r| r.contains("expired")) => Stage::Expired,
        "voided" | "deleted" => Stage::Cancelled,
        "timedout" => Stage::Expired,
        _ => Stage::Waiting,
    };
    let r = &v["recipients"];
    let mut people = [("signers", true), ("carbonCopies", false)].iter().flat_map(|(k, signs)| r[*k].as_array().into_iter().flatten().map(move |p| (p, *signs))).collect::<Vec<_>>();
    people.sort_by_key(|(p, _)| text(&p["recipientId"]).parse::<u32>().unwrap_or(u32::MAX));
    let why = people.iter().find_map(|(p, _)| p["declinedReason"].as_str()).or(v["voidedReason"].as_str()).filter(|w| !w.is_empty());
    Sent {
        id: text(&v["envelopeId"]),
        subject: text(&v["emailSubject"]),
        stage,
        when: ["completedDateTime", "sentDateTime", "createdDateTime"].iter().find_map(|k| v[*k].as_str()).map(Into::into),
        why: why.map(Into::into),
        people: people
            .iter()
            .map(|(p, signs)| {
                let (doing, when) = match p["status"].as_str().unwrap_or_default() {
                    _ if !signs => (Doing::Copy, &Value::Null),
                    "completed" | "signed" | "autoresponded" => (Doing::Signed, &p["signedDateTime"]),
                    "declined" => (Doing::Declined, &p["declinedDateTime"]),
                    "delivered" => (Doing::Seen, &p["deliveredDateTime"]),
                    "sent" => (Doing::Asked, &p["sentDateTime"]),
                    "created" => (Doing::Later, &Value::Null),
                    _ => (Doing::Unknown, &Value::Null),
                };
                Partner { name: text(&p["name"]), email: text(&p["email"]), doing, when: when.as_str().map(Into::into) }
            })
            .collect(),
    }
}

impl Place for DocuSign {
    fn door(&self) -> &Door {
        &DOOR
    }
    fn hosts(&self) -> &'static [&'static str] {
        &["account.docusign.com", "account-d.docusign.com", ".docusign.net"]
    }
    fn who(&self, c: &Client, _: &Tokens) -> Res<Person> {
        let v = good(c.ask(|| Ask::get(format!("https://{}/oauth/userinfo", c.place())))?)?;
        let all = v["accounts"].as_array().cloned().unwrap_or_default();
        let a = all.iter().find(|a| a["is_default"] == true || a["is_default"] == "true").or(all.first()).ok_or_else(|| Trouble::other("This person has no DocuSign account to send from, so nothing was connected."))?;
        let host = text(&a["base_uri"]);
        let known = super::net::host(&host).is_some_and(|h| h.ends_with(".docusign.net")) && host.starts_with("https://");
        if !known || text(&a["account_id"]).is_empty() {
            return Err(Trouble::other("DocuSign did not say where the account is, so nothing was connected."));
        }
        let name = [&v["email"], &v["name"]].iter().find_map(|v| v.as_str()).unwrap_or("DocuSign account").to_string();
        Ok(Person { id: format!("{}|{}|{}", text(&v["sub"]), text(&a["account_id"]), host.trim_end_matches('/')), name })
    }
}
impl Desk for DocuSign {
    fn message(&self) -> bool {
        true
    }
    fn draft(&self, c: &Client, l: &Letter, name: &str, data: &Arc<Vec<u8>>) -> Res<String> {
        if data.len() > MOST {
            return Err(Trouble::other("This document is too large for DocuSign, which takes about 18 MB at once. Make it smaller first."));
        }
        let base = base(c)?;
        let tabs = |i: usize, kind: MarkKind| {
            let of = l.marks.iter().filter(|m| m.person == i && m.kind == kind);
            of.map(|m| {
                // The small shifts are those that DocuSign recommends, so that the field lies where it was put.
                let (dx, dy) = if matches!(kind, MarkKind::Signature | MarkKind::Initials) { (1.0, -7.0) } else { (-3.0, -2.0) };
                let mut t = json!({ "documentId": "1", "pageNumber": (m.page + 1).to_string(), "xPosition": format!("{:.0}", (m.x + dx).max(0.0)), "yPosition": format!("{:.0}", (m.y + dy).max(0.0)) });
                if kind == MarkKind::Text {
                    (t["width"], t["height"], t["required"]) = (json!(format!("{:.0}", m.w)), json!(format!("{:.0}", m.h)), json!("true"));
                }
                t
            })
            .collect::<Vec<_>>()
        };
        let one = |i: usize| json!({ "recipientId": (i + 1).to_string(), "routingOrder": l.turn(i).to_string(), "name": l.people[i].name, "email": l.people[i].email });
        let signers = (0..l.people.len()).filter(|i| l.people[*i].signs).map(|i| {
            let mut p = one(i);
            p["tabs"] = json!({ "signHereTabs": tabs(i, MarkKind::Signature), "initialHereTabs": tabs(i, MarkKind::Initials), "dateSignedTabs": tabs(i, MarkKind::Date), "textTabs": tabs(i, MarkKind::Text) });
            p
        });
        let copies = (0..l.people.len()).filter(|i| !l.people[*i].signs).map(one).collect::<Vec<_>>();
        let body = json!({
            "status": "created",
            "emailSubject": l.subject,
            "emailBlurb": l.message,
            "documents": [{ "documentId": "1", "name": name, "fileExtension": "pdf", "documentBase64": BASE64_STANDARD.encode(&**data) }],
            "recipients": { "signers": signers.collect::<Vec<_>>(), "carbonCopies": copies },
        });
        // Making the same draft twice after a break tells nobody anything, so that this may be stopped at any time.
        let v = good(c.ask(|| Ask::post(format!("{base}/envelopes")).json(&body).counts())?)?;
        v["envelopeId"].as_str().filter(|s| !s.is_empty()).map(Into::into).ok_or_else(|| Trouble::other("DocuSign did not take the document."))
    }
    fn send(&self, c: &Client, _: &Letter, id: &str) -> Res<()> {
        let url = format!("{}/envelopes/{}", base(c)?, enc(id));
        good(c.ask(|| Ask::put(&url).json(&json!({ "status": "sent" })).commits())?).map(drop)
    }
    fn discard(&self, c: &Client, id: &str) -> Res<()> {
        let url = format!("{}/folders/recyclebin", base(c)?);
        good(c.ask(|| Ask::put(&url).json(&json!({ "envelopeIds": [id] })).again())?).map(drop)
    }
    fn list(&self, c: &Client, next: Option<&str>) -> Res<(Vec<Sent>, Option<String>)> {
        let at = next.and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        let from = (chrono::Utc::now() - chrono::Duration::days(180)).format("%Y-%m-%dT%H:%M:%SZ").to_string();
        let v = good(c.ask(|| Ask::get(format!("{}/envelopes?from_date={}&status=sent,delivered,signed,completed,declined,voided,timedout&user_filter=sender&include=recipients&order_by=sent&order=desc&count={PAGE}&start_position={at}", base(c).unwrap_or_default(), enc(&from))))?)?;
        let all = v["envelopes"].as_array().into_iter().flatten().map(sent).collect();
        let more = v["nextUri"].as_str().is_some_and(|n| !n.is_empty());
        Ok((all, more.then(|| (at + PAGE).to_string())))
    }
    fn look(&self, c: &Client, id: &str) -> Res<Sent> {
        let url = format!("{}/envelopes/{}?include=recipients", base(c)?, enc(id));
        Ok(sent(&good(c.ask(|| Ask::get(&url))?)?))
    }
    fn fetch(&self, c: &Client, id: &str) -> Res<Vec<u8>> {
        // All in one file, with the page that tells who signed when.
        let url = format!("{}/envelopes/{}/documents/combined?certificate=true", base(c)?, enc(id));
        c.file(|| Ask::get(&url).head("Accept", "application/pdf"))
    }
    fn cancel(&self, c: &Client, id: &str, why: &str) -> Res<()> {
        let url = format!("{}/envelopes/{}", base(c)?, enc(id));
        good(c.ask(|| Ask::put(&url).json(&json!({ "status": "voided", "voidedReason": why })).again())?).map(drop)
    }
}
