//! Spelling, checked by the system. Words never leave this computer.
use anyhow::Result;
use serde::Serialize;

/// A word that the system does not know: its place, counted in characters, and what it may have meant.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Wrong {
    pub at: usize,
    pub len: usize,
    pub guesses: Vec<String>,
}

/// Turns places counted in UTF-16 units into places counted in characters.
fn chars(text: &str, at: usize, len: usize) -> (usize, usize) {
    let (mut units, mut from, mut to) = (0, 0, 0);
    for (i, c) in text.chars().enumerate() {
        if units < at {
            from = i + 1;
        }
        if units < at + len {
            to = i + 1;
        }
        units += c.len_utf16();
    }
    (from, to.max(from) - from)
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use anyhow::Context;
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send, Encode, Encoding};

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Span {
        at: usize,
        len: usize,
    }
    // SAFETY: the same layout as NSRange.
    unsafe impl Encode for Span {
        const ENCODING: Encoding = Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
    }
    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}

    fn string(s: &str) -> Option<Retained<AnyObject>> {
        unsafe {
            let o: *mut AnyObject = msg_send![class!(NSString), alloc];
            let o: *mut AnyObject = msg_send![o, initWithBytes: s.as_ptr().cast::<std::ffi::c_void>(), length: s.len(), encoding: 4usize];
            Retained::from_raw(o)
        }
    }
    fn rust(o: *mut AnyObject) -> String {
        unsafe {
            let c: *const std::ffi::c_char = msg_send![o, UTF8String];
            if c.is_null() { String::new() } else { std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned() }
        }
    }
    fn checker() -> Result<Retained<AnyObject>> {
        let c: Option<Retained<AnyObject>> = unsafe { msg_send![class!(NSSpellChecker), sharedSpellChecker] };
        c.context("The spelling checker of this Mac is not available.")
    }

    pub fn check(text: &str) -> Result<Vec<Wrong>> {
        autoreleasepool(|_| {
            let (c, s) = (checker()?, string(text).context("This text cannot be checked.")?);
            let mut out = vec![];
            let mut from = 0usize;
            // Left to itself, the checker gives up on short texts. So it is told the language of the person,
            // unless the text is written in other letters.
            let latin = text.chars().filter(|c| c.is_alphabetic()).fold(0i32, |n, c| n + if (c as u32) < 0x250 { 1 } else { -1 }) > 0;
            let own: *const AnyObject = if latin { unsafe { msg_send![&*c, language] } } else { std::ptr::null() };
            loop {
                let r: Span = unsafe { msg_send![&*c, checkSpellingOfString: &*s, startingAt: from as isize, language: own, wrap: false, inSpellDocumentWithTag: 0isize, wordCount: std::ptr::null_mut::<isize>()] };
                if r.len == 0 || r.at == isize::MAX as usize || out.len() >= 500 {
                    return Ok(out);
                }
                let list: *mut AnyObject = unsafe { msg_send![&*c, guessesForWordRange: r, inString: &*s, language: own, inSpellDocumentWithTag: 0isize] };
                let n: usize = if list.is_null() { 0 } else { unsafe { msg_send![list, count] } };
                let guesses = (0..n.min(6)).map(|i| rust(unsafe { msg_send![list, objectAtIndex: i] })).collect();
                let (at, len) = chars(text, r.at, r.len);
                out.push(Wrong { at, len, guesses });
                from = r.at + r.len;
            }
        })
    }
    pub fn learn(word: &str) -> Result<()> {
        autoreleasepool(|_| {
            let (c, s) = (checker()?, string(word).context("This word cannot be learned.")?);
            unsafe {
                let _: () = msg_send![&*c, learnWord: &*s];
            }
            Ok(())
        })
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use anyhow::Context;
    use windows::core::{HSTRING, PCWSTR, PWSTR};
    use windows::Win32::Globalization::{GetUserDefaultLocaleName, ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};

    fn checker() -> Result<ISpellChecker> {
        unsafe {
            // Fails harmlessly if this thread has been set up before.
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let f: ISpellCheckerFactory = CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).context("The spelling checker of Windows is not available.")?;
            let mut name = [0u16; 85];
            GetUserDefaultLocaleName(&mut name);
            let own = PCWSTR(name.as_ptr());
            let english = HSTRING::from("en-US");
            let lang = if f.IsSupported(own).is_ok_and(|b| b.as_bool()) { own } else { PCWSTR(english.as_ptr()) };
            f.CreateSpellChecker(lang).context("Windows has no dictionary for your language.")
        }
    }
    unsafe fn take(s: PWSTR) -> String {
        let out = s.to_string().unwrap_or_default();
        CoTaskMemFree(Some(s.0 as _));
        out
    }
    pub fn check(text: &str) -> Result<Vec<Wrong>> {
        let (c, units) = (checker()?, text.encode_utf16().collect::<Vec<_>>());
        let mut out = vec![];
        unsafe {
            let all = c.Check(&HSTRING::from(text))?;
            let mut e = None;
            while out.len() < 500 && all.Next(&mut e).is_ok() {
                let Some(e) = e.take() else { break };
                let (at, len) = (e.StartIndex()? as usize, e.Length()? as usize);
                let word = String::from_utf16_lossy(units.get(at..at + len).unwrap_or_default());
                let mut guesses = vec![];
                if let Ok(list) = c.Suggest(&HSTRING::from(word)) {
                    let mut one = [PWSTR::null()];
                    while guesses.len() < 6 && list.Next(&mut one, None).is_ok() && !one[0].is_null() {
                        guesses.push(take(std::mem::replace(&mut one[0], PWSTR::null())));
                    }
                }
                let (at, len) = chars(text, at, len);
                out.push(Wrong { at, len, guesses });
            }
        }
        Ok(out)
    }
    pub fn learn(word: &str) -> Result<()> {
        Ok(unsafe { checker()?.Add(&HSTRING::from(word)) }?)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use super::*;
    pub fn check(_: &str) -> Result<Vec<Wrong>> {
        anyhow::bail!("This system has no spelling checker that can be used here.")
    }
    pub fn learn(_: &str) -> Result<()> {
        check("").map(drop)
    }
}
pub use system::{check, learn};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_counted_in_characters() {
        assert_eq!(chars("a😀 teh", 4, 3), (3, 3));
        assert_eq!(chars("teh", 0, 3), (0, 3));
    }
    #[cfg(target_os = "macos")]
    #[test]
    fn the_system_finds_a_wrong_word() {
        let w = check("😀 This sentense is fine.").unwrap();
        assert!(w.iter().any(|w| (w.at, w.len) == (7, 8) && w.guesses.contains(&"sentence".to_string())), "{w:?}");
    }
}
