//! Printing, portfolios, mail, and pages of the web.
use super::{Done, Made};
use crate::arg;
use crate::printer::{self, Order};
use anyhow::{bail, Context, Result};
use engine::{on_white, Doc, Engine, NewFile, Pictured, Press, PrintPlan, Seal, Tiff, Flip, Way};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::fs::File;
use std::io::BufWriter;
use std::path::{Path, PathBuf};

/// Where the sheets go.
enum Target {
    Printer(Order),
    File(PathBuf),
}
/// Printing comes as one command for each sheet, so that it can be stopped.
struct Task {
    plan: PrintPlan,
    /// Windows is told when the job begins.
    #[cfg_attr(all(windows, not(feature = "devserver")), allow(dead_code))]
    turn: Flip,
    to: Target,
    pdf: Vec<u8>,
    /// The sheets, if they are drawn as pictures, and how finely.
    drawn: Option<(Doc, f32)>,
    sideways: Vec<bool>,
    pictures: Pictured,
    next: usize,
    steps: usize,
    #[cfg(all(windows, not(feature = "devserver")))]
    job: Option<(crate::printer::gdi::Job, Vec<Option<usize>>)>,
}
thread_local! {
    static TASK: RefCell<Option<Task>> = RefCell::default();
    /// The document that was printed or previewed last: its number, its state, and what was made ready.
    static PRESS: RefCell<Option<(u32, u64, Press)>> = RefCell::default();
    /// A TIFF that gets its pages one after the other.
    static TIFF: RefCell<Option<(PathBuf, Tiff<BufWriter<File>>)>> = RefCell::default();
}
/// The finest picture of a file that may only be printed coarsely.
const COARSE: f32 = 150.0;

/// Runs something on the document as it is now, made ready for printing only once.
fn with_press<T>(d: &mut Doc, a: &Value, f: impl FnOnce(&Press) -> Result<T>) -> Result<T> {
    let (id, rev) = (arg::<u32>(a, "doc")?, d.info().rev);
    PRESS.with_borrow_mut(|p| {
        if !p.as_ref().is_some_and(|p| (p.0, p.1) == (id, rev)) {
            *p = None;
            *p = Some((id, rev, d.print_ready()?));
        }
        f(&p.as_ref().unwrap().2)
    })
}

impl Task {
    fn step(&mut self, d: &Doc) -> Result<()> {
        #[cfg(all(windows, not(feature = "devserver")))]
        if let Some((job, list)) = &mut self.job {
            let (doc, dpi) = self.drawn.as_mut().context("The sheets are gone.")?;
            job.sheet(list[self.next].map(|i| on_white(doc, i, *dpi)).transpose()?)?;
            self.next += 1;
            if self.next == list.len() {
                self.job.take().unwrap().0.finish()?;
            }
            return Ok(());
        }
        let file = matches!(self.to, Target::File(_));
        if let Some((doc, dpi)) = &mut self.drawn {
            if self.next < self.sideways.len() {
                self.pictures.add(on_white(doc, self.next, *dpi)?, self.plan.gray, self.sideways[self.next])?;
                self.next += 1;
                return Ok(());
            }
            self.pdf = std::mem::take(&mut self.pictures).done(&self.plan, self.plan.gray, file)?;
        }
        self.next += 1;
        match &self.to {
            Target::File(p) => std::fs::write(p, d.locked(std::mem::take(&mut self.pdf))?).with_context(|| format!("Could not write {}", p.display())),
            #[cfg(any(not(windows), feature = "devserver"))]
            Target::Printer(o) => printer::send(o, self.plan.paper, self.turn, self.plan.gray, &self.pdf),
            #[cfg(all(windows, not(feature = "devserver")))]
            Target::Printer(_) => bail!("The sheets are gone."),
        }
    }
}

pub fn make(engine: &Engine, cmd: &str, a: &Value) -> Result<Option<Made>> {
    let told = |v: Value| Ok(Some(Made::Told(v)));
    match cmd {
        "printers" => told(json!(printer::printers()?)),
        "print_drop" => {
            TASK.take();
            PRESS.take();
            told(json!(null))
        }
        "portfolio_new" => {
            let files = arg::<Vec<PathBuf>>(a, "files")?.iter().map(|p| NewFile::read(p)).collect::<Result<Vec<_>>>()?;
            let title = arg::<String>(a, "title")?;
            Ok(Some(Made::Doc(engine.portfolio(&title, &files)?.as_new(&pdf_name(&title), true))))
        }
        // What the web view has made. Only its own files are taken, and they are gone after that.
        "web_open" => {
            let path = arg::<PathBuf>(a, "path")?;
            let data = std::fs::read(&path).context("The page is not there any more.")?;
            if path.parent().and_then(Path::file_name).is_some_and(|n| n.to_string_lossy().starts_with("quillfold-web-")) {
                let _ = std::fs::remove_file(&path);
            }
            let mut d = engine.open_bytes(data, None)?;
            if !arg::<bool>(a, "links")? {
                let all: Vec<usize> = (0..d.page_count()).collect();
                d.delete_web_links(&all)?;
            }
            Ok(Some(Made::Doc(d.as_new(&pdf_name(&arg::<String>(a, "title")?), true))))
        }
        "tiff_start" => {
            let path = free(&arg::<PathBuf>(a, "folder")?, &arg::<String>(a, "name")?);
            let file = File::create_new(&path).with_context(|| format!("Could not write {}", path.display()))?;
            TIFF.set(Some((path, Tiff::new(BufWriter::new(file))?)));
            told(json!(null))
        }
        // Finishes the file and tells its place, or forgets it.
        "tiff_end" => {
            let Some((path, tiff)) = TIFF.take() else { return told(json!(null)) };
            if arg::<bool>(a, "keep")? {
                tiff.finish().with_context(|| format!("Could not write {}", path.display()))?;
            } else {
                drop(tiff);
                std::fs::remove_file(&path)?;
            }
            told(json!(path))
        }
        // A path in this folder that nothing has yet.
        "free_name" => {
            let (folder, name) = (arg::<PathBuf>(a, "folder")?, arg::<String>(a, "name")?);
            if !folder.is_dir() {
                bail!("The folder {} is not there.", folder.display());
            }
            told(json!(free(&folder, &name)))
        }
        #[cfg(feature = "devserver")]
        "play_sent" => told(json!(printer::play::sent(&arg::<Vec<PathBuf>>(a, "to")?)?)),
        #[cfg(feature = "devserver")]
        "play_mail" => {
            crate::mail::play::drafted(&arg::<PathBuf>(a, "to")?)?;
            told(json!(null))
        }
        #[cfg(feature = "devserver")]
        "play_printers" => {
            printer::play::set(arg(a, "names")?);
            told(json!(null))
        }
        _ => Ok(None),
    }
}
/// Any text as the name of a file. Attached files bring names along that could lead out of the folder.
fn safe_name(name: &str, or: &str) -> String {
    let t: String = name.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) { ' ' } else { c }).take(120).collect();
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    let t = t.trim_matches(['.', ' ']);
    // Windows keeps these names for devices, whatever comes after the dot.
    let stem = t.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&&*stem) || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.ends_with(|c: char| c.is_ascii_digit());
    if t.is_empty() { or.into() } else if device { format!("_{t}") } else { t.into() }
}
fn pdf_name(title: &str) -> String {
    format!("{}.pdf", safe_name(title, "Page"))
}
/// The name, or the name with a number behind it.
fn free(folder: &Path, name: &str) -> PathBuf {
    let name = &*safe_name(name, "File");
    let (stem, end) = name.rsplit_once('.').map_or((name, String::new()), |(s, e)| (s, format!(".{e}")));
    (1..).map(|n| folder.join(if n == 1 { name.to_owned() } else { format!("{stem} ({n}){end}") })).find(|p| !p.exists()).unwrap()
}

pub fn run(engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let told = |v: Value| Ok(Some(Done::Told(v)));
    let plan = || arg::<PrintPlan>(a, "plan");
    let id = || arg::<usize>(a, "id");
    match cmd {
        "portfolio" => told(json!({ "on": d.is_portfolio()?, "cover": d.cover_of()?, "files": d.attachments()?.into_iter().filter(|f| f.page.is_none()).collect::<Vec<_>>() })),
        "portfolio_set" => {
            d.set_portfolio(arg(a, "on")?)?;
            Ok(Some(Done::Changed(json!(null))))
        }
        "add_files" => {
            let files = arg::<Vec<PathBuf>>(a, "files")?.iter().map(|p| NewFile::read(p)).collect::<Result<Vec<_>>>()?;
            d.add_files(&files)?;
            Ok(Some(Done::Changed(json!(null))))
        }
        "describe_attachment" => {
            d.describe_attachment(id()?, &arg::<String>(a, "text")?)?;
            Ok(Some(Done::Changed(json!(null))))
        }
        "attachment_data" => Ok(Some(Done::File(d.attachment(id()?)?.0))),
        "open_attached" => {
            let name = d.attachments()?.into_iter().find(|f| f.id == id().unwrap_or(usize::MAX)).context("That file is no longer in the list.")?.name;
            let new = engine.open_bytes(d.attachment(id()?)?.0, arg::<Option<String>>(a, "password")?.as_deref())?;
            Ok(Some(Done::Doc(new.as_new(&name, true))))
        }
        // Writes an attached file where the tools for files can read it. Null if it cannot become pages.
        "unpack_attachment" => {
            let f = d.attachments()?.into_iter().nth(id()?).context("That file is no longer in the list.")?;
            if Way::of(Path::new(&f.name)).is_none() {
                return told(json!(null));
            }
            let path = crate::passing::PRINT.fresh()?.join(safe_name(&f.name, "File"));
            std::fs::write(&path, d.attachment(f.id)?.0).with_context(|| format!("Could not write {}", f.name))?;
            told(json!(path))
        }
        "space" => told(json!(d.space()?)),
        "tiff_add" => TIFF.with_borrow_mut(|t| {
            t.as_mut().context("The file is gone.")?.1.add(d, arg(a, "page")?, arg(a, "dpi")?)?;
            told(json!(null))
        }),
        "save_page_jp2" => {
            let path = free(&arg::<PathBuf>(a, "folder")?, &format!("{}.jp2", arg::<String>(a, "name")?));
            std::fs::write(&path, d.page_jp2(arg(a, "page")?, arg(a, "dpi")?, arg(a, "quality")?)?).with_context(|| format!("Could not write {}", path.display()))?;
            told(json!(path))
        }
        "save_page_bitmap" => {
            let path = free(&arg::<PathBuf>(a, "folder")?, &format!("{}.bmp", arg::<String>(a, "name")?));
            std::fs::write(&path, d.page_bitmap(arg(a, "page")?, arg(a, "dpi")?)?).with_context(|| format!("Could not write {}", path.display()))?;
            told(json!(path))
        }
        // The same stamp in the same corner of many pages.
        "stamp_pages" => {
            let (pages, seal, at) = (arg::<Vec<usize>>(a, "pages")?, arg::<Seal>(a, "stamp")?, arg::<(f32, f32)>(a, "place")?);
            let sizes = d.info().pages;
            let size = |p: usize| sizes.get(p).copied().context("That page is not there.");
            let Some(&first) = pages.first() else { return told(json!(0)) };
            // How large it becomes is only known once it is there.
            let (w, h) = size(first)?;
            let r = d.add_stamp(first, (w / 2.0, h / 2.0), &seal)?;
            d.undo()?;
            for &p in &pages {
                let (w, h) = size(p)?;
                let put = |all: f32, own: f32, k: f32| { let edge = 24.0f32.min((all - own).max(0.0) / 2.0) + own / 2.0; edge + (all - 2.0 * edge) * k };
                d.add_stamp(p, (put(w, r.w, at.0), put(h, r.h, at.1)), &seal)?;
            }
            Ok(Some(Done::Changed(json!({ "count": pages.len() }))))
        }
        // Starts a message with the document, or some of its pages, attached. The person sends it from there.
        "mail" => {
            let pdf = match arg::<Option<Vec<usize>>>(a, "pages")? {
                Some(p) => d.piece(&p)?,
                None => d.to_bytes()?,
            };
            let name = d.info().name;
            let name = if name.to_lowercase().ends_with(".pdf") { name } else { format!("{name}.pdf") };
            crate::mail::draft(&name, &pdf, &arg::<String>(a, "subject")?)?;
            told(json!(null))
        }
        "print_press" => {
            let (wish, leftwards) = d.print_wish()?;
            with_press(d, a, |p| told(json!({ "sizes": p.sizes, "coarse": p.coarse, "wish": wish, "leftwards": leftwards })))
        }
        // What the sheets would hold, without making them.
        "print_sheets" => with_press(d, a, |p| {
            let plan = plan()?;
            let s = plan.sheets(&p.sizes)?;
            let turn = plan.turn(&s);
            told(json!({
                "sheets": s.iter().map(|s| json!({ "sideways": s.sideways, "pages": s.parts.iter().map(|p| p.page).collect::<Vec<_>>() })).collect::<Vec<_>>(),
                "both": turn != Flip::One,
            }))
        }),
        "print_look" => with_press(d, a, |p| {
            let plan = plan()?;
            let s = plan.sheets(&p.sizes)?;
            let s = s.get(arg::<usize>(a, "sheet")?).context("That sheet is not there.")?;
            let (w, h, mut px) = p.picture(engine, &plan, s, 72.0 * arg::<f32>(a, "scale")?, true)?;
            px.extend(w.to_le_bytes());
            px.extend(h.to_le_bytes());
            Ok(Some(Done::File(px)))
        }),
        "print_start" => {
            TASK.take();
            let plan = plan()?;
            let to = match (arg::<Option<Order>>(a, "order")?, arg::<Option<PathBuf>>(a, "path")?) {
                (Some(o), None) if (1..=999).contains(&o.copies) => Target::Printer(o),
                (None, Some(p)) => Target::File(p),
                _ => bail!("Choose a printer, and from 1 to 999 copies."),
            };
            let mut dpi = arg::<Option<f32>>(a, "dpi")?;
            let (pdf, sideways, turn) = with_press(d, a, |p| {
                let s = plan.sheets(&p.sizes)?;
                if p.coarse {
                    dpi = Some(dpi.unwrap_or(COARSE).min(COARSE));
                }
                let file = matches!(to, Target::File(_));
                Ok((p.print(&plan, &s, file && dpi.is_none())?, s.iter().map(|s| s.sideways).collect::<Vec<_>>(), plan.turn(&s)))
            })?;
            #[cfg(all(windows, not(feature = "devserver")))]
            let job = match &to {
                Target::Printer(o) => {
                    let j = printer::gdi::Job::start(o, plan.paper, turn, plan.gray, None)?;
                    dpi = Some(dpi.unwrap_or(f32::MAX).min(j.dpi(plan.paper)));
                    Some((j, engine::with_copies(sideways.len(), o.copies, o.collate, turn)))
                }
                Target::File(_) => None,
            };
            let drawn = dpi.map(|dpi| Ok::<_, anyhow::Error>((engine.open_bytes(pdf.clone(), None)?, dpi))).transpose()?;
            #[cfg(all(windows, not(feature = "devserver")))]
            let listed = job.as_ref().map(|j: &(printer::gdi::Job, Vec<Option<usize>>)| j.1.len());
            #[cfg(any(not(windows), feature = "devserver"))]
            let listed = None;
            let steps = listed.unwrap_or(if drawn.is_some() { sideways.len() + 1 } else { 1 });
            let task = Task {
                plan,
                turn,
                to,
                pdf: if drawn.is_some() { vec![] } else { pdf },
                drawn,
                sideways,
                pictures: Pictured::default(),
                next: 0,
                steps,
                #[cfg(all(windows, not(feature = "devserver")))]
                job,
            };
            TASK.set(Some(task));
            told(json!(steps))
        }
        "print_step" => TASK.with_borrow_mut(|t| {
            let mut task = t.take().context("Nothing is being printed.")?;
            task.step(d)?;
            // What fails or is finished is forgotten.
            if task.next < task.steps {
                *t = Some(task);
            }
            told(json!(null))
        }),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_stay_in_the_folder() {
        for (name, safe) in [("a.txt", "a.txt"), ("../../a.txt", "a.txt"), ("..\\b.exe", "b.exe"), ("/etc/passwd", "etc passwd"), ("..", "File"), ("", "File"), ("C:\\x.pdf", "C x.pdf"), ("nul.txt", "_nul.txt"), ("com1", "_com1"), ("Größe 報告.pdf", "Größe 報告.pdf")] {
            assert_eq!(safe_name(name, "File"), safe);
            let p = free(Path::new("folder"), name);
            assert_eq!((p.parent(), p.file_name().unwrap().to_str().unwrap()), (Some(Path::new("folder")), safe));
        }
        assert_eq!(pdf_name("Garden: plans / 2027"), "Garden plans 2027.pdf");
    }
}
