//! The printers of this computer, and handing finished sheets over to them: through CUPS on a Mac and on Linux, and
//! drawn page by page on Windows. The test server prints nothing; it keeps what would have been sent.
use anyhow::{bail, Context, Result};
use engine::Turn;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Printer {
    pub name: String,
    /// The one that is used if nobody chooses.
    pub usual: bool,
    /// The size of its paper in points, upright.
    pub paper: Option<(f32, f32)>,
    /// Whether it can print on both sides by itself. None if it does not say.
    pub both: Option<bool>,
}

/// How a printer should print the sheets.
#[derive(Deserialize, Clone, Debug)]
pub struct Order {
    pub printer: String,
    pub title: String,
    pub copies: usize,
    pub collate: bool,
}

/// Common sizes of paper, upright, in points. The number is the one that Windows uses.
const PAPERS: [(&str, f32, f32, i16); 9] = [
    ("A3", 841.89, 1190.55, 8),
    ("A4", 595.28, 841.89, 9),
    ("A5", 419.53, 595.28, 11),
    ("B4", 708.66, 1000.63, 12),
    ("B5", 498.9, 708.66, 13),
    ("Letter", 612.0, 792.0, 1),
    ("Legal", 612.0, 1008.0, 5),
    ("Tabloid", 792.0, 1224.0, 3),
    ("Executive", 522.0, 756.0, 7),
];
fn known((w, h): (f32, f32)) -> Option<&'static (&'static str, f32, f32, i16)> {
    PAPERS.iter().find(|p| (p.1 - w).abs() < 2.0 && (p.2 - h).abs() < 2.0)
}
fn upright((w, h): (f32, f32)) -> (f32, f32) {
    (w.min(h), w.max(h))
}

/// What `lp` is told. The sheets are ready: nothing may be made larger, smaller or be put elsewhere.
#[cfg_attr(windows, allow(dead_code))]
fn lp_args(o: &Order, paper: (f32, f32), turn: Turn, gray: bool, file: &Path) -> Vec<String> {
    let (w, h) = upright(paper);
    let media = known((w, h)).map_or_else(|| format!("Custom.{w:.0}x{h:.0}"), |p| p.0.into());
    let sides = match turn {
        Turn::One => "one-sided",
        Turn::Long => "two-sided-long-edge",
        Turn::Short => "two-sided-short-edge",
    };
    let mut v: Vec<String> = ["-d", &o.printer, "-t", &o.title, "-n", &o.copies.to_string()].map(String::from).into();
    let mut set = |s: String| v.extend(["-o".into(), s]);
    set(format!("media={media}"));
    set(format!("sides={sides}"));
    set(format!("collate={}", o.collate));
    set("print-scaling=none".into());
    if gray {
        set("print-color-mode=monochrome".into());
    }
    v.extend(["--".into(), file.display().to_string()]);
    v
}
/// What `lpoptions` says about the paper and the two sides of a printer. The chosen value has a star.
#[cfg_attr(any(windows, feature = "devserver"), allow(dead_code))]
fn read_options(said: &str) -> (Option<(f32, f32)>, Option<bool>) {
    let line = |key: &str| said.lines().find(|l| l.starts_with(key) && l[key.len()..].starts_with('/')).and_then(|l| l.split_once(": ")).map(|l| l.1);
    let paper = line("PageSize").and_then(|l| l.split_whitespace().find_map(|w| w.strip_prefix('*'))).and_then(|n| {
        let n = n.split('.').next().unwrap_or(n);
        PAPERS.iter().find(|p| p.0.eq_ignore_ascii_case(n)).map(|p| (p.1, p.2))
    });
    let both = line("Duplex").map(|l| l.split_whitespace().any(|w| w.trim_start_matches('*').starts_with("Duplex")));
    (paper, both)
}

/// A folder of its own for each job, that nobody else can read.
pub fn folder() -> Result<PathBuf> {
    let dir = crate::print_dir();
    std::fs::create_dir_all(&dir).context("The sheets could not be written.")?;
    #[cfg(unix)]
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let own = (1..).map(|n| dir.join(format!("sheets-{n}"))).find(|p| !p.exists()).unwrap();
    std::fs::create_dir(&own).context("The sheets could not be written.")?;
    Ok(own)
}

#[cfg(feature = "devserver")]
pub mod play {
    //! Printers for the tests. Nothing here reaches a real one.
    use super::*;
    use std::sync::Mutex;
    static PRINTERS: Mutex<Option<Vec<Printer>>> = Mutex::new(None);
    pub fn printers() -> Vec<Printer> {
        PRINTERS.lock().unwrap().clone().unwrap_or_else(|| {
            let p = |name: &str, usual, paper, both| Printer { name: name.into(), usual, paper, both };
            vec![p("Office", true, Some((595.28, 841.89)), Some(true)), p("Label maker", false, Some((612.0, 792.0)), Some(false))]
        })
    }
    static SENT: Mutex<Vec<(Vec<String>, PathBuf)>> = Mutex::new(vec![]);
    pub fn keep(args: Vec<String>, file: PathBuf) {
        SENT.lock().unwrap().push((args, file));
    }
    /// What was sent since the last time. The sheets go to these places.
    pub fn sent(to: &[PathBuf]) -> Result<Vec<Vec<String>>> {
        let all = std::mem::take(&mut *SENT.lock().unwrap());
        for ((_, from), to) in all.iter().zip(to) {
            std::fs::copy(from, to)?;
        }
        for (_, from) in &all {
            std::fs::remove_dir_all(from.parent().context("no folder")?)?;
        }
        Ok(all.into_iter().map(|a| a.0).collect())
    }
    pub fn set(names: Option<Vec<String>>) {
        *PRINTERS.lock().unwrap() = names.map(|n| n.into_iter().enumerate().map(|(i, name)| Printer { name, usual: i == 0, paper: None, both: None }).collect());
    }
}
#[cfg(feature = "devserver")]
pub fn printers() -> Result<Vec<Printer>> {
    Ok(play::printers())
}
/// Keeps the sheets and what would have been said to the printer, instead of printing.
#[cfg(feature = "devserver")]
pub fn send(o: &Order, paper: (f32, f32), turn: Turn, gray: bool, pdf: &[u8]) -> Result<()> {
    if !play::printers().iter().any(|p| p.name == o.printer) {
        bail!("The printer “{}” is not there any more.", o.printer);
    }
    let file = folder()?.join("sheets.pdf");
    std::fs::write(&file, pdf)?;
    play::keep(lp_args(o, paper, turn, gray, Path::new("sheets.pdf")), file);
    Ok(())
}

#[cfg(all(not(windows), not(feature = "devserver")))]
mod cups {
    use super::*;
    use std::process::Command;

    /// The programs answer in English, whatever language the computer speaks.
    fn ask(program: &str, args: &[&str]) -> Result<String> {
        let out = Command::new(program).args(args).env("LC_ALL", "C").output().context("The printers of this computer could not be asked.")?;
        Ok(String::from_utf8_lossy(&out.stdout).into())
    }
    pub fn printers() -> Result<Vec<Printer>> {
        let usual = ask("lpstat", &["-d"])?;
        let usual = usual.trim().strip_prefix("system default destination: ").unwrap_or("").to_owned();
        let all = ask("lpstat", &["-e"])?;
        Ok(all.lines().map(str::trim).filter(|n| !n.is_empty()).map(|name| {
            let (paper, both) = ask("lpoptions", &["-p", name, "-l"]).map(|s| read_options(&s)).unwrap_or_default();
            Printer { name: name.into(), usual: name == usual, paper, both }
        }).collect())
    }
    pub fn send(o: &Order, paper: (f32, f32), turn: Turn, gray: bool, pdf: &[u8]) -> Result<()> {
        let dir = folder()?;
        let file = dir.join("sheets.pdf");
        std::fs::write(&file, pdf).context("The sheets could not be written.")?;
        let out = Command::new("lp").args(lp_args(o, paper, turn, gray, &file)).env("LC_ALL", "C").output();
        // `lp` hands over a copy, so this one is not needed any more.
        let _ = std::fs::remove_dir_all(&dir);
        let out = out.context("The system for printing could not be started.")?;
        if !out.status.success() {
            bail!("The printer did not take the job. {}", String::from_utf8_lossy(&out.stderr).trim());
        }
        Ok(())
    }
}
#[cfg(all(not(windows), not(feature = "devserver")))]
pub use cups::{printers, send};

// The tests type-check it too, but only the app prints with it.
#[cfg(windows)]
#[cfg_attr(any(feature = "devserver", test), allow(dead_code))]
pub mod gdi {
    //! Windows has no way to hand over a PDF, so every sheet is drawn as a picture.
    use super::*;
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Graphics::Printing::*;
    use windows::Win32::Storage::Xps::*;

    fn text(p: PWSTR) -> String {
        if p.is_null() { String::new() } else { unsafe { p.to_string() }.unwrap_or_default() }
    }
    pub fn printers() -> Result<Vec<Printer>> {
        let mut usual = [0u16; 512];
        let mut n = usual.len() as u32;
        let usual = if unsafe { GetDefaultPrinterW(Some(PWSTR(usual.as_mut_ptr())), &mut n) }.as_bool() { String::from_utf16_lossy(&usual[..(n as usize).saturating_sub(1)]) } else { String::new() };
        let flags = PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS;
        let (mut need, mut count) = (0u32, 0u32);
        let _ = unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, None, &mut need, &mut count) };
        if need == 0 {
            return Ok(vec![]);
        }
        // Whole words, because records with pointers go in there.
        let mut room = vec![0u64; (need as usize).div_ceil(8)];
        let bytes = unsafe { std::slice::from_raw_parts_mut(room.as_mut_ptr().cast::<u8>(), room.len() * 8) };
        unsafe { EnumPrintersW(flags, PCWSTR::null(), 4, Some(bytes), &mut need, &mut count) }.context("The printers of this computer could not be asked.")?;
        let all = unsafe { std::slice::from_raw_parts(room.as_ptr().cast::<PRINTER_INFO_4W>(), count as usize) };
        Ok(all.iter().map(|p| {
            let name = text(p.pPrinterName);
            let set = settings(&name).ok();
            let paper = set.as_ref().and_then(|s| {
                let d = unsafe { &(*s.as_ptr().cast::<DEVMODEW>()).Anonymous1.Anonymous1 };
                PAPERS.iter().find(|k| k.3 == d.dmPaperSize).map(|k| (k.1, k.2))
            });
            let both = unsafe { DeviceCapabilitiesW(&HSTRING::from(&*name), PCWSTR::null(), DC_DUPLEX, None, None) };
            Printer { usual: name == usual, paper, both: (both >= 0).then_some(both == 1), name }
        }).collect())
    }
    /// The usual settings of a printer, with the room that its driver wants behind them.
    fn settings(name: &str) -> Result<Vec<u64>> {
        let name = HSTRING::from(name);
        let mut h = PRINTER_HANDLE::default();
        unsafe { OpenPrinterW(&name, &mut h, None) }.context("The printer is not there any more.")?;
        let size = unsafe { DocumentPropertiesW(None, h, &name, None, None, 0) };
        let mut room = vec![0u64; (size.max(0) as usize).max(size_of::<DEVMODEW>()).div_ceil(8)];
        let ok = size > 0 && unsafe { DocumentPropertiesW(None, h, &name, Some(room.as_mut_ptr().cast()), None, DM_OUT_BUFFER.0) } >= 0;
        let _ = unsafe { ClosePrinter(h) };
        if !ok {
            bail!("The printer does not answer.");
        }
        Ok(room)
    }

    /// A job at a printer. It is called off if it is not finished.
    pub struct Job {
        dc: HDC,
        done: bool,
    }
    impl Job {
        /// `to` is only for printers that make a file.
        pub fn start(o: &Order, paper: (f32, f32), turn: Turn, gray: bool, to: Option<&Path>) -> Result<Job> {
            let mut room = settings(&o.printer)?;
            let name = HSTRING::from(&*o.printer);
            unsafe {
                let m = room.as_mut_ptr().cast::<DEVMODEW>();
                let (w, h) = upright(paper);
                let d = &mut (*m).Anonymous1.Anonymous1;
                d.dmOrientation = DMORIENT_PORTRAIT as i16;
                // Every copy is drawn, because many drivers do not know how to repeat or sort them.
                d.dmCopies = 1;
                (*m).dmFields |= DM_ORIENTATION | DM_COPIES | DM_PAPERSIZE | DM_DUPLEX | DM_COLOR;
                match known((w, h)) {
                    Some(k) => d.dmPaperSize = k.3,
                    None => {
                        let tenths = |v: f32| (v * 254.0 / 72.0).round().min(i16::MAX as f32) as i16;
                        d.dmPaperSize = DMPAPER_USER as i16;
                        d.dmPaperWidth = tenths(w);
                        d.dmPaperLength = tenths(h);
                        (*m).dmFields |= DM_PAPERWIDTH | DM_PAPERLENGTH;
                    }
                }
                (*m).dmDuplex = match turn {
                    Turn::One => DMDUP_SIMPLEX,
                    Turn::Long => DMDUP_VERTICAL,
                    Turn::Short => DMDUP_HORIZONTAL,
                };
                (*m).dmColor = if gray { DMCOLOR_MONOCHROME } else { DMCOLOR_COLOR };
                // The driver brings the settings into order.
                let mut h = PRINTER_HANDLE::default();
                OpenPrinterW(&name, &mut h, None).context("The printer is not there any more.")?;
                let fine = DocumentPropertiesW(None, h, &name, Some(m), Some(m), DM_IN_BUFFER.0 | DM_OUT_BUFFER.0);
                let _ = ClosePrinter(h);
                if fine < 0 {
                    bail!("The printer does not take these settings.");
                }
                let dc = CreateDCW(PCWSTR::null(), &name, PCWSTR::null(), Some(m));
                if dc.is_invalid() {
                    bail!("The printer does not answer.");
                }
                let mut job = Job { dc, done: true };
                let (title, file) = (HSTRING::from(&*o.title), to.map(HSTRING::from));
                let info = DOCINFOW { cbSize: size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(title.as_ptr()), lpszOutput: file.as_ref().map_or(PCWSTR::null(), |f| PCWSTR(f.as_ptr())), ..Default::default() };
                if StartDocW(dc, &info) <= 0 {
                    bail!("The printer did not take the job.");
                }
                job.done = false;
                Ok(job)
            }
        }
        /// How finely the sheets are drawn, for paper of this size.
        pub fn dpi(&self, paper: (f32, f32)) -> f32 {
            let most = unsafe { GetDeviceCaps(Some(self.dc), LOGPIXELSX) }.max(72) as f32;
            // Finer pictures of large paper would fill the memory.
            most.min(if paper.0 * paper.1 > 612.0 * 1008.0 { 300.0 } else { 600.0 })
        }
        /// Draws one side of paper. None stays empty.
        pub fn sheet(&mut self, pic: Option<(u32, u32, Vec<u8>)>) -> Result<()> {
            unsafe {
                if StartPage(self.dc) <= 0 {
                    bail!("The printer stopped.");
                }
                if let Some((w, h, mut px)) = pic {
                    px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
                    let caps = |i| GetDeviceCaps(Some(self.dc), i);
                    // Places are counted from where the printer can print, not from the edge of the paper.
                    let (x, y, pw, ph) = (-caps(PHYSICALOFFSETX), -caps(PHYSICALOFFSETY), caps(PHYSICALWIDTH), caps(PHYSICALHEIGHT));
                    SetStretchBltMode(self.dc, HALFTONE);
                    // In stripes, as many drivers fail with one large picture.
                    let at = |row: u32| (row as i64 * ph as i64 / h as i64) as i32;
                    for from in (0..h).step_by(512) {
                        let rows = (h - from).min(512);
                        let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w as i32, biHeight: -(rows as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
                        let part = &px[(from as usize * w as usize * 4)..];
                        let drawn = StretchDIBits(self.dc, x, y + at(from), pw, at(from + rows) - at(from), 0, 0, w as i32, rows as i32, Some(part.as_ptr().cast()), &info, DIB_RGB_COLORS, SRCCOPY);
                        if drawn <= 0 {
                            bail!("The printer could not draw the page.");
                        }
                    }
                }
                if EndPage(self.dc) <= 0 {
                    bail!("The printer stopped.");
                }
            }
            Ok(())
        }
        pub fn finish(mut self) -> Result<()> {
            self.done = true;
            if unsafe { EndDoc(self.dc) } <= 0 {
                bail!("The printer did not take the job.");
            }
            Ok(())
        }
    }
    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                if !self.done {
                    AbortDoc(self.dc);
                }
                let _ = DeleteDC(self.dc);
            }
        }
    }
}
#[cfg(all(windows, not(feature = "devserver")))]
pub use gdi::printers;

#[cfg(test)]
mod tests {
    use super::*;
    fn order() -> Order {
        Order { printer: "Office".into(), title: "-a title".into(), copies: 3, collate: true }
    }
    #[test]
    fn what_lp_is_told() {
        let v = lp_args(&order(), (595.28, 841.89), Turn::One, false, Path::new("/tmp/x.pdf"));
        assert_eq!(v, ["-d", "Office", "-t", "-a title", "-n", "3", "-o", "media=A4", "-o", "sides=one-sided", "-o", "collate=true", "-o", "print-scaling=none", "--", "/tmp/x.pdf"]);
        // Paper that lies on its side is the same paper.
        let v = lp_args(&Order { collate: false, ..order() }, (1008.0, 612.0), Turn::Short, true, Path::new("x")).join(" ");
        assert!(v.contains("media=Legal") && v.contains("sides=two-sided-short-edge") && v.contains("collate=false") && v.contains("print-color-mode=monochrome"), "{v}");
        let v = lp_args(&order(), (300.0, 500.4), Turn::Long, false, Path::new("x")).join(" ");
        assert!(v.contains("media=Custom.300x500") && v.contains("sides=two-sided-long-edge"), "{v}");
    }
    #[test]
    fn what_a_printer_says_of_itself() {
        let said = "PageSize/Media Size: Letter *A4 A5 Custom.WIDTHxHEIGHT\nDuplex/2-Sided Printing: *None DuplexNoTumble DuplexTumble\n";
        assert_eq!(read_options(said), (Some((595.28, 841.89)), Some(true)));
        assert_eq!(read_options("PageSize/Media Size: *Letter.Fullbleed\nDuplex/2-Sided Printing: *None\nPageSizes/x: *A3"), (Some((612.0, 792.0)), Some(false)));
        assert_eq!(read_options(""), (None, None));
    }
    /// Prints into a file with the printer that every Windows has. Nothing comes out on paper.
    #[cfg(windows)]
    #[test]
    fn a_job_through_windows() {
        let name = "Microsoft Print to PDF";
        if !gdi::printers().unwrap().iter().any(|p| p.name == name) {
            eprintln!("left out: {name} is not installed");
            return;
        }
        let to = std::env::temp_dir().join(format!("quillfold-print-{}.pdf", std::process::id()));
        let o = Order { printer: name.into(), title: "Test".into(), copies: 1, collate: true };
        let mut j = gdi::Job::start(&o, (595.28, 841.89), Turn::One, false, Some(&to)).unwrap();
        let (w, h) = (1240u32, 1754u32);
        // The upper half is red.
        let px: Vec<u8> = (0..w * h).flat_map(|k| if k < w * h / 2 { [255, 0, 0, 255] } else { [255; 4] }).collect();
        j.sheet(Some((w, h, px))).unwrap();
        j.sheet(None).unwrap();
        j.finish().unwrap();
        let mut data = vec![];
        for _ in 0..100 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            data = std::fs::read(&to).unwrap_or_default();
            if String::from_utf8_lossy(&data[data.len().saturating_sub(64)..]).contains("%%EOF") {
                break;
            }
        }
        let e = engine::Engine::new(&crate::pdfium_path()).unwrap();
        let mut d = e.open_bytes(data, None).unwrap();
        assert_eq!(d.page_count(), 2);
        let (w, h, px) = d.render(0, 1.0, None).unwrap();
        let at = |x: u32, y: u32| { let k = ((y * w + x) * 4) as usize; [px[k], px[k + 1], px[k + 2]] };
        let (top, low) = (at(w / 2, h / 4), at(w / 2, h * 3 / 4));
        assert!(top[0] > 200 && top[1] < 60 && low[1] > 200, "{top:?} {low:?}");
        let _ = std::fs::remove_file(&to);
    }
}
