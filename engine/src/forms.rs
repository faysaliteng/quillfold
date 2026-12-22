//! Fillable form fields.
use crate::{design, ffi::*, fields, formdata, paint, read_wide, sums, wide, Doc, Rect};
use anyhow::{bail, Context, Result};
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
    /// A list in which more than one can be chosen. The value has a line for each.
    pub several: bool,
    pub multiline: bool,
    pub readonly: bool,
    pub required: bool,
    /// What is typed must not be seen, nor kept anywhere.
    pub password: bool,
    /// The most characters a text field takes.
    pub max_len: Option<usize>,
    /// A tick box or radio button that does something else when it is clicked.
    pub acts: bool,
    pub rect: Rect,
}

impl Doc {
    pub fn fields(&mut self, page: usize) -> Result<Vec<Field>> {
        let geo = self.geo(page)?;
        let locked = self.locked_fields();
        let h = self.raw.page(page)?;
        let (p, form) = (self.p, self.raw.form);
        let mut out = vec![];
        unsafe {
            for id in 0..p.FPDFPage_GetAnnotCount(h) {
                let a = p.FPDFPage_GetAnnot(h, id);
                if p.FPDFAnnot_GetSubtype(a) == FPDF_ANNOT_WIDGET as i32 && p.FPDFAnnot_GetFlags(a) & (fields::HIDDEN | fields::NO_VIEW) as i32 == 0 {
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
                        let several = kind == "list" && flags & FPDF_FORMFLAG_CHOICE_MULTI_SELECT as i32 != 0;
                        let chosen: Vec<&str> = (0..options.len()).filter(|&i| p.FPDFAnnot_IsOptionSelected(form, a, i as c_int) != 0).map(|i| options[i].as_str()).take(if several { options.len() } else { 1 }).collect();
                        let name = read_wide(|b, n| p.FPDFAnnot_GetFormFieldName(form, a, b, n as _) as u64);
                        out.push(Field {
                            id: id as usize,
                            kind: kind.into(),
                            hint: read_wide(|b, n| p.FPDFAnnot_GetFormFieldAlternateName(form, a, b, n as _) as u64),
                            value: if chosen.is_empty() { read_wide(|b, n| p.FPDFAnnot_GetFormFieldValue(form, a, b, n as _) as u64).replace("\r\n", "\n").replace('\r', "\n") } else { chosen.join("\n") },
                            checked: p.FPDFAnnot_IsChecked(form, a) != 0,
                            options,
                            several,
                            custom: kind == "combo" && flags & (1 << 18) != 0,
                            multiline: kind == "text" && flags & (1 << 12) != 0,
                            readonly: flags & 1 != 0 || locked.contains(&name),
                            required: flags & 2 != 0,
                            password: kind == "text" && flags & (1 << 13) != 0,
                            name,
                            max_len: {
                                let mut n = 0.0;
                                (kind == "text" && p.FPDFAnnot_GetNumberValue(a, c"MaxLen".as_ptr(), &mut n) != 0 && n > 0.0).then_some(n as usize)
                            },
                            acts: matches!(kind, "checkbox" | "radio") && [c"A", c"AA"].iter().any(|k| p.FPDFAnnot_HasKey(a, k.as_ptr()) != 0),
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
        // What is in the file itself: formats, calculations, and a second copy of the form.
        let file = self.parsed().and_then(|mut d| fields::tidy(&mut d).map(|_| d)).ok();
        let node = |d: &lopdf::Document| fields::nodes(d).into_iter().find(|n| n.places.iter().any(|p| (p.page, p.at) == (page, id)));
        let known = file.as_ref().and_then(|d| node(d).map(|n| (d, n.id)));
        let typed = known.map_or(Ok(value.to_owned()), |(d, id)| sums::accept(d, id, value, false))?;
        let value = typed.as_str();
        let own = known.is_some_and(|(d, id)| sums::formatted(d, id) || matches!(f.kind.as_str(), "text" | "combo") && paint::standard(d, id));
        let sums = file.as_ref().is_some_and(|d| sums::any(d) || crate::barcode::any(d));
        if let Some(n) = f.max_len.filter(|&n| value.encode_utf16().count() > n) {
            bail!("This field takes at most {n} characters.");
        }
        let picks: Vec<&str> = if f.several { value.split('\n').collect() } else { vec![value] };
        if matches!(f.kind.as_str(), "combo" | "list") && !f.custom && !value.is_empty() && !picks.iter().all(|v| f.options.iter().any(|o| o == v)) {
            bail!("That choice is not in the list.");
        }
        // PDFium does not store that nothing is chosen any more.
        if known.is_some() && f.kind == "list" && value.is_empty() {
            return self.reform("Fill in form", crate::lock::FILL, |d, e| {
                formdata::without_copy(d)?;
                let id = node(d).map(|n| n.id).context("That form field is no longer there.")?;
                formdata::hold(d, id, None)?;
                design::settle(d, e, [id].into())
            });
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
                        let picked = |i: &usize| picks.contains(&f.options[*i].as_str());
                        let some = (0..f.options.len()).any(|i| picked(&i));
                        if f.kind == "text" || f.custom && !some {
                            p.FORM_SelectAllText(form, h);
                            p.FORM_ReplaceSelection(form, h, wide(value).as_ptr());
                        } else {
                            for i in (0..f.options.len()).filter(|i| f.kind == "list" && !picked(i)) {
                                p.FORM_SetIndexSelected(form, h, i as c_int, 0);
                            }
                            for i in (0..f.options.len()).filter(picked).take(if f.several { f.options.len() } else { 1 }) {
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
                _ if f.several => n.value.lines().all(|l| picks.contains(&l)) && picks.iter().all(|v| v.is_empty() || n.value.lines().any(|l| l == *v)),
                _ => n.value.trim_end() == value.replace('\r', "").trim_end(),
            });
            if !ok {
                bail!("This form field did not accept that value.");
            }
            // PDFium shows only letters of a few scripts in fields, does not store the fonts for them, knows no formats,
            // and draws an arrow into drop-downs that would be printed.
            let own = own || matches!(f.kind.as_str(), "text" | "combo") && !value.chars().all(|c| c.is_ascii_whitespace() || paint::code(c).is_some());
            // Types 2 and 3 have an XFA copy, which Adobe programs would show instead of the new values.
            let xfa = unsafe { d.p.FPDF_GetFormType(d.raw.doc) } >= 2;
            if own || sums || xfa {
                let e = d.maker();
                d.surgery(|l| {
                    fields::tidy(l)?;
                    let mut form = fields::form(l);
                    if form.remove(b"XFA").is_some() {
                        fields::set_form(l, form)?;
                    }
                    let me = node(l).map(|n| n.id).filter(|_| own);
                    design::settle(l, &e, me.into_iter().collect())
                })?;
            }
            Ok(())
        })
    }
}

pub(crate) fn inherited(d: &lopdf::Document, a: &lopdf::Dictionary, key: &[u8]) -> Option<lopdf::Object> {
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
