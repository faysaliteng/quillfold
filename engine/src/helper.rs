//! Office files become PDFs with the help of a program that is already on this computer.
use anyhow::{anyhow, bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Settings for one run: nothing in the file is carried out, and nothing is fetched. The proxy does not exist.
const SETTINGS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<oor:items xmlns:oor="http://openoffice.org/2001/registry" xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance">
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="MacroSecurityLevel" oor:op="fuse"><value>3</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="DisableMacrosExecution" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="DisableActiveContent" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Common/Security/Scripting"><prop oor:name="BlockUntrustedRefererLinks" oor:op="fuse"><value>true</value></prop></item>
<item oor:path="/org.openoffice.Office.Writer/Content/Update"><prop oor:name="Link" oor:op="fuse"><value>0</value></prop></item>
<item oor:path="/org.openoffice.Office.Calc/Content/Update"><prop oor:name="Link" oor:op="fuse"><value>2</value></prop></item>
<item oor:path="/org.openoffice.Inet/Settings"><prop oor:name="ooInetProxyType" oor:op="fuse"><value>2</value></prop></item>
<item oor:path="/org.openoffice.Inet/Settings"><prop oor:name="ooInetHTTPProxyName" oor:op="fuse"><value>127.0.0.1</value></prop></item>
<item oor:path="/org.openoffice.Inet/Settings"><prop oor:name="ooInetHTTPProxyPort" oor:op="fuse"><value>9</value></prop></item>
<item oor:path="/org.openoffice.Inet/Settings"><prop oor:name="ooInetHTTPSProxyName" oor:op="fuse"><value>127.0.0.1</value></prop></item>
<item oor:path="/org.openoffice.Inet/Settings"><prop oor:name="ooInetHTTPSProxyPort" oor:op="fuse"><value>9</value></prop></item>
<item oor:path="/org.openoffice.Inet/Settings"><prop oor:name="ooInetNoProxy" oor:op="fuse"><value></value></prop></item>
</oor:items>"#;
const LIMIT: Duration = Duration::from_secs(300);
/// Files that the text tool of macOS can read.
const TEXTUTIL: [&str; 4] = ["doc", "docx", "rtf", "odt"];
pub(crate) const OFFICE: [&str; 17] = ["doc", "docx", "docm", "dot", "dotx", "rtf", "odt", "xls", "xlsx", "xlsm", "ods", "ppt", "pptx", "pptm", "ppsx", "odp", "odg"];

/// A folder for one job. It goes away with the job.
pub(crate) struct Folder(pub PathBuf);
impl Folder {
    pub fn new() -> Result<Folder> {
        let mut b = [0u8; 8];
        getrandom::fill(&mut b).map_err(|e| anyhow!("{e}"))?;
        let f = std::env::temp_dir().join(format!("quillfold-{:016x}", u64::from_le_bytes(b)));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut d = std::fs::DirBuilder::new();
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut d, 0o700);
        d.create(&f).context("No temporary folder could be made.")?;
        Ok(Folder(f))
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A conversion that runs in another program.
pub struct Helper {
    child: Child,
    folder: Folder,
    since: Instant,
    /// The program only made a simple page of text.
    pub simple: bool,
}

/// Where LibreOffice is, if it is installed.
fn libre_office() -> Option<PathBuf> {
    let env = |v: &str| std::env::var_os(v).map(PathBuf::from);
    let mut places = vec![];
    if cfg!(target_os = "macos") {
        let app = "Applications/LibreOffice.app/Contents/MacOS/soffice";
        places.push(Path::new("/").join(app));
        places.extend(env("HOME").map(|h| h.join(app)));
    } else if cfg!(windows) {
        places.extend(["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|v| env(v)).map(|p| p.join("LibreOffice").join("program").join("soffice.exe")));
    } else {
        places.extend(env("PATH").iter().flat_map(std::env::split_paths).map(|p| p.join("soffice")));
    }
    places.into_iter().find(|p| p.is_file())
}
fn quiet(c: &mut Command) -> &mut Command {
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(c, 0x0800_0000); // No console window.
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
}

impl Helper {
    pub fn start(path: &Path) -> Result<Helper> {
        Helper::start_with(path, libre_office())
    }
    fn start_with(path: &Path, office: Option<PathBuf>) -> Result<Helper> {
        let ending = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
        let folder = Folder::new()?;
        // A copy, so that the file is neither locked nor given a name that reads like an option.
        let copy = folder.0.join(format!("file.{ending}"));
        std::fs::copy(path, &copy).with_context(|| format!("Could not read {}", path.display()))?;
        let mut simple = false;
        let mut c = if let Some(program) = office {
            let profile = folder.0.join("profile");
            std::fs::create_dir_all(profile.join("user"))?;
            std::fs::write(profile.join("user").join("registrymodifications.xcu"), SETTINGS)?;
            let mut c = Command::new(program);
            c.arg(format!("-env:UserInstallation={}", file_url(&profile)));
            c.args(["--headless", "--norestore", "--nologo", "--nodefault", "--nolockcheck", "--convert-to", "pdf", "--outdir"]).arg(&folder.0).arg(&copy);
            c
        } else if cfg!(target_os = "macos") && TEXTUTIL.contains(&ending.as_str()) {
            simple = true;
            let mut c = Command::new("/usr/bin/textutil");
            c.args(["-convert", "html", "-output"]).arg(folder.0.join("file.html")).arg(&copy);
            c
        } else {
            bail!("Turning this kind of file into a PDF needs LibreOffice, which is free. Install it from libreoffice.org and try again, or save the file as PDF in the program it was made with.");
        };
        let child = quiet(&mut c).spawn().context("The program that reads this file could not be started.")?;
        Ok(Helper { child, folder, since: Instant::now(), simple })
    }
    /// The new file, once it is ready. It lasts as long as the helper.
    pub fn poll(&mut self) -> Result<Option<PathBuf>> {
        if self.child.try_wait()?.is_none() {
            if self.since.elapsed() > LIMIT {
                bail!("This file took too long to read.");
            }
            return Ok(None);
        }
        let out = self.folder.0.join(if self.simple { "file.html" } else { "file.pdf" });
        if !out.is_file() {
            bail!("This file could not be read. It may be damaged or protected with a password.");
        }
        Ok(Some(out))
    }
}
impl Drop for Helper {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            // On Windows the work is done by a second program that the first one starts.
            #[cfg(windows)]
            let _ = quiet(Command::new("taskkill").args(["/F", "/T", "/PID", &self.child.id().to_string()])).status();
            let _ = self.child.kill();
        }
        let _ = self.child.wait();
    }
}
fn file_url(p: &Path) -> String {
    let s = p.to_string_lossy().replace('\\', "/");
    let mut o = String::from(if s.starts_with('/') { "file://" } else { "file:///" });
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"/:-_.~".contains(&b) { o.push(b as char) } else { o += &format!("%{b:02X}") }
    }
    o
}

/// Turns a picture that only the system can read into a JPEG.
#[cfg(target_os = "macos")]
pub(crate) fn system_picture(path: &Path) -> Result<Vec<u8>> {
    let folder = Folder::new()?;
    let (from, to) = (folder.0.join("in"), folder.0.join("out.jpg"));
    std::fs::copy(path, &from)?;
    let done = quiet(Command::new("/usr/bin/sips").args(["-s", "format", "jpeg", "-s", "formatOptions", "92"]).arg(&from).arg("--out").arg(&to)).status()?;
    if !done.success() {
        bail!("This picture could not be read.");
    }
    std::fs::read(&to).context("This picture could not be read.")
}
#[cfg(not(target_os = "macos"))]
pub(crate) fn system_picture(_: &Path) -> Result<Vec<u8>> {
    bail!("Pictures of this kind can only be read on a Mac. Save it as JPEG or PNG first.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_libre_office() {
        let here = Folder::new().unwrap();
        let file = |n: &str, t: &str| {
            let p = here.0.join(n);
            std::fs::write(&p, t).unwrap();
            p
        };
        let e = Helper::start_with(&file("a.xlsx", "x"), None).err().unwrap();
        assert!(e.to_string().contains("needs LibreOffice"));
        let letter = file("a b.rtf", r"{\rtf1 A {\b lantern} for you}");
        if cfg!(target_os = "macos") {
            let mut h = Helper::start_with(&letter, None).unwrap();
            assert!(h.simple);
            let out = loop {
                match h.poll().unwrap() {
                    Some(p) => break p,
                    None => std::thread::sleep(Duration::from_millis(20)),
                }
            };
            assert!(std::fs::read_to_string(&out).unwrap().contains("<b>lantern</b>"));
            // Nothing stays behind.
            drop(h);
            assert!(!out.exists() && !out.parent().unwrap().exists());
        } else {
            assert!(Helper::start_with(&letter, None).is_err());
        }
    }

    #[test]
    fn urls_of_folders() {
        assert_eq!(file_url(Path::new("/a b/é")), "file:///a%20b/%C3%A9");
        assert_eq!(file_url(Path::new("C:\\Temp\\x")), "file:///C:/Temp/x");
    }
}
