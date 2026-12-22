//! Puts into the file what is needed to check its signatures later: the certificates, and proof that they were not withdrawn
//! (the document security store of ISO 32000-2, 12.8.4.3, which PAdES builds on).
use crate::append::append;
use crate::chain::Own;
use crate::check::State;
use crate::file::{dict, get, list};
use crate::withdrawn::{self, Evidence};
use crate::{replace_file, Doc, Engine};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;
use sha1::{Digest, Sha1};
use std::path::Path;
use std::rc::Rc;

/// A certificate whose issuer can be asked whether it was withdrawn.
#[derive(Serialize, Clone, Debug)]
pub struct Question {
    /// The digest of the certificate.
    pub id: String,
    /// Whose certificate it is.
    pub about: String,
    /// The addresses, in the order in which they are asked until one answers.
    pub servers: Vec<String>,
    /// Why nobody can be asked. Empty if somebody can.
    pub why: String,
    /// This computer trusts whoever stands behind the certificate.
    pub trusted: bool,
}
/// What the file would hold for checking its signatures later.
#[derive(Serialize, Clone, Debug, Default)]
pub struct Proof {
    pub signatures: usize,
    /// Certificates, lists and answers that would be added.
    pub new: usize,
    /// Whose certificates have no proof.
    pub missing: Vec<String>,
    /// Signatures without anything that shows when they were made.
    pub untimed: Vec<String>,
}

const DAMAGED: &str = "The proof for signatures in this file is damaged, so nothing can be added to it.";

/// The certificates, lists and answers that lie in the file for checking its signatures. None of it is checked yet.
pub(crate) fn kept(d: &Document) -> (Vec<Vec<u8>>, Vec<Evidence>) {
    let Some(store) = d.catalog().ok().and_then(|c| dict(d, c, "DSS")) else { return (vec![], vec![]) };
    let data = |o: &Object| d.dereference(o).ok()?.1.as_stream().ok().and_then(plain);
    let mut all = [vec![], vec![], vec![]];
    let mut take = |x: &Dictionary, keys: [&str; 3]| {
        for (k, into) in keys.iter().zip(&mut all) {
            for b in list(d, x, k).iter().filter_map(data) {
                if into.len() < 500 && !into.contains(&b) {
                    into.push(b);
                }
            }
        }
    };
    take(store, ["Certs", "CRLs", "OCSPs"]);
    for (_, v) in dict(d, store, "VRI").iter().flat_map(|v| v.iter()) {
        if let Ok(x) = d.dereference(v).and_then(|v| v.1.as_dict()) {
            take(x, ["Cert", "CRL", "OCSP"]);
        }
    }
    let [certs, lists, answers] = all;
    let proof = lists.iter().filter_map(|b| Evidence::list(b)).chain(answers.iter().filter_map(|b| Evidence::answer(b))).collect();
    (certs, proof)
}
fn plain(s: &Stream) -> Option<Vec<u8>> {
    if s.dict.has(b"Filter") { s.decompressed_content().ok() } else { Some(s.content.clone()) }
}

impl Doc {
    /// For which certificates it is not known whether they were withdrawn, and who could be asked.
    pub fn questions(&mut self, own: &[Own]) -> Result<Vec<Question>> {
        let now = chrono::Utc::now().timestamp();
        let mut out: Vec<Question> = vec![];
        for o in self.examine(own)?.into_iter().flat_map(|v| v.1.open) {
            let id = crate::ids::fingerprint(&o.cert.der);
            if let Some(q) = out.iter_mut().find(|q| q.id == id) {
                q.trusted |= o.trusted;
                continue;
            }
            let (ask, lists) = o.cert.asks();
            let servers = [ask, lists].concat();
            let why = if servers.is_empty() {
                "It does not say who could be asked."
            } else if o.issuer.is_none() {
                "The certificate of its issuer is missing, and without that no answer can be checked."
            } else if now > o.cert.life().1 {
                "It has expired, and nobody has to tell any more whether such certificates were withdrawn."
            } else {
                ""
            };
            out.push(Question { id, about: o.cert.name(), servers, why: why.into(), trusted: o.trusted });
        }
        Ok(out)
    }
    /// Asks the servers that a certificate names whether it was withdrawn. They get to see the number of the certificate and
    /// nothing of the document. The answer is kept until the document is closed.
    pub fn ask_withdrawn(&mut self, own: &[Own], id: &str) -> Result<()> {
        let open = self.examine(own)?.into_iter().flat_map(|v| v.1.open).find(|o| crate::ids::fingerprint(&o.cert.der) == id);
        let Some(o) = open else { return Ok(()) };
        let issuer = o.issuer.context("The certificate of the issuer is missing.")?;
        let (ask, lists) = o.cert.asks();
        let mut why = vec![];
        for (url, is_list) in ask.iter().map(|u| (u, false)).chain(lists.iter().map(|u| (u, true))) {
            match withdrawn::ask(url, is_list, &o.cert, &issuer) {
                Ok(e) => {
                    self.answers.push(Rc::new(e));
                    return Ok(());
                }
                Err(e) => why.push(format!("{url}: {e:#}")),
            }
        }
        bail!("{}", if why.is_empty() { "The certificate does not say who could be asked.".into() } else { why.join("\n") })
    }

    /// What `add_proof` would add, and what would still be missing.
    pub fn proof(&mut self, own: &[Own]) -> Result<Proof> {
        let bytes = self.to_bytes()?;
        let d = crate::append::load(&bytes, &self.password())?;
        let all = self.examine(own)?;
        let mut p = Proof { signatures: all.len(), ..Proof::default() };
        let mut new: Vec<Vec<u8>> = vec![];
        let held = stored(&d);
        for (v, b) in &all {
            for bytes in b.certs.iter().chain(b.proof.iter().map(|e| &e.der)) {
                if !held.contains(bytes) && !new.contains(bytes) {
                    new.push(bytes.clone());
                }
            }
            for o in &b.open {
                let n = o.cert.name();
                if !p.missing.contains(&n) {
                    p.missing.push(n);
                }
            }
            if !b.timed && !v.stamp && !b.certs.is_empty() {
                p.untimed.push(b.name.clone());
            }
        }
        p.new = new.len();
        Ok(p)
    }
    /// Adds the certificates and what their issuers said, behind the end of the file, and saves it at `path`. From then on,
    /// this document is that file.
    pub fn add_proof(&mut self, own: &[Own], path: &Path) -> Result<()> {
        self.ready(true)?;
        let all = self.examine(own)?;
        if all.is_empty() {
            bail!("This document has no signatures.");
        }
        if all.iter().any(|(v, _)| v.state == State::Bad) {
            bail!("A signature in this document is not valid. Proof about its certificate would not change that.");
        }
        let password = self.password();
        let (out, _) = append(&self.to_bytes()?, &password, |d| store(d, &all.iter().map(|a| &a.1).collect::<Vec<_>>()))?;
        // Trust only what a fresh look at the finished file finds.
        let e = Engine { p: self.p, fonts: self.fonts.clone() };
        let mut new = e.open_bytes(out.clone(), (!password.is_empty()).then_some(&password[..])).context("The file with the proof did not open again, so it was not saved.")?;
        let states = |v: Vec<crate::SignatureView>| v.into_iter().map(|v| (v.field, v.state)).collect::<Vec<_>>();
        if states(new.check_signatures(own)?) != states(all.into_iter().map(|a| a.0).collect()) {
            bail!("The signatures would not have stayed as they are, so nothing was saved.");
        }
        replace_file(path, &out)?;
        new.path = Some(path.to_owned());
        new.answers = std::mem::take(&mut self.answers);
        new.author = std::mem::take(&mut self.author);
        *self = new;
        Ok(())
    }
}

/// Everything in the store, as it is.
fn stored(d: &Document) -> Vec<Vec<u8>> {
    let Some(x) = d.catalog().ok().and_then(|c| dict(d, c, "DSS")) else { return vec![] };
    ["Certs", "CRLs", "OCSPs"].iter().flat_map(|k| list(d, x, k)).filter_map(|o| plain(d.dereference(&o).ok()?.1.as_stream().ok()?)).collect()
}
fn store(d: &mut Document, all: &[&crate::check::Basis]) -> Result<()> {
    let mut x = dict(d, d.catalog()?, "DSS").cloned().unwrap_or_else(|| dictionary! { "Type" => "DSS" });
    let mut each = dict(d, &x, "VRI").cloned().unwrap_or_default();
    let mut lists: Vec<Vec<Object>> = vec![];
    let mut known: Vec<(Vec<u8>, ObjectId)> = vec![];
    for k in ["Certs", "CRLs", "OCSPs"] {
        let old = list(d, &x, k);
        for o in &old {
            let s = d.dereference(o).ok().and_then(|o| Some((o.0?, plain(o.1.as_stream().ok()?)?))).context(DAMAGED)?;
            known.push((s.1, s.0));
        }
        lists.push(old);
    }
    let mut put = |d: &mut Document, kind: usize, data: &[u8]| -> Object {
        if let Some((_, id)) = known.iter().find(|k| k.0 == data) {
            return (*id).into();
        }
        let mut s = Stream::new(Dictionary::new(), data.to_vec());
        let _ = s.compress();
        let id = d.add_object(s);
        known.push((data.to_vec(), id));
        lists[kind].push(id.into());
        id.into()
    };
    let now = chrono::Utc::now().format("D:%Y%m%d%H%M%SZ").to_string();
    for b in all.iter().filter(|b| !b.certs.is_empty()) {
        let mut mine = [vec![], vec![], vec![]];
        for (kind, data) in b.certs.iter().map(|c| (0, c)).chain(b.proof.iter().map(|e| (if e.is_list() { 1 } else { 2 }, &e.der))) {
            let o = put(d, kind, data);
            if !mine[kind].contains(&o) {
                mine[kind].push(o);
            }
        }
        let mut v = dictionary! { "Type" => "VRI", "TU" => text_string(&now) };
        for (k, l) in ["Cert", "CRL", "OCSP"].into_iter().zip(mine) {
            if !l.is_empty() {
                v.set(k, l);
            }
        }
        let name = Sha1::digest(&b.contents).iter().map(|b| format!("{b:02X}")).collect::<String>();
        // What was there may know more.
        let more = |k: &str| get(d, &v, k).and_then(|l| l.as_array().ok()).map_or(0, Vec::len);
        let old = dict(d, &each, &name).map(|o| ["Cert", "CRL", "OCSP"].map(|k| list(d, o, k).len()));
        if old.is_none_or(|o| ["Cert", "CRL", "OCSP"].iter().zip(o).any(|(k, n)| more(k) > n)) {
            let v = d.add_object(v);
            each.set(name, v);
        }
    }
    for (k, l) in ["Certs", "CRLs", "OCSPs"].into_iter().zip(lists) {
        if !l.is_empty() {
            x.set(k, l);
        }
    }
    x.set("VRI", each);
    let x = d.add_object(x);
    d.catalog_mut()?.set("DSS", x);
    Ok(())
}
