//! What Microsoft's labels and rights service leave in files is recognised. The files are made here, after Microsoft's description
//! of the entries and ISO 32000-2, not with Microsoft's programs.
mod kit;
use kit::*;

const A: &str = "2096f6a2-d2f7-48be-b329-b73aaa526e5d";
const B: &str = "da7f3a5c-0000-4a11-9c1e-0123456789ab";
fn file(f: impl FnOnce(&mut Document, &mut Dictionary)) -> Vec<u8> {
    let mut d = Document::with_version("1.7");
    let root = d.new_object_id();
    let page = d.add_object(dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => ints(&[0, 0, 612, 792]) });
    d.objects.insert(root, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![page.into()] }.into());
    let mut c = dictionary! { "Type" => "Catalog", "Pages" => root };
    f(&mut d, &mut c);
    let c = d.add_object(c);
    d.trailer.set("Root", c);
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    out
}
fn info(d: &mut Document, entries: &[(&str, &str, &str)]) {
    let mut i = Dictionary::new();
    for (id, k, v) in entries {
        i.set(format!("MSIP_Label_{id}_{k}"), lopdf::text_string(v));
    }
    let i = d.add_object(i);
    d.trailer.set("Info", i);
}
#[test]
fn labels_are_read_from_both_places() {
    let pdf = file(|d, _| info(d, &[(A, "Enabled", "true"), (A, "Name", "গোপনীয়"), (A, "SetDate", "2026-12-01T21:13:16-0800"), (A, "Method", "Privileged"), (A, "ContentBits", "5"), (A, "SiteId", "x"), (B, "Enabled", "false"), (B, "Name", "Old")]));
    let l = eng().open_bytes(pdf, None).unwrap().facts().unwrap().sensitivity;
    assert_eq!(l.len(), 1);
    assert_eq!((l[0].name.as_str(), l[0].since.as_str(), l[0].by, l[0].protected), ("গোপনীয়", "2026-12-01", "hand", false));
    assert_eq!(l[0].marks, ["header", "watermark"]);
    let xmp = format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF><rdf:Description xmlns:pdfx="http://ns.adobe.com/pdfx/1.3/" pdfx:MSIP_Label_{B}_Enabled="True" pdfx:MSIP_Label_{B}_Method='Standard'><pdfx:MSIP_Label_{B}_Name>R&amp;D &lt;inside&gt;</pdfx:MSIP_Label_{B}_Name>
        <pdfx:MSIP_Label_{B}_ContentBits>8</pdfx:MSIP_Label_{B}_ContentBits><pdfx:MSIP_Label_{A}_Name>No word on whether it counts</pdfx:MSIP_Label_{A}_Name></rdf:Description></rdf:RDF></x:xmpmeta>"#);
    let pdf = file(|d, c| c.set("Metadata", d.add_object(Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, xmp.into_bytes()))));
    let l = eng().open_bytes(pdf, None).unwrap().facts().unwrap().sensitivity;
    assert_eq!(l.len(), 1);
    assert_eq!((l[0].name.as_str(), l[0].since.as_str(), l[0].by, l[0].protected), ("R&D <inside>", "", "rule", true));
    assert!(eng().open_bytes(file(|_, _| ()), None).unwrap().facts().unwrap().sensitivity.is_empty());
}
#[test]
fn odd_entries_do_no_harm() {
    let pdf = file(|d, c| {
        info(d, &[("short", "Enabled", "true"), (A, "Enabled", "true"), (A, "SetDate", "২০২৬-১২-০১"), (A, "ContentBits", "-1")]);
        let x = format!("<a MSIP_Label_{A}_Name <b MSIP_Label_{A}_Name= MSIP_Label_{A}_Name=\" MSIP_Label_");
        c.set("Metadata", d.add_object(Stream::new(dictionary! {}, x.into_bytes())));
    });
    let l = eng().open_bytes(pdf, None).unwrap().facts().unwrap().sensitivity;
    assert_eq!((l.len(), l[0].since.as_str(), l[0].protected), (1, "", false));
}
#[test]
fn a_cover_and_a_protected_file_are_known() {
    let cover = file(|d, c| {
        let s = d.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"locked".to_vec()));
        let ep = dictionary! { "Type" => "EncryptedPayload", "Subtype" => "MicrosoftIRMServices", "Version" => lopdf::text_string("2") };
        let spec = d.add_object(dictionary! { "Type" => "Filespec", "F" => lopdf::text_string("a.pdf"), "EF" => dictionary! { "F" => s }, "AFRelationship" => "EncryptedPayload", "EP" => ep });
        c.set("AF", vec![spec.into()]);
        c.set("Names", dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![lopdf::text_string("a.pdf"), spec.into()] } });
        c.set("Collection", dictionary! { "Type" => "Collection", "View" => "H" });
    });
    assert_eq!(eng().open_bytes(cover, None).unwrap().cover_of().unwrap().as_deref(), Some("MicrosoftIRMServices"));
    assert_eq!(eng().open_bytes(file(|_, _| ()), None).unwrap().cover_of().unwrap(), None);
    let locked = file(|d, _| {
        let e = d.add_object(dictionary! { "Filter" => "MicrosoftIRMServices", "V" => 1 });
        d.trailer.set("Encrypt", e);
        d.trailer.set("ID", vec![lopdf::Object::string_literal("a"), lopdf::Object::string_literal("a")]);
    });
    for bad in [locked, b".pfile\0\0 something".to_vec()] {
        let e = eng().open_bytes(bad, None).err().unwrap().to_string();
        assert!(e.contains("Microsoft's rights service"), "{e}");
    }
    assert!(eng().open_bytes(b"nothing".to_vec(), None).err().unwrap().to_string().contains("damaged"));
}
