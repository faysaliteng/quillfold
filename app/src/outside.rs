//! Pictures that are changed in another program: a copy is opened there, and every time it is saved the window hears of it.
use anyhow::{Context, Result};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The copies. Removed when the app quits.
pub fn dir() -> PathBuf {
    std::env::temp_dir().join(format!("quillfold-pictures-{}", std::process::id()))
}

#[derive(Default)]
struct Watched {
    /// What the document has.
    known: Vec<u8>,
    /// Size and time at the last look. A program may still be writing until they stay the same.
    last: Option<(u64, SystemTime)>,
    done: Option<(u64, SystemTime)>,
    failed: u32,
}
thread_local! {
    static WATCHED: RefCell<HashMap<PathBuf, Watched>> = RefCell::default();
}

/// Writes the picture to a file of its own and shows that in the program `with`, or in the usual one for such files.
pub fn start(data: Vec<u8>, kind: &str, with: Option<&Path>) -> Result<PathBuf> {
    let dir = dir();
    std::fs::create_dir_all(&dir).context("The copy of the picture could not be written.")?;
    #[cfg(unix)]
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let path = (1..).map(|n| dir.join(format!("Picture {n}.{kind}"))).find(|p| !p.exists()).unwrap();
    std::fs::write(&path, &data).context("The copy of the picture could not be written.")?;
    if let Err(e) = open(&path, with) {
        let _ = std::fs::remove_file(&path);
        return Err(e).context("The other app could not be opened.");
    }
    let seen = stamp(&path);
    WATCHED.with(|w| w.borrow_mut().insert(path.clone(), Watched { known: data, last: seen, done: seen, failed: 0 }));
    Ok(path)
}

/// The file next to a copy. Each copy has its own, also where two differ only in their kind.
#[cfg(feature = "devserver")]
fn note(copy: &Path) -> PathBuf {
    let mut n = copy.as_os_str().to_owned();
    n.push(".opened");
    n.into()
}
/// In the test server nothing is opened: a file next to the copy tells what would have been.
#[cfg(feature = "devserver")]
fn open(path: &Path, with: Option<&Path>) -> std::io::Result<()> {
    std::fs::write(note(path), with.map(|w| w.display().to_string()).unwrap_or_default())
}
#[cfg(not(feature = "devserver"))]
fn open(path: &Path, with: Option<&Path>) -> std::io::Result<()> {
    use std::process::Command;
    let mut c = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        if let Some(w) = with {
            c.arg("-a").arg(w);
        }
        c
    } else if cfg!(windows) {
        // The Explorer opens a file as a double-click does.
        Command::new(with.unwrap_or(Path::new("explorer")))
    } else {
        Command::new(with.unwrap_or(Path::new("xdg-open")))
    };
    let mut child = c.arg(path).spawn()?;
    // Only `open` on a Mac ends at once and tells whether it worked.
    if cfg!(target_os = "macos") && !child.wait()?.success() {
        return Err(std::io::Error::other("it did not start"));
    }
    Ok(())
}

fn stamp(p: &Path) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// Whether a copy was saved since the last time: `same`, `new`, or `bad` if it is no picture that can be read.
pub fn look(path: &Path) -> &'static str {
    WATCHED.with(|w| {
        let mut w = w.borrow_mut();
        let Some(x) = w.get_mut(path) else { return "same" };
        let now = stamp(path);
        let settled = now.is_some() && now == x.last;
        x.last = now;
        if !settled || now == x.done {
            return "same";
        }
        let Ok(data) = std::fs::read(path) else { return "same" };
        if data == x.known {
            x.done = now;
            return "same";
        }
        if image::load_from_memory(&data).is_err() {
            // It may only be half written.
            x.failed += 1;
            if x.failed < 3 {
                return "same";
            }
            (x.done, x.failed) = (now, 0);
            return "bad";
        }
        *x = Watched { known: data, last: now, done: now, failed: 0 };
        "new"
    })
}
/// The data of a copy as it was when `look` saw it, whatever the other program does by now.
pub fn data(path: &Path) -> Option<Vec<u8>> {
    WATCHED.with(|w| w.borrow().get(path).map(|x| x.known.clone()))
}
/// Plays the other program: saves `with` over the newest copy. Tells what that copy is and which program was asked for.
#[cfg(feature = "devserver")]
pub fn play(with: Option<&Path>) -> Result<(PathBuf, String)> {
    let copy = WATCHED.with(|w| w.borrow().keys().max_by_key(|p| std::fs::metadata(note(p)).and_then(|m| m.modified()).ok()).cloned()).context("nothing is open")?;
    if let Some(w) = with {
        std::fs::copy(w, &copy)?;
    }
    let asked = std::fs::read_to_string(note(&copy))?;
    Ok((copy, asked))
}
pub fn end(path: &Path) {
    // Only files that were made here are removed.
    if WATCHED.with(|w| w.borrow_mut().remove(path)).is_some() {
        let _ = std::fs::remove_file(path);
        #[cfg(feature = "devserver")]
        let _ = std::fs::remove_file(note(path));
    }
}

#[cfg(all(test, feature = "devserver"))]
mod tests {
    use super::*;
    fn png(c: u8) -> Vec<u8> {
        let mut out = vec![];
        image::RgbImage::from_pixel(3, 3, image::Rgb([c, 0, 0])).write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
        out
    }
    #[test]
    fn a_saved_copy_is_noticed_once_it_is_complete() {
        let p = start(png(1), "png", None).unwrap();
        assert_eq!(std::fs::read(note(&p)).unwrap(), b"");
        assert_eq!((look(&p), look(&p)), ("same", "same"));
        // Half of a file is not taken, the whole one is, and only once.
        let new = png(200);
        std::fs::write(&p, &new[..new.len() / 2]).unwrap();
        assert_eq!((look(&p), look(&p)), ("same", "same"));
        std::fs::write(&p, &new).unwrap();
        assert_eq!((look(&p), look(&p), look(&p)), ("same", "new", "same"));
        assert_eq!(data(&p).unwrap(), new);
        // Saved again without a change.
        std::thread::sleep(std::time::Duration::from_millis(20));
        std::fs::write(&p, &new).unwrap();
        assert!((0..4).all(|_| look(&p) == "same"));
        // Replaced by another file, as many programs do it. In between there is none.
        std::fs::remove_file(&p).unwrap();
        assert_eq!(look(&p), "same");
        std::fs::write(&p, b"not a picture").unwrap();
        assert_eq!((0..7).map(|_| look(&p)).filter(|s| *s == "bad").count(), 1);
        end(&p);
        assert!(!p.exists() && look(&p) == "same");
    }
    #[test]
    fn copies_of_two_kinds_are_not_mixed_up() {
        let (a, b) = (start(png(1), "tif", None).unwrap(), start(png(2), "bmp", Some(Path::new("Paint"))).unwrap());
        assert!(a.file_stem() == b.file_stem() && note(&a) != note(&b));
        assert_eq!(std::fs::read(note(&a)).unwrap(), b"");
        end(&a);
        assert!(b.exists() && std::fs::read(note(&b)).unwrap() == b"Paint");
        end(&b);
    }
}
