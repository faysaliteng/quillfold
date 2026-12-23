//! PDF editing engine on top of PDFium. Not thread safe: use one `Engine` from one thread.
#[allow(warnings, clippy::all)]
mod ffi;
mod access;
mod actions;
mod annots;
mod append;
mod archive;
mod arrange;
mod articles;
mod attach;
mod barcode;
mod bookmarks;
mod chain;
mod check;
mod filecheck;
mod clean;
mod cms;
mod compare;
mod cut;
mod design;
mod drawing;
mod drawn;
mod exchange;
mod compose;
mod copies;
mod export;
mod fields;
mod file;
mod flatten;
mod fonts;
mod formdata;
mod formula;
mod forms;
mod frames;
mod glyphs;
mod gradient;
mod graphics;
mod guess;
mod icc;
mod ids;
mod labels;
mod lasting;
mod layers;
mod letterforms;
mod light;
mod links;
mod looks;
mod helper;
mod incoming;
mod keep;
mod layout;
mod lock;
mod media;
mod models;
mod objects;
mod ocg;
mod order;
mod outlines;
mod ocr;
mod office;
mod ofd;
mod pages;
mod paint;
mod people;
mod places;
mod pictures;
mod portfolio;
mod print;
mod private;
mod proof;
mod props;
mod recognise;
mod redact;
mod refs;
mod report;
mod press;
mod retune;
mod safety;
mod seal;
mod sensitivity;
mod shapes;
mod show;
mod shrink;
mod sign;
mod space;
mod split;
mod standard;
mod stamps;
mod sums;
mod surgery;
mod tags;
mod tagtables;
mod tagtree;
mod talk;
mod tape;
mod text;
mod textbox;
mod thin;
mod trust;
mod typefaces;
mod typeset;
mod u3d;
mod usage;
mod walk;
mod webfont;
mod wishes;
mod withdrawn;
mod xml;
mod xmp;

pub use access::*;
pub use labels::Numerals;
pub use actions::{send, Action, Letter, Unrun};
pub use annots::*;
pub use archive::{Copy as ArchiveCopy, Note as ArchiveNote};
pub use articles::*;
pub use attach::*;
pub use barcode::Barcode;
pub use bookmarks::*;
pub use chain::{certificate_details, Details, Own};
pub use check::*;
pub use filecheck::*;
pub use clean::{Hidden, HIDDEN_KINDS};
pub use compare::*;
pub use copies::CopiedNotes;
pub use design::*;
pub use exchange::*;
pub use fonts::FontStore;
pub use fields::set_field_tint;
pub use formdata::*;
pub use forms::*;
pub use frames::*;
pub use gradient::Paint;
pub use ids::{fingerprint, read_certificate, DigitalId, NewId, Person};
pub use links::*;
pub use looks::*;
pub use lock::{Protection, Rights};
pub use objects::*;
pub use ocg::{Layer, LayerChange};
pub use people::{cannot_receive, NEED_ID};
pub use media::*;
pub use models::*;
pub use outlines::*;
pub use compose::{read_text, Paper, Source};
pub use export::*;
pub use helper::Helper;
pub use incoming::*;
pub use lasting::*;
pub use keep::Copy;
pub use layout::*;
pub use ocr::*;
pub use pictures::{PictureInfo, Tiff};
pub use press::{Place as PressPlace, PressRemark, HAIR};
pub use places::Named;
pub use portfolio::*;
pub use print::*;
pub use private::*;
pub use proof::*;
pub use props::*;
pub use refs::*;
pub use report::*;
pub use safety::*;
pub use seal::*;
pub use shapes::{Copied, Moved, Shape};
pub use show::Turn;
pub use shrink::{Fine, Level, Limits, Shrunk};
pub use space::Space;
pub use wishes::PrintWish;
pub use xml::XmlJob;
pub use sign::*;
pub use split::*;
pub use standard::{Fault, Help, Standard};
pub use stamps::*;
pub use sums::{Allowed, Calc, FieldFormat};
pub use tags::*;
pub use tagtables::{Faults, TagCell, TagTable};
pub use tagtree::*;
pub use tape::*;
pub use text::*;
pub use textbox::*;

use anyhow::{anyhow, bail, Context, Result};
use ffi::*;
use serde::{Deserialize, Serialize};
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;
use std::ffi::{c_int, c_void, CString};
use std::path::{Path, PathBuf};
use std::rc::Rc;

pub(crate) type P = &'static Pdfium;

/// A rectangle in view space: points, origin at the top left of the page as displayed.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn from_corners(a: (f32, f32), b: (f32, f32)) -> Rect {
        Rect { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
    }
    pub fn union(self, o: Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        Rect { x, y, w: (self.x + self.w).max(o.x + o.w) - x, h: (self.y + self.h).max(o.y + o.h) - y }
    }
    pub fn overlaps(self, o: Rect) -> bool {
        self.x < o.x + o.w && o.x < self.x + self.w && self.y < o.y + o.h && o.y < self.y + self.h
    }
    /// The part that both share.
    pub fn meet(self, o: Rect) -> Rect {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Rect { x, y, w: ((self.x + self.w).min(o.x + o.w) - x).max(0.0), h: ((self.y + self.h).min(o.y + o.h) - y).max(0.0) }
    }
    pub fn grow(self, d: f32) -> Rect {
        Rect { x: self.x - d, y: self.y - d, w: self.w + 2.0 * d, h: self.h + 2.0 * d }
    }
}

/// Maps between PDF user space and view space.
#[derive(Clone, Copy, Debug)]
pub struct Geo {
    l: f32,
    t: f32,
    w: f32,
    h: f32,
    rot: i32,
}

impl Geo {
    pub fn size(&self) -> (f32, f32) {
        if self.rot % 2 == 0 { (self.w, self.h) } else { (self.h, self.w) }
    }
    pub fn view(&self, x: f32, y: f32) -> (f32, f32) {
        let (u, v) = (x - self.l, self.t - y);
        match self.rot {
            0 => (u, v),
            1 => (self.h - v, u),
            2 => (self.w - u, self.h - v),
            _ => (v, self.w - u),
        }
    }
    pub fn page(&self, x: f32, y: f32) -> (f32, f32) {
        let (u, v) = match self.rot {
            0 => (x, y),
            1 => (y, self.h - x),
            2 => (self.w - x, self.h - y),
            _ => (self.w - y, x),
        };
        (u + self.l, self.t - v)
    }
    pub fn view_rect(&self, l: f32, b: f32, r: f32, t: f32) -> Rect {
        Rect::from_corners(self.view(l, b), self.view(r, t))
    }
    /// (left, bottom, right, top) in user space.
    pub fn page_rect(&self, r: Rect) -> (f32, f32, f32, f32) {
        let (a, b) = (self.page(r.x, r.y), self.page(r.x + r.w, r.y + r.h));
        (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1))
    }
}

/// What the PDFium library is called on this system.
pub const LIBRARY: &str = if cfg!(windows) {
    "pdfium.dll"
} else if cfg!(target_os = "macos") {
    "libpdfium.dylib"
} else {
    "libpdfium.so"
};

/// The library works for one thread at a time. Tests that load it wait for each other here.
#[cfg(test)]
pub(crate) fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ONE.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct Engine {
    p: P,
    fonts: Rc<FontStore>,
}

impl Engine {
    pub fn new(lib: &Path) -> Result<Engine> {
        let p: P = Box::leak(Box::new(unsafe { Pdfium::new(lib) }.with_context(|| format!("loading {}", lib.display()))?));
        unsafe { p.FPDF_InitLibrary() };
        Ok(Engine { p, fonts: Rc::new(FontStore::new()) })
    }
    pub fn fonts(&self) -> &FontStore {
        &self.fonts
    }
    pub fn open(&self, path: &Path, password: Option<&str>) -> Result<Doc> {
        let data = std::fs::read(path).with_context(|| format!("Could not read {}", path.display()))?;
        let mut d = self.open_bytes(data, password)?;
        d.path = Some(path.to_owned());
        Ok(d)
    }
    pub fn open_bytes(&self, data: Vec<u8>, password: Option<&str>) -> Result<Doc> {
        let file = Rc::new(data);
        let mut raw = match Raw::load(self.p, file.clone(), password) {
            Err(_) if people::about(&file).is_some() => bail!(NEED_ID),
            r => r?,
        };
        let (mut lock, mut rights) = (None, u32::MAX);
        if unsafe { self.p.FPDF_GetSecurityHandlerRevision(raw.doc) } >= 0 {
            // The bits of all rights are set for the owner's password.
            rights = unsafe { self.p.FPDF_GetDocPermissions(raw.doc) } as u32;
            let password = password.unwrap_or_default();
            // The owner's password also opens files that everybody can open.
            let asks = !password.is_empty() && Raw::load(self.p, file.clone(), None).is_err();
            lock = Some(Rc::new(lock::Lock::of(&file, password, asks)?));
            raw = Raw::load(self.p, Rc::new(save_as(self.p, raw.doc, FPDF_REMOVE_SECURITY)?), None)?;
        }
        raw.fresh = true;
        // Fields that still wait for a signature do not count.
        let signed = unsafe {
            (0..self.p.FPDF_GetSignatureCount(raw.doc)).any(|i| {
                let s = self.p.FPDF_GetSignatureObject(raw.doc, i);
                !s.is_null() && self.p.FPDFSignatureObj_GetContents(s, std::ptr::null_mut(), 0) > 0
            })
        };
        Ok(Doc {
            p: self.p,
            fonts: self.fonts.clone(),
            raw,
            path: None,
            name: None,
            disk_lock: lock.clone(),
            lock,
            rights,
            undo: vec![],
            redo: vec![],
            rev: 0,
            saved_rev: 0,
            next_rev: 1,
            scrub: false,
            plain_fonts: false,
            changing: false,
            start: None,
            signed,
            answers: vec![],
            locked: None,
            author: String::new(),
            disk: signed.then_some(file),
            rewrite: false,
            sample: None,
            job: None,
            work: None,
            ofd: None,
            found: None,
            packed: false,
            parts: None,
            searched: Default::default(),
            seen: ocg::Seen::default(),
        })
    }
    pub fn blank(&self, w: f32, h: f32) -> Result<Doc> {
        let bytes = unsafe {
            let h_ = self.p.FPDF_CreateNewDocument();
            let page = self.p.FPDFPage_New(h_, 0, w as f64, h as f64);
            self.p.FPDFPage_GenerateContent(page);
            self.p.FPDF_ClosePage(page);
            let b = save_bytes(self.p, h_);
            self.p.FPDF_CloseDocument(h_);
            b?
        };
        self.open_bytes(bytes, None)
    }
}

/// The error text the UI looks for to ask for a password.
pub const NEED_PASSWORD: &str = "PASSWORD_REQUIRED";
/// The error text for a change that the author of the file has not allowed.
pub const RESTRICTED: &str = "The author has protected this file against this change. Open it with the owner's password to edit it.";

type PageMap = HashMap<usize, FPDF_PAGE>;

#[repr(C)]
struct FormInfo {
    info: FPDF_FORMFILLINFO,
    pages: *const PageMap,
}

/// The PDFium handles of one loaded document.
struct Raw {
    p: P,
    doc: FPDF_DOCUMENT,
    form: FPDF_FORMHANDLE,
    pages: Box<PageMap>,
    _info: Box<FormInfo>,
    data: Rc<Vec<u8>>,
    /// `data` still is what PDFium holds. Set only after an edit that replaces the whole file.
    clean: bool,
    /// What PDFium holds, written as a file, if that has been done since the last change.
    saved: RefCell<Option<Rc<Vec<u8>>>>,
    /// The pages that are open, the one that was used last at the end.
    recent: Vec<usize>,
    /// Nothing has been changed since the file was opened.
    fresh: bool,
    /// What `light` has made of a fresh file.
    light: OnceCell<Option<Rc<Vec<u8>>>>,
    /// Another number each time that a page is let go. Handles that somebody has kept may be void then.
    round: usize,
}
fn next_round() -> usize {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
/// Pages that are kept open. Reading a page again takes longer than drawing it.
const OPEN_PAGES: usize = 24;

impl Raw {
    fn load(p: P, data: Rc<Vec<u8>>, password: Option<&str>) -> Result<Raw> {
        unsafe {
            let open = |pw: Option<&[u8]>| {
                let pw = pw.map(|s| CString::new(s).unwrap_or_default());
                p.FPDF_LoadMemDocument64(data.as_ptr() as _, data.len() as _, pw.as_ref().map_or(std::ptr::null(), |s| s.as_ptr()))
            };
            let mut doc = open(password.map(str::as_bytes));
            if doc.is_null() {
                // Files with AES-256 are locked with a tidied form of the password, which PDFium does not make itself.
                if let Some(tidy) = password.and_then(|s| stringprep::saslprep(s).ok()) {
                    doc = open(Some(&tidy.as_bytes()[..tidy.len().min(127)]));
                }
            }
            if doc.is_null() {
                match p.FPDF_GetLastError() as u32 {
                    4 => bail!(NEED_PASSWORD),
                    _ if sensitivity::rights(&data) => bail!(sensitivity::RIGHTS),
                    5 => bail!("This PDF uses a kind of encryption that is not supported."),
                    _ => bail!("This file is damaged or is not a PDF."),
                }
            }
            let pages: Box<PageMap> = Box::default();
            let mut info = Box::new(FormInfo { info: std::mem::zeroed(), pages: &*pages });
            let i = &mut info.info;
            i.version = 1;
            i.FFI_Invalidate = Some(cb_rect);
            i.FFI_OutputSelectedRect = Some(cb_rect);
            i.FFI_SetCursor = Some(cb_int);
            i.FFI_SetTimer = Some(cb_timer);
            i.FFI_KillTimer = Some(cb_int);
            i.FFI_GetLocalTime = Some(cb_time);
            i.FFI_OnChange = Some(cb_change);
            i.FFI_GetPage = Some(cb_page);
            i.FFI_GetCurrentPage = Some(cb_cur);
            i.FFI_GetRotation = Some(cb_rot);
            i.FFI_ExecuteNamedAction = Some(cb_named);
            i.FFI_SetTextFieldFocus = Some(cb_focus);
            let form = p.FPDFDOC_InitFormFillEnvironment(doc, &mut info.info);
            Ok(Raw { p, doc, form, pages, _info: info, data, clean: false, fresh: false, light: OnceCell::new(), round: next_round(), saved: RefCell::default(), recent: vec![] })
        }
    }
    fn page(&mut self, i: usize) -> Result<FPDF_PAGE> {
        if let Some(&h) = self.pages.get(&i) {
            if self.recent.last() != Some(&i) {
                self.recent.retain(|&n| n != i);
                self.recent.push(i);
            }
            return Ok(h);
        }
        // Keep memory flat while scrolling through long documents.
        if self.recent.len() >= OPEN_PAGES {
            let old = self.recent.remove(0);
            self.drop_page(old);
        }
        unsafe {
            let h = self.p.FPDF_LoadPage(self.doc, i as c_int);
            if h.is_null() {
                bail!("Page {} could not be read.", i + 1);
            }
            self.pages.insert(i, h);
            self.recent.push(i);
            // Fields without a look get one now, and what was written before does not have it.
            if self.saved.borrow().is_some() && self.has_bare_fields(h) {
                self.saved.take();
            }
            self.p.FORM_OnAfterLoadPage(h, self.form);
            Ok(h)
        }
    }
    fn light(&self) -> Option<&Rc<Vec<u8>>> {
        if !self.fresh {
            return None;
        }
        self.light.get_or_init(|| light::light(&self.data).map(Rc::new)).as_ref()
    }
    fn has_bare_fields(&self, h: FPDF_PAGE) -> bool {
        let p = self.p;
        (0..unsafe { p.FPDFPage_GetAnnotCount(h) }).any(|n| unsafe {
            let a = p.FPDFPage_GetAnnot(h, n);
            if a.is_null() {
                return false;
            }
            let bare = p.FPDFAnnot_GetSubtype(a) as u32 == FPDF_ANNOT_WIDGET && p.FPDFAnnot_HasKey(a, c"AP".as_ptr()) == 0;
            p.FPDFPage_CloseAnnot(a);
            bare
        })
    }
    fn close(&self, h: FPDF_PAGE) {
        unsafe {
            self.p.FORM_OnBeforeClosePage(h, self.form);
            self.p.FPDF_ClosePage(h);
        }
    }
    fn drop_page(&mut self, i: usize) {
        self.round = next_round();
        self.recent.retain(|&n| n != i);
        if let Some(h) = self.pages.remove(&i) {
            self.close(h);
        }
    }
    fn drop_pages(&mut self) {
        self.round = next_round();
        self.recent.clear();
        let all: Vec<_> = self.pages.drain().map(|p| p.1).collect();
        all.into_iter().for_each(|h| self.close(h));
    }
    /// To be called before PDFium changes something.
    fn touch(&mut self) {
        (self.clean, self.fresh) = (false, false);
        self.saved.take();
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        self.drop_pages();
        unsafe {
            self.p.FPDFDOC_ExitFormFillEnvironment(self.form);
            self.p.FPDF_CloseDocument(self.doc);
        }
    }
}

unsafe extern "C" fn cb_rect(_: *mut FPDF_FORMFILLINFO, _: FPDF_PAGE, _: f64, _: f64, _: f64, _: f64) {}
unsafe extern "C" fn cb_int(_: *mut FPDF_FORMFILLINFO, _: c_int) {}
unsafe extern "C" fn cb_timer(_: *mut FPDF_FORMFILLINFO, _: c_int, _: TimerCallback) -> c_int {
    1
}
unsafe extern "C" fn cb_time(_: *mut FPDF_FORMFILLINFO) -> FPDF_SYSTEMTIME {
    std::mem::zeroed()
}
unsafe extern "C" fn cb_change(_: *mut FPDF_FORMFILLINFO) {}
unsafe extern "C" fn cb_page(i: *mut FPDF_FORMFILLINFO, _: FPDF_DOCUMENT, n: c_int) -> FPDF_PAGE {
    let map = &*(*(i as *mut FormInfo)).pages;
    map.get(&(n as usize)).copied().unwrap_or(std::ptr::null_mut())
}
unsafe extern "C" fn cb_cur(_: *mut FPDF_FORMFILLINFO, _: FPDF_DOCUMENT) -> FPDF_PAGE {
    std::ptr::null_mut()
}
unsafe extern "C" fn cb_rot(_: *mut FPDF_FORMFILLINFO, _: FPDF_PAGE) -> c_int {
    0
}
unsafe extern "C" fn cb_named(_: *mut FPDF_FORMFILLINFO, _: FPDF_BYTESTRING) {}
unsafe extern "C" fn cb_focus(_: *mut FPDF_FORMFILLINFO, _: FPDF_WIDESTRING, _: FPDF_DWORD, _: FPDF_BOOL) {}

#[repr(C)]
struct Writer<'a> {
    base: FPDF_FILEWRITE,
    out: Vec<u8>,
    stop: &'a dyn Fn() -> bool,
    stopped: bool,
}
unsafe extern "C" fn write_block(w: *mut FPDF_FILEWRITE, data: *const c_void, n: std::ffi::c_ulong) -> c_int {
    let w = &mut *(w as *mut Writer);
    w.stopped = w.stopped || (w.stop)();
    if !w.stopped {
        w.out.extend_from_slice(std::slice::from_raw_parts(data as *const u8, n as usize));
    }
    !w.stopped as c_int
}
pub(crate) fn save_bytes(p: P, doc: FPDF_DOCUMENT) -> Result<Vec<u8>> {
    save_as(p, doc, FPDF_NO_INCREMENTAL)
}
fn save_as(p: P, doc: FPDF_DOCUMENT, flags: u32) -> Result<Vec<u8>> {
    save_until(p, doc, flags, &|| false)?.context("The PDF could not be written.")
}
/// None if `stop` said so before the end.
fn save_until(p: P, doc: FPDF_DOCUMENT, flags: u32, stop: &dyn Fn() -> bool) -> Result<Option<Vec<u8>>> {
    let mut w = Writer { base: FPDF_FILEWRITE { version: 1, WriteBlock: Some(write_block) }, out: vec![], stop, stopped: false };
    let ok = unsafe { p.FPDF_SaveAsCopy(doc, &mut w.base, flags as _) } != 0;
    if w.stopped {
        return Ok(None);
    }
    if !ok {
        bail!("The PDF could not be written.");
    }
    Ok(Some(w.out))
}

pub(crate) fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// Reads a UTF-16 string from a PDFium getter that takes a buffer and its size in bytes.
pub(crate) fn read_wide(f: impl Fn(*mut u16, u64) -> u64) -> String {
    let n = f(std::ptr::null_mut(), 0) as usize;
    if n < 2 {
        return String::new();
    }
    let mut b = vec![0u16; n / 2 + 1];
    f(b.as_mut_ptr(), n as u64);
    String::from_utf16_lossy(&b[..n / 2]).trim_end_matches('\0').to_owned()
}

struct Snap {
    bytes: Rc<Vec<u8>>,
    rev: u64,
    label: String,
    scrub: bool,
    rewrite: bool,
    lock: Option<Rc<lock::Lock>>,
}

pub struct Doc {
    p: P,
    fonts: Rc<FontStore>,
    raw: Raw,
    pub path: Option<PathBuf>,
    /// What it is called until it is saved.
    pub name: Option<String>,
    lock: Option<Rc<lock::Lock>>,
    /// The protection of the file on the disk.
    disk_lock: Option<Rc<lock::Lock>>,
    /// What the author lets readers do.
    rights: u32,
    undo: Vec<Snap>,
    redo: Vec<Snap>,
    rev: u64,
    saved_rev: u64,
    next_rev: u64,
    /// Set by redaction: unreferenced data has to be dropped when saving.
    scrub: bool,
    /// A change is being made.
    changing: bool,
    /// The file at the beginning of the change that is being made.
    start: Option<Rc<Vec<u8>>>,
    signed: bool,
    /// What issuers of certificates answered when they were asked whether one was withdrawn.
    answers: Vec<Rc<withdrawn::Evidence>>,
    /// The names of form fields that signatures lock, once somebody wanted to know.
    locked: Option<Rc<std::collections::BTreeSet<String>>>,
    /// The file as it was opened, if it is signed. Its bytes stay in front of whatever is saved, or the signatures break.
    disk: Option<Rc<Vec<u8>>>,
    /// Something was changed that a signature does not allow, so the file is written anew.
    rewrite: bool,
    /// Rewrites text only with system fonts, for documents whose own fonts turn out to be unusable.
    plain_fonts: bool,
    /// The name that goes on new comments. None is written if it is empty.
    pub author: String,
    /// One page on its own, to try things on, with the revision and the page it was taken from.
    sample: Option<(u64, usize, Box<Doc>)>,
    /// Making the file smaller, while that is going on.
    job: Option<shrink::Job>,
    /// A copy for archiving, while it is being made.
    work: Option<archive::Work>,
    /// A copy as OFD, while it is being made.
    ofd: Option<Box<ofd::Work>>,
    /// The pictures that are being saved as files, with the revision they were found in.
    found: Option<(u64, lopdf::Document, Vec<lopdf::ObjectId>)>,
    /// Objects are packed together when the file is written.
    packed: bool,
    /// The file as it is now, and its parts.
    parts: Option<(Rc<Vec<u8>>, lopdf::Document)>,
    /// The text of the pages that were searched.
    searched: text::Searched,
    /// Layers that are switched for looking.
    seen: ocg::Seen,
}

#[derive(Serialize)]
pub struct Info {
    pub pages: Vec<(f32, f32)>,
    pub rev: u64,
    pub dirty: bool,
    pub undo: Option<String>,
    pub redo: Option<String>,
    pub path: Option<String>,
    pub name: String,
    pub has_form: bool,
    pub signed: bool,
    /// A password is needed to open the saved file.
    pub password: bool,
    /// The author does not let readers change the file without the owner's password.
    pub restricted: bool,
    /// How many files are attached to the whole document.
    pub files: usize,
    /// What the pages are called, if that is not just their position.
    pub labels: Vec<String>,
}

/// Undo keeps whole copies of the document, up to this many bytes.
const UNDO_BUDGET: usize = 600 << 20;

impl Doc {
    pub fn page_count(&self) -> usize {
        unsafe { self.p.FPDF_GetPageCount(self.raw.doc) as usize }
    }
    pub fn info(&mut self) -> Info {
        let pages = (0..self.page_count())
            .map(|i| unsafe {
                let mut s = FS_SIZEF { width: 612.0, height: 792.0 };
                self.p.FPDF_GetPageSizeByIndexF(self.raw.doc, i as c_int, &mut s);
                (s.width, s.height)
            })
            .collect();
        Info {
            pages,
            rev: self.rev,
            dirty: self.dirty(),
            undo: self.undo.last().map(|s| s.label.clone()),
            redo: self.redo.last().map(|s| s.label.clone()),
            path: self.path.as_ref().map(|p| p.display().to_string()),
            name: self.path.as_ref().and_then(|p| p.file_name()).map_or(self.name.clone().unwrap_or("Untitled.pdf".into()), |s| s.to_string_lossy().into()),
            has_form: unsafe { self.p.FPDF_GetFormType(self.raw.doc) } != 0,
            signed: self.signed,
            password: self.lock.as_ref().is_some_and(|l| l.asks()),
            restricted: self.rights & lock::MODIFY == 0,
            files: unsafe { self.p.FPDFDoc_GetAttachmentCount(self.raw.doc) }.max(0) as usize,
            labels: self.labels(),
        }
    }
    pub fn dirty(&self) -> bool {
        self.rev != self.saved_rev
    }
    pub(crate) fn geo(&mut self, i: usize) -> Result<Geo> {
        let page = self.raw.page(i)?;
        unsafe {
            let mut r = FS_RECTF { left: 0.0, top: 792.0, right: 612.0, bottom: 0.0 };
            self.p.FPDF_GetPageBoundingBox(page, &mut r);
            Ok(Geo { l: r.left, t: r.top, w: r.right - r.left, h: r.top - r.bottom, rot: self.p.FPDFPage_GetRotation(page).rem_euclid(4) })
        }
    }

    /// Renders part of a page as RGBA. `clip` is in pixels of the page scaled by `scale`.
    pub fn render(&mut self, i: usize, scale: f32, clip: Option<(i32, i32, i32, i32)>) -> Result<(u32, u32, Vec<u8>)> {
        self.draw(i, scale, clip, true)
    }
    /// `tinted` shows where fields are.
    pub(crate) fn draw(&mut self, i: usize, scale: f32, clip: Option<(i32, i32, i32, i32)>, tinted: bool) -> Result<(u32, u32, Vec<u8>)> {
        let (pw, ph) = self.geo(i)?.size();
        let (fw, fh) = (((pw * scale).round() as i32).max(1), ((ph * scale).round() as i32).max(1));
        let (x, y, w, h) = clip.unwrap_or((0, 0, fw, fh));
        if w <= 0 || h <= 0 || w as i64 * h as i64 > 300_000_000 {
            // Enough for a sheet of A3 at 1200 dots per inch.
            bail!("The picture size {w} x {h} is out of range.");
        }
        let page = self.raw.page(i)?;
        // Some room behind the picture, so that its size can be put there without copying it all.
        let len = w as usize * h as usize * 4;
        let mut buf = Vec::with_capacity(len + 8);
        buf.resize(len, 255u8);
        unsafe {
            let bmp = self.p.FPDFBitmap_CreateEx(w, h, FPDFBitmap_BGRA as i32, buf.as_mut_ptr() as _, w * 4);
            let flags = (FPDF_ANNOT | FPDF_REVERSE_BYTE_ORDER) as i32;
            self.p.FPDF_RenderPageBitmap(bmp, page, -x, -y, fw, fh, 0, flags);
            let tint = if tinted { fields::TINT.load(std::sync::atomic::Ordering::Relaxed) } else { fields::NO_TINT };
            self.p.FPDF_SetFormFieldHighlightColor(self.raw.form, 0, tint as _);
            self.p.FPDF_SetFormFieldHighlightAlpha(self.raw.form, if tint == fields::NO_TINT { 0 } else { 90 });
            self.p.FPDF_FFLDraw(self.raw.form, bmp, page, -x, -y, fw, fh, 0, flags);
            self.p.FPDFBitmap_Destroy(bmp);
        }
        Ok((w as u32, h as u32, buf))
    }

    /// Runs one undoable change. If it fails, the document is put back as it was.
    pub(crate) fn change<T>(&mut self, label: &str, need: u32, f: impl FnOnce(&mut Doc) -> Result<T>) -> Result<T> {
        // Whoever may change everything may also do each of the smaller things.
        if self.rights & (need | lock::MODIFY) == 0 {
            bail!(RESTRICTED);
        }
        self.lighten();
        let snap = Snap { bytes: self.bytes()?, rev: self.rev, label: label.into(), scrub: self.scrub, rewrite: self.rewrite, lock: self.lock.clone() };
        self.rewrite |= !matches!(need, lock::FILL | lock::COMMENT);
        self.raw.touch();
        self.parts = None;
        self.start = Some(snap.bytes.clone());
        let outer = std::mem::replace(&mut self.changing, true);
        let r = f(self);
        self.changing = outer;
        self.start = None;
        self.searched = Default::default();
        match r {
            Ok(v) => {
                self.raw.drop_pages();
                self.undo.push(snap);
                self.redo.clear();
                self.rev = self.next_rev;
                self.next_rev += 1;
                let mut total = 0;
                let keep = self.undo.iter().rev().take_while(|s| { total += s.bytes.len(); total <= UNDO_BUDGET }).count().max(1);
                self.undo.drain(..self.undo.len() - keep);
                Ok(v)
            }
            Err(e) => {
                self.reload(snap.bytes)?;
                self.scrub = snap.scrub;
                self.rewrite = snap.rewrite;
                self.lock = snap.lock;
                Err(e)
            }
        }
    }
    /// Like `change`, but also refuses a change that alters how the page looks outside the returned area.
    pub(crate) fn guarded<T>(&mut self, label: &str, page: usize, f: impl Fn(&mut Doc) -> Result<(T, Rect)>) -> Result<T> {
        self.change(label, lock::MODIFY, |d| d.careful(page, &f))
    }
    /// Tries an edit with the document's own fonts, and if that fails with system fonts.
    pub(crate) fn careful<T>(&mut self, page: usize, f: &dyn Fn(&mut Doc) -> Result<(T, Rect)>) -> Result<T> {
        let start = match self.start.take() {
            Some(s) => s,
            None => self.bytes()?,
        };
        let before = self.render(page, 1.0, None)?;
        let mut first = None;
        for plain in [false, true] {
            if plain {
                self.reload(start.clone())?;
            }
            self.plain_fonts = plain;
            let r = f(self);
            self.plain_fonts = false;
            let e = match r {
                Ok((v, area)) => {
                    self.raw.drop_pages();
                    let bad = damage(&before, &self.render(page, 1.0, None)?, &[area]);
                    if bad <= 40 {
                        return Ok(v);
                    }
                    anyhow!("This page is built in a way that would be damaged by this edit ({bad} points changed elsewhere), so nothing was changed.")
                }
                Err(e) => e,
            };
            first.get_or_insert(e);
        }
        Err(first.unwrap())
    }
    /// Cuts or moves text in the page's own data, and draws new text objects over it.
    pub(crate) fn operate(&mut self, page: usize, acts: &HashMap<surgery::Addr, surgery::Act>, made: Vec<FPDF_PAGEOBJECT>) -> Result<()> {
        let overlay = !made.is_empty();
        self.raw.drop_pages();
        if overlay {
            unsafe {
                let n = self.page_count() as c_int;
                let spare = self.p.FPDFPage_New(self.raw.doc, n, 612.0, 792.0);
                for o in made {
                    self.p.FPDFPage_InsertObject(spare, o);
                }
                let ok = self.p.FPDFPage_GenerateContent(spare);
                self.p.FPDF_ClosePage(spare);
                if ok == 0 {
                    bail!("The new text could not be written.");
                }
            }
        }
        let bytes = save_bytes(self.p, self.raw.doc)?;
        self.reload(surgery::operate(&bytes, page, acts, overlay)?)?;
        self.raw.clean = true;
        Ok(())
    }
    /// Edits the file itself, for what PDFium has no functions for.
    pub(crate) fn surgery<T>(&mut self, f: impl FnOnce(&mut lopdf::Document) -> Result<T>) -> Result<T> {
        let mut d = self.parsed()?;
        let v = f(&mut d)?;
        // Usage rights are a signature that any change breaks. Adobe programs then refuse to edit or save the file.
        let perms = d.catalog().and_then(|c| c.get(b"Perms")).and_then(|p| d.dereference(p)).ok().and_then(|p| p.1.as_dict().ok());
        if perms.is_some_and(|p| !p.has(b"DocMDP")) {
            d.catalog_mut()?.remove(b"Perms");
        }
        d.prune_objects();
        let mut out = vec![];
        d.save_to(&mut out)?;
        self.reload(out)?;
        self.raw.clean = true;
        Ok(v)
    }
    /// The objects of the file as it is now.
    pub(crate) fn parsed(&self) -> Result<lopdf::Document> {
        whole(&self.bytes()?)
    }
    /// The file as it was opened, without its password, as long as nothing has been changed.
    pub(crate) fn untouched(&self) -> Option<&[u8]> {
        self.raw.fresh.then(|| &self.raw.data[..])
    }
    /// The document as a file. Free of charge if nothing has changed since it was loaded.
    fn bytes(&self) -> Result<Rc<Vec<u8>>> {
        if self.raw.clean {
            return Ok(self.raw.data.clone());
        }
        match self.raw.light() {
            Some(b) => Ok(b.clone()),
            None => self.written(),
        }
    }
    /// Writes the document in advance, as the next change needs it first of all. Returns false if `stop` said so.
    pub fn prepare(&mut self, stop: &dyn Fn() -> bool) -> bool {
        // A large file that nobody has changed yet would only take up memory twice.
        let most = if self.rev == 0 { 16 << 20 } else { 256 << 20 };
        if self.raw.clean || self.changing || self.raw.saved.borrow().is_some() || self.raw.data.len() > most {
            return true;
        }
        if self.raw.light().is_some() {
            return true;
        }
        match save_until(self.p, self.raw.doc, FPDF_NO_INCREMENTAL, stop) {
            Ok(Some(b)) => *self.raw.saved.borrow_mut() = Some(Rc::new(b)),
            Ok(None) => return false,
            // It fails again, with its message, once somebody needs it.
            Err(_) => {}
        }
        true
    }
    /// The document as PDFium writes it. Kept until the next change, because that takes long in files with many parts.
    fn written(&self) -> Result<Rc<Vec<u8>>> {
        if let Some(b) = &*self.raw.saved.borrow() {
            return Ok(b.clone());
        }
        let b = Rc::new(save_bytes(self.p, self.raw.doc)?);
        // In the middle of a change, more may follow at any time.
        if !self.changing {
            *self.raw.saved.borrow_mut() = Some(b.clone());
        }
        Ok(b)
    }
    /// Gives PDFium a file that it can write quickly, before it has to.
    fn lighten(&mut self) {
        let Some(b) = self.raw.light().cloned() else { return };
        self.raw.clean = self.reload(b).is_ok();
        self.raw.fresh = false;
    }
    fn reload(&mut self, bytes: impl Into<Rc<Vec<u8>>>) -> Result<()> {
        self.raw = Raw::load(self.p, bytes.into(), None)?;
        self.parts = None;
        Ok(())
    }
    pub fn undo(&mut self) -> Result<bool> {
        self.step(true)
    }
    pub fn redo(&mut self) -> Result<bool> {
        self.step(false)
    }
    fn step(&mut self, back: bool) -> Result<bool> {
        let now = self.bytes()?;
        let (from, to) = if back { (&mut self.undo, &mut self.redo) } else { (&mut self.redo, &mut self.undo) };
        let Some(s) = from.pop() else { return Ok(false) };
        to.push(Snap { bytes: now, rev: self.rev, label: s.label.clone(), scrub: self.scrub, rewrite: self.rewrite, lock: std::mem::replace(&mut self.lock, s.lock) });
        self.rev = s.rev;
        self.scrub = s.scrub;
        self.rewrite = s.rewrite;
        self.reload(s.bytes)?;
        Ok(true)
    }

    pub fn to_bytes(&mut self) -> Result<Vec<u8>> {
        unsafe { self.p.FORM_ForceToKillFocus(self.raw.form) };
        self.lighten();
        if let Some(b) = self.behind_signatures()? {
            return Ok(b);
        }
        let mut b = self.written()?;
        if self.rev != 0 && has(&b, b"/UR3") {
            // Leaves out the usage rights, see there.
            self.surgery(|_| Ok(()))?;
            b = self.written()?;
        }
        let b = if self.scrub { Rc::new(redact::scrub(&b)?) } else { b };
        match &self.lock {
            Some(l) => l.close(&b),
            None if self.packed => Ok(split::pack(&b).unwrap_or_else(|| b.to_vec())),
            None => Ok(Rc::unwrap_or_clone(b)),
        }
    }
    /// The file as it would be saved, after checking that it opens again.
    pub fn checked_bytes(&mut self) -> Result<Vec<u8>> {
        let bytes = Rc::new(self.to_bytes()?);
        let check = self.lock.as_ref().map_or(Ok(bytes.clone()), |l| l.readable(&bytes).map(Rc::new))?;
        Raw::load(self.p, check, self.lock.as_ref().map(|l| l.password())).map_err(|e| anyhow!("The saved copy did not open again ({e}), so the file was not replaced."))?;
        Ok(Rc::unwrap_or_clone(bytes))
    }
    /// Saves the document, after checking that what is written opens again.
    pub fn save(&mut self, path: &Path) -> Result<()> {
        let bytes = self.checked_bytes()?;
        replace_file(path, &bytes)?;
        self.path = Some(path.to_owned());
        self.saved_rev = self.rev;
        self.disk_lock = self.lock.clone();
        Ok(())
    }
    /// The number of the state that the document is in.
    pub fn revision(&self) -> u64 {
        self.rev
    }
    /// The state `rev` was stored somewhere else than in a file of this computer. What was changed since then still counts as not saved.
    pub fn stored(&mut self, rev: u64) {
        self.saved_rev = rev;
    }
    /// What the document is called as long as it has no file on this computer.
    pub fn call_it(&mut self, name: &str) {
        self.name = Some(name.into());
    }
}

/// The objects of a file. An error if some of them cannot be read.
pub(crate) fn whole(bytes: &[u8]) -> Result<lopdf::Document> {
    let d = lopdf::Document::load_mem(bytes).context("This file is built in a way that this change does not support.")?;
    let lost = d.reference_table.entries.iter().any(|(id, e)| matches!(e, lopdf::xref::XrefEntry::Normal { generation, .. } if *id > 0 && !d.objects.contains_key(&(*id, *generation))));
    if lost {
        bail!("This file has damaged parts that this change could lose, so nothing was changed.");
    }
    Ok(d)
}

/// Writes through a temporary file, so a crash never leaves half a file.
pub(crate) fn replace_file(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let tmp = dir.join(format!(".{}.{}.tmp", path.file_name().unwrap_or_default().to_string_lossy(), std::process::id()));
    std::fs::write(&tmp, bytes).with_context(|| format!("Could not write to {}", dir.display()))?;
    if let Ok(m) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&tmp, m.permissions());
    }
    std::fs::rename(&tmp, path).inspect_err(|_| { let _ = std::fs::remove_file(&tmp); })?;
    Ok(())
}

/// Whether some bytes are anywhere in a file.
fn has(file: &[u8], word: &[u8]) -> bool {
    let (first, rest) = (word[0], &word[1..]);
    let mut left = file;
    while let Some(i) = left.iter().position(|&c| c == first) {
        left = &left[i + 1..];
        if left.starts_with(rest) {
            return true;
        }
    }
    false
}

/// Counts the pixels that differ clearly outside `areas`.
fn damage(a: &(u32, u32, Vec<u8>), b: &(u32, u32, Vec<u8>), areas: &[Rect]) -> usize {
    if (a.0, a.1) != (b.0, b.1) {
        return usize::MAX;
    }
    let areas: Vec<Rect> = areas.iter().map(|r| r.grow(3.0)).collect();
    let (w, h) = (a.0 as i32, a.1 as i32);
    // Letters that are drawn again may be rounded to the pixel beside. So a pixel only counts if its colour is not
    // found right around it in the other picture.
    let far = |p: &[u8], q: &[u8], x: i32, y: i32| {
        let i = (y * w + x) as usize * 4;
        (0..3).any(|k| {
            let (mut lo, mut hi) = (255, 0);
            for v in (y - 1).max(0)..=(y + 1).min(h - 1) {
                for u in (x - 1).max(0)..=(x + 1).min(w - 1) {
                    let c = q[(v * w + u) as usize * 4 + k];
                    (lo, hi) = (c.min(lo), c.max(hi));
                }
            }
            p[i + k] as i32 > hi as i32 + 56 || (p[i + k] as i32) < lo as i32 - 56
        })
    };
    let mut n = 0;
    for (i, (p, q)) in a.2.chunks_exact(4).zip(b.2.chunks_exact(4)).enumerate() {
        if p != q {
            let (x, y) = (i as i32 % w, i as i32 / w);
            let (px, py) = (x as f32, y as f32);
            if areas.iter().all(|r| px < r.x || py < r.y || px > r.x + r.w || py > r.y + r.h) && (far(&a.2, &b.2, x, y) || far(&b.2, &a.2, x, y)) {
                n += 1;
            }
        }
    }
    n
}
