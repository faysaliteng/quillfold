//! A new message with a file attached, in the mail program of the computer. Nothing is sent from here: the person
//! chooses to whom, and presses Send there.
use anyhow::{Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use std::path::{Path, PathBuf};

/// The files that were handed to the mail program. Removed when the app quits.
pub fn dir() -> PathBuf {
    std::env::temp_dir().join(format!("quillfold-mail-{}", std::process::id()))
}

/// Makes a new message with this file. The mail program reads it from a folder that nobody else can read.
pub fn draft(name: &str, pdf: &[u8], subject: &str) -> Result<()> {
    let dir = dir();
    std::fs::create_dir_all(&dir).context("The file for the message could not be written.")?;
    #[cfg(unix)]
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let own = (1..).map(|n| dir.join(n.to_string())).find(|p| !p.exists()).unwrap();
    std::fs::create_dir(&own).context("The file for the message could not be written.")?;
    let file = own.join(name);
    std::fs::write(&file, pdf).context("The file for the message could not be written.")?;
    start(&file, name, pdf, subject)
}

/// Words in a header line that may hold any letters, in pieces that are short enough for a line.
fn header(text: &str) -> String {
    if text.bytes().all(|b| (32..127).contains(&b)) && !text.contains("=?") && text.len() < 60 {
        return text.into();
    }
    let mut parts = vec![String::new()];
    for c in text.chars().map(|c| if c.is_control() { ' ' } else { c }) {
        if parts.last().unwrap().len() + c.len_utf8() > 42 {
            parts.push(String::new());
        }
        parts.last_mut().unwrap().push(c);
    }
    parts.iter().map(|p| format!("=?UTF-8?B?{}?=", BASE64_STANDARD.encode(p))).collect::<Vec<_>>().join("\r\n ")
}
/// A message as a file. `X-Unsent` tells mail programs that it is a draft.
fn message(name: &str, pdf: &[u8], subject: &str) -> Vec<u8> {
    let coded: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    // For programs that do not know the longer form.
    let plain: String = name.chars().map(|c| if c.is_ascii() && !c.is_ascii_control() && !"\"\\".contains(c) { c } else { '_' }).collect();
    let data = BASE64_STANDARD.encode(pdf);
    // Does not come up in base64, and hardly anywhere else.
    let line = "=_quillfold_part";
    let mut out = format!(
        "X-Unsent: 1\r\nSubject: {}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"{line}\"\r\n\r\n--{line}\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n\r\n--{line}\r\nContent-Type: application/pdf\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=\"{plain}\";\r\n filename*=UTF-8''{coded}\r\n\r\n",
        header(subject)
    )
    .into_bytes();
    for l in data.as_bytes().chunks(76) {
        out.extend(l);
        out.extend(b"\r\n");
    }
    out.extend(format!("--{line}--\r\n").bytes());
    out
}
/// Writes the message next to the file.
fn as_file(file: &Path, name: &str, pdf: &[u8], subject: &str) -> Result<PathBuf> {
    let eml = file.with_extension("eml");
    std::fs::write(&eml, message(name, pdf, subject)).context("The message could not be written.")?;
    Ok(eml)
}

/// In the test server no program is opened. The draft stays where the tests find it.
#[cfg(feature = "devserver")]
fn start(file: &Path, name: &str, pdf: &[u8], subject: &str) -> Result<()> {
    *play::LAST.lock().unwrap() = Some(as_file(file, name, pdf, subject)?);
    Ok(())
}
#[cfg(feature = "devserver")]
pub mod play {
    use super::*;
    pub(super) static LAST: std::sync::Mutex<Option<PathBuf>> = std::sync::Mutex::new(None);
    /// Moves the newest message to a place where the tests read it.
    pub fn drafted(to: &Path) -> Result<()> {
        let eml = LAST.lock().unwrap().take().context("there is no message")?;
        std::fs::copy(&eml, to)?;
        std::fs::remove_dir_all(eml.parent().context("no folder")?)?;
        Ok(())
    }
}

#[cfg(all(target_os = "macos", not(feature = "devserver")))]
fn start(file: &Path, name: &str, pdf: &[u8], subject: &str) -> Result<()> {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool};
    use objc2::{class, msg_send, sel};
    use std::ffi::CString;
    // The sharing service of the system starts a message in the mail program that the person uses.
    let ready = unsafe {
        let text = |s: &str| -> Option<Retained<AnyObject>> { msg_send![class!(NSString), stringWithUTF8String: CString::new(s).ok()?.as_ptr()] };
        (|| {
            let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*text(file.to_str()?)?];
            let items: Retained<AnyObject> = msg_send![class!(NSArray), arrayWithObject: &*url];
            let service: Option<Retained<AnyObject>> = msg_send![class!(NSSharingService), sharingServiceNamed: &*text("com.apple.share.Mail.compose")?];
            let service = service?;
            let can: Bool = msg_send![&service, canPerformWithItems: &*items];
            if !can.as_bool() {
                return None;
            }
            let _: () = msg_send![&service, setSubject: &*text(subject)?];
            // This is the thread of the engine. Windows belong to the main one.
            let _: () = msg_send![&service, performSelectorOnMainThread: sel!(performWithItems:), withObject: &*items, waitUntilDone: Bool::NO];
            // It is needed for as long as the message is open, and nobody says when that ends.
            std::mem::forget(service);
            Some(())
        })()
    };
    if ready.is_some() {
        return Ok(());
    }
    let eml = as_file(file, name, pdf, subject)?;
    let done = std::process::Command::new("/usr/bin/open").arg(eml).status().context("No mail program could be opened.")?;
    anyhow::ensure!(done.success(), "No mail program is set up on this computer. Save the file and attach it to a message yourself.");
    Ok(())
}

#[cfg(all(windows, not(feature = "devserver")))]
fn start(file: &Path, name: &str, pdf: &[u8], subject: &str) -> Result<()> {
    let eml = as_file(file, name, pdf, subject)?;
    let (file, name, subject) = (file.to_path_buf(), name.to_owned(), subject.to_owned());
    // The window for the message stays open until it is sent, so this waits on a thread of its own.
    std::thread::spawn(move || {
        if !simple_mapi(&file, &name, &subject) {
            // Programs that do not know this way open a draft from a file.
            let _ = std::process::Command::new("explorer").arg(eml).spawn();
        }
    });
    Ok(())
}
/// Asks the mail program for a new message. False if there is none that takes this.
#[cfg(all(windows, not(feature = "devserver")))]
fn simple_mapi(file: &Path, name: &str, subject: &str) -> bool {
    use windows::core::{s, w, HSTRING, PWSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    use windows::Win32::System::Mapi::{MapiFileDescW, MapiMessageW};
    type Send = unsafe extern "system" fn(usize, usize, *const MapiMessageW, u32, u32) -> u32;
    const LOGON_UI: u32 = 1;
    const DIALOG: u32 = 8;
    let (path, name, subject) = (HSTRING::from(file), HSTRING::from(name), HSTRING::from(subject));
    let text = |s: &HSTRING| PWSTR(s.as_ptr().cast_mut());
    unsafe {
        let Ok(lib) = LoadLibraryW(w!("mapi32.dll")) else { return false };
        let Some(send) = GetProcAddress(lib, s!("MAPISendMailW")) else { return false };
        let send: Send = std::mem::transmute(send);
        let mut file = MapiFileDescW { nPosition: u32::MAX, lpszPathName: text(&path), lpszFileName: text(&name), ..Default::default() };
        let mail = MapiMessageW { lpszSubject: text(&subject), nFileCount: 1, lpFiles: &mut file, ..Default::default() };
        // 0: sent or put away. 1: the person closed the message.
        send(0, 0, &mail, LOGON_UI | DIALOG, 0) <= 1
    }
}

#[cfg(all(not(target_os = "macos"), not(windows), not(feature = "devserver")))]
fn start(file: &Path, name: &str, pdf: &[u8], subject: &str) -> Result<()> {
    let _ = (name, pdf);
    std::process::Command::new("xdg-email").arg("--subject").arg(subject).arg("--attach").arg(file).spawn().context("No mail program could be opened.")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_message_as_a_file() {
        let pdf: Vec<u8> = (0..=255).cycle().take(1000).collect();
        let m = String::from_utf8(message("Größe \"1\" & 報告.pdf", &pdf, "Übersicht über die Zahlen des letzten Jahres, für alle\r\nBcc: x@example.com")).unwrap();
        assert!(m.lines().all(|l| l.len() <= 998) && m.split("\r\n").all(|l| !l.contains('\n')));
        // Nothing in the subject can become a line of its own.
        let head = m.split("\r\n\r\n").next().unwrap();
        assert!(!head.contains("Bcc") && head.starts_with("X-Unsent: 1\r\n"), "{head}");
        assert!(m.contains("filename=\"Gr__e _1_ & __.pdf\";\r\n filename*=UTF-8''Gr%C3%B6%C3%9Fe%20%221%22%20%26%20%E5%A0%B1%E5%91%8A.pdf"), "{m}");
        let body: String = m.split("\r\n\r\n").nth(3).unwrap().split("--=_").next().unwrap().split_whitespace().collect();
        assert_eq!(BASE64_STANDARD.decode(body).unwrap(), pdf);
        assert_eq!(header("Plans 2027"), "Plans 2027");
    }
}
