//! Fillable form fields.
use crate::{annots::annot_dict, ffi::*, read_wide, wide, Doc, Engine, Rect, Restyle};
use anyhow::{bail, Result};
use lopdf::{dictionary, Dictionary, Object, Stream};
use serde::Serialize;
use std::ffi::c_int;

#[derive(Serialize, Debug, Clone)]
pub struct Field {
    pub id: usize,
    /// text, checkbox, radio, combo, list, button or signature
    pub kind: String,
    pub name: String,
    pub hint: String,
    pub value: String,
    pub checked: bool,
    pub options: Vec<String>,
    /// A combo box that also takes text that is not among the options.
    pub custom: bool,
    pub multiline: bool,
    pub readonly: bool,
    /// The most characters a text field takes.
    pub max_len: Option<usize>,
    pub rect: Rect,
}

impl Doc {
    pub fn fields(&mut self, page: usize) -> Result<Vec<Field>> {
        let geo = self.geo(page)?;
        let h = self.raw.page(page)?;
        let (p, form) = (self.p, self.raw.form);
        let mut out = vec![];
        unsafe {
            for id in 0..p.FPDFPage_GetAnnotCount(h) {
                let a = p.FPDFPage_GetAnnot(h, id);
                if p.FPDFAnnot_GetSubtype(a) == FPDF_ANNOT_WIDGET as i32 && p.FPDFAnnot_GetFlags(a) & 2 == 0 {
                    let kind = match p.FPDFAnnot_GetFormFieldType(form, a) as u32 {
                        FPDF_FORMFIELD_PUSHBUTTON => "button",
                        FPDF_FORMFIELD_CHECKBOX => "checkbox",
                        FPDF_FORMFIELD_RADIOBUTTON => "radio",
                        FPDF_FORMFIELD_COMBOBOX => "combo",
                        FPDF_FORMFIELD_LISTBOX => "list",
                        FPDF_FORMFIELD_TEXTFIELD => "text",
                        FPDF_FORMFIELD_SIGNATURE => "signature",
                        _ => "",
                    };
                    let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                    p.FPDFAnnot_GetRect(a, &mut r);
                    let flags = p.FPDFAnnot_GetFormFieldFlags(form, a);
                    if !kind.is_empty() {
                        let options: Vec<String> = (0..p.FPDFAnnot_GetOptionCount(form, a)).map(|i| read_wide(|b, n| p.FPDFAnnot_GetOptionLabel(form, a, i, b, n as _) as u64)).collect();
                        // The stored value of a choice can differ from what is shown.
                        let chosen = (0..options.len()).find(|&i| p.FPDFAnnot_IsOptionSelected(form, a, i as c_int) != 0);
                        out.push(Field {
                            id: id as usize,
                            kind: kind.into(),
                            name: read_wide(|b, n| p.FPDFAnnot_GetFormFieldName(form, a, b, n as _) as u64),
                            hint: read_wide(|b, n| p.FPDFAnnot_GetFormFieldAlternateName(form, a, b, n as _) as u64),
                            value: chosen.map_or_else(|| read_wide(|b, n| p.FPDFAnnot_GetFormFieldValue(form, a, b, n as _) as u64).replace("\r\n", "\n").replace('\r', "\n"), |i| options[i].clone()),
                            checked: p.FPDFAnnot_IsChecked(form, a) != 0,
                            options,
                            custom: kind == "combo" && flags & (1 << 18) != 0,
                            multiline: kind == "text" && flags & (1 << 12) != 0,
                            readonly: flags & 1 != 0,
                            max_len: {
                                let mut n = 0.0;
                                (kind == "text" && p.FPDFAnnot_GetNumberValue(a, c"MaxLen".as_ptr(), &mut n) != 0 && n > 0.0).then_some(n as usize)
                            },
                            rect: geo.view_rect(r.left, r.bottom, r.right, r.top),
                        });
                    }
                }
                p.FPDFPage_CloseAnnot(a);
            }
        }
        Ok(out)
    }

    /// Fills a field the way a person would: focus it, replace what is there, and leave it.
    pub fn set_field(&mut self, page: usize, id: usize, value: &str) -> Result<()> {
        let Some(f) = self.fields(page)?.into_iter().find(|f| f.id == id) else { bail!("That form field is no longer there.") };
        if f.readonly {
            bail!("This form field is read-only.");
        }
        if let Some(n) = f.max_len.filter(|&n| value.encode_utf16().count() > n) {
            bail!("This field takes at most {n} characters.");
        }
        if matches!(f.kind.as_str(), "combo" | "list") && !f.custom && !value.is_empty() && !f.options.iter().any(|o| o == value) {
            bail!("That choice is not in the list.");
        }
        self.change("Fill in form", crate::lock::FILL, |d| {
            let geo = d.geo(page)?;
            let h = d.raw.page(page)?;
            let (p, form) = (d.p, d.raw.form);
            unsafe {
                let a = p.FPDFPage_GetAnnot(h, id as c_int);
                match f.kind.as_str() {
                    "checkbox" | "radio" => {
                        if (value == "true") != f.checked {
                            let (x, y) = geo.page(f.rect.x + f.rect.w / 2.0, f.rect.y + f.rect.h / 2.0);
                            p.FORM_OnMouseMove(form, h, 0, x as f64, y as f64);
                            p.FORM_OnLButtonDown(form, h, 0, x as f64, y as f64);
                            p.FORM_OnLButtonUp(form, h, 0, x as f64, y as f64);
                        }
                    }
                    _ => {
                        p.FORM_SetFocusedAnnot(form, a);
                        let pick = f.options.iter().position(|o| o == value);
                        if f.kind == "text" || f.custom && pick.is_none() {
                            p.FORM_SelectAllText(form, h);
                            p.FORM_ReplaceSelection(form, h, wide(value).as_ptr());
                        } else {
                            for i in (0..f.options.len()).filter(|&i| f.kind == "list" && Some(i) != pick) {
                                p.FORM_SetIndexSelected(form, h, i as c_int, 0);
                            }
                            if let Some(i) = pick {
                                p.FORM_SetIndexSelected(form, h, i as c_int, 1);
                            }
                        }
                    }
                }
                p.FORM_ForceToKillFocus(form);
                p.FPDFPage_CloseAnnot(a);
            }
            let now = d.fields(page)?.into_iter().find(|f| f.id == id);
            let ok = now.is_some_and(|n| match f.kind.as_str() {
                "checkbox" | "radio" => n.checked == (value == "true"),
                _ => n.value.trim_end() == value.replace('\r', "").trim_end(),
            });
            if !ok {
                bail!("This form field did not accept that value.");
            }
            if matches!(f.kind.as_str(), "text" | "combo") && !value.chars().all(simple) {
                d.draw_value(page, &f, value)?;
            }
            if unsafe { d.p.FPDF_GetFormType(d.raw.doc) } >= 2 {
                // Types 2 and 3 have an XFA copy.
                // The second copy of the form, which Adobe programs would show instead of the new values.
                d.surgery(|l| {
                    let form = l.catalog()?.get(b"AcroForm")?.clone();
                    match form {
                        Object::Reference(id) => l.get_dictionary_mut(id)?.remove(b"XFA"),
                        _ => l.catalog_mut()?.get_mut(b"AcroForm")?.as_dict_mut()?.remove(b"XFA"),
                    };
                    Ok(())
                })?;
            }
            Ok(())
        })
    }

    /// PDFium shows only letters of a few scripts in fields, and does not store the fonts for them.
    /// This draws the value with shaped text and embedded fonts.
    fn draw_value(&mut self, page: usize, f: &Field, value: &str) -> Result<()> {
        let h = self.raw.page(page)?;
        let (p, form) = (self.p, self.raw.form);
        let (mut size, mut c, mut r) = (0.0, (0, 0, 0), FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 });
        unsafe {
            let a = p.FPDFPage_GetAnnot(h, f.id as c_int);
            p.FPDFAnnot_GetFontSize(form, a, &mut size);
            p.FPDFAnnot_GetFontColor(form, a, &mut c.0, &mut c.1, &mut c.2);
            p.FPDFAnnot_GetRect(a, &mut r);
            p.FPDFPage_CloseAnnot(a);
        }
        let (w, h) = (r.right - r.left, r.top - r.bottom);
        let room = (w - 4.0).max(1.0);
        let auto = size < 0.5;
        if auto {
            size = if f.multiline { 11.0 } else { (h * 0.62).clamp(4.0, 12.0) };
        }
        let e = Engine { p, fonts: self.fonts.clone() };
        let look = crate::fonts::Look { family: "Helvetica".into(), ..Default::default() };
        let first = self.fonts.pick(&look)?;
        let family = value.chars().find(|&c| !simple(c)).and_then(|c| self.fonts.for_char(first, c, &look)).map(|f| self.fonts.family_of(f));
        let (mut t, used) = loop {
            let mut t = e.blank(w.max(1.0), h.max(1.0))?;
            let y = if f.multiline { 1.0 } else { h / 2.0 - 0.65 * size };
            let style = Restyle { family: family.clone(), size: Some(size), color: Some([c.0 as u8, c.1 as u8, c.2 as u8]), ..Default::default() };
            t.add_text(0, 2.0, y, f.multiline.then_some(room), value, &style)?;
            let used = t.blocks(0)?.iter().map(|b| b.rect).reduce(Rect::union).unwrap_or_default();
            let fits = if f.multiline { used.y + used.h <= h } else { used.w <= room };
            if !auto || size <= 4.0 || fits {
                break (t, used);
            }
            size -= 0.5;
        };
        let bytes = t.to_bytes()?;
        self.surgery(|d| {
            let mut from = lopdf::Document::load_mem(&bytes)?;
            from.renumber_objects_with(d.max_id + 1);
            let src = from.page_iter().next().unwrap_or_default();
            let content = from.get_page_content(src);
            let res = from.get_dictionary(src)?.get(b"Resources").cloned().unwrap_or(Dictionary::new().into());
            d.max_id = from.max_id.max(d.max_id);
            d.objects.append(&mut from.objects);

            let me = annot_dict(d, page, f.id)?.clone();
            let side = inherited(d, &me, b"Q").and_then(|q| q.as_i64().ok()).unwrap_or(0);
            let dx = [0.0, (w - used.w) / 2.0 - used.x, w - 2.0 - used.w - used.x][side.clamp(0, 2) as usize].max(0.0);
            let data = [format!("/Tx BMC q 1 1 {:.2} {:.2} re W n 1 0 0 1 {dx:.2} 0 cm\n", w - 2.0, h - 2.0).as_bytes(), &content, b"\nQ EMC"].concat();
            let bbox: Vec<Object> = [0.0, 0.0, w, h].map(|v| Object::Real(v.into())).to_vec();
            let ap = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => bbox, "Resources" => res }, data));
            annot_dict(d, page, f.id)?.set("AP", dictionary! { "N" => ap });
            // The other places that show the same field.
            if let (false, Ok(up)) = (me.has(b"T"), me.get(b"Parent").and_then(Object::as_reference)) {
                let kids: Vec<_> = d.get_dictionary(up)?.get(b"Kids")?.as_array()?.iter().filter_map(|k| k.as_reference().ok()).collect();
                for k in kids {
                    d.get_dictionary_mut(k)?.set("AP", dictionary! { "N" => ap });
                }
            }
            Ok(())
        })
    }
}

/// Characters that every viewer can show in the usual form fonts.
fn simple(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\t' | ' '..='~' | '\u{a0}'..='ÿ') || "€‚ƒ„…†‡ˆ‰Š‹ŒŽ‘’“”•–—˜™š›œžŸ".contains(c)
}

pub(crate) fn inherited(d: &lopdf::Document, a: &Dictionary, key: &[u8]) -> Option<Object> {
    let mut at = a;
    for _ in 0..32 {
        if let Ok(v) = at.get(key) {
            return Some(v.clone());
        }
        at = d.get_dictionary(at.get(b"Parent").ok()?.as_reference().ok()?).ok()?;
    }
    let form = d.dereference(d.catalog().ok()?.get(b"AcroForm").ok()?).ok()?.1.as_dict().ok()?;
    form.get(key).ok().cloned()
}
