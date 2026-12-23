//! Files and folders that the person at this computer trusts. The window keeps the list; what lies inside is decided here.
use crate::arg;
use anyhow::{bail, Context, Result};
use engine::{Doc, RiskKind, COMMON};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

#[derive(serde::Deserialize, serde::Serialize)]
struct Place {
    path: PathBuf,
    folder: bool,
}

/// The one true way to a file: without links and `..`, and with the letter case that is on the disk.
fn real(p: &Path) -> std::io::Result<PathBuf> {
    p.canonicalize()
}
/// How it is shown and kept: without the sign with which Windows marks such a way.
fn shown(p: &Path) -> String {
    let s = p.display().to_string();
    match s.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => s.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(s),
    }
}

fn place(path: &Path) -> Result<Value> {
    let p = real(path).with_context(|| format!("Could not find {}", path.display()))?;
    let folder = p.is_dir();
    if p.parent().is_none() {
        bail!("That is a whole disk. Choose a folder on it.");
    }
    Ok(json!({ "path": shown(&p), "folder": folder, "shown": shown(&p) }))
}

/// The first place on the list that covers this file.
fn trusts(places: &[Place], file: &Path) -> Option<usize> {
    // Windows can write the same way with and without its sign, so both are compared without it.
    let plain = |p: &Path| PathBuf::from(shown(p));
    let file = plain(&real(file).ok().filter(|f| f.is_file())?);
    places.iter().position(|p| {
        // The true way of a file never leads through a link, so one that is put where the place was gets no trust.
        if p.folder { p.path.parent().is_some() && p.path.is_dir() && file.starts_with(plain(&p.path)) } else { file == plain(&p.path) }
    })
}

pub fn alone(cmd: &str, a: &Value) -> Result<Option<Value>> {
    Ok(match cmd {
        "place" => Some(place(&arg::<PathBuf>(a, "path")?)?),
        _ => None,
    })
}
pub fn run(d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Value>> {
    Ok(Some(match cmd {
        "trusted_place" => json!(d.path.as_deref().and_then(|p| trusts(&arg::<Vec<Place>>(a, "places").ok()?, p))),
        "active" => {
            let all = d.risks()?;
            let count = |k: RiskKind| all.iter().filter(|r| r.kind == k && r.what != COMMON).count();
            let (scripts, starts) = (count(RiskKind::Script), count(RiskKind::Launch));
            // The same file can be in the list and on a page.
            let programs: BTreeSet<_> = d.attachments()?.into_iter().filter(|x| x.program).map(|x| (x.name, x.size)).collect();
            json!({ "scripts": scripts, "starts": starts, "programs": programs.len() })
        }
        _ => return Ok(None),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Room(PathBuf);
    impl Room {
        fn new(name: &str) -> Room {
            let at = std::env::temp_dir().join(format!("quillfold-places-{}-{name}", std::process::id()));
            for d in ["Contracts/2026", "Contracts2", "Other"] {
                std::fs::create_dir_all(at.join(d)).unwrap();
            }
            for f in ["Contracts/a.pdf", "Contracts/2026/b.pdf", "Contracts2/a.pdf", "Other/a.pdf", "Other/aa.pdf", "Contracts.pdf"] {
                std::fs::write(at.join(f), "x").unwrap();
            }
            Room(PathBuf::from(shown(&real(&at).unwrap())))
        }
        fn trust(&self, p: &str) -> Place {
            serde_json::from_value(place(&self.0.join(p)).unwrap()).unwrap()
        }
    }
    impl Drop for Room {
        fn drop(&mut self) {
            std::fs::remove_dir_all(&self.0).ok();
        }
    }

    #[test]
    fn a_folder_covers_what_is_in_it_and_nothing_else() {
        let r = Room::new("inside");
        let list = [r.trust("Contracts")];
        let ok = |p: &str| trusts(&list, &r.0.join(p)).is_some();
        assert!(ok("Contracts/a.pdf") && ok("Contracts/2026/b.pdf"));
        // Names that only start the same, and ways that lead out again.
        for p in ["Contracts2/a.pdf", "Contracts.pdf", "Other/a.pdf", "Contracts/../Other/a.pdf", "Contracts/2026/../../Contracts2/a.pdf", "Contracts/none.pdf", "Contracts/2026", "Contracts"] {
            assert!(!ok(p), "{p}");
        }
        assert!(ok("Other/../Contracts/a.pdf"));
        assert_eq!(trusts(&[], &r.0.join("Contracts/a.pdf")), None);
        // A list that was kept with the sign of Windows still counts.
        let signed = [Place { path: real(&r.0.join("Contracts")).unwrap(), folder: true }, Place { path: real(&r.0.join("Other/a.pdf")).unwrap(), folder: false }];
        assert_eq!((trusts(&signed, &r.0.join("Contracts/a.pdf")), trusts(&signed, &r.0.join("Other/a.pdf"))), (Some(0), Some(1)));
        assert_eq!(trusts(&signed, &r.0.join("Contracts2/a.pdf")), None);
    }

    #[test]
    fn a_file_covers_only_itself() {
        let r = Room::new("file");
        let list = [r.trust("Contracts/a.pdf"), r.trust("Other/a.pdf")];
        assert_eq!(trusts(&list, &r.0.join("Other/a.pdf")), Some(1));
        for p in ["Contracts/2026/b.pdf", "Other/aa.pdf", "Contracts2/a.pdf"] {
            assert_eq!(trusts(&list, &r.0.join(p)), None, "{p}");
        }
        // A folder that takes the place of the file is not what was trusted.
        std::fs::remove_file(r.0.join("Other/a.pdf")).unwrap();
        std::fs::create_dir(r.0.join("Other/a.pdf")).unwrap();
        std::fs::write(r.0.join("Other/a.pdf/in.pdf"), "x").unwrap();
        assert_eq!(trusts(&list, &r.0.join("Other/a.pdf/in.pdf")), None);
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_carry_trust() {
        use std::os::unix::fs::symlink;
        let r = Room::new("links");
        let list = [r.trust("Contracts")];
        // A link in the folder to a file outside, and to a folder outside.
        symlink(r.0.join("Other/a.pdf"), r.0.join("Contracts/link.pdf")).unwrap();
        symlink(r.0.join("Other"), r.0.join("Contracts/way")).unwrap();
        assert_eq!(trusts(&list, &r.0.join("Contracts/link.pdf")), None);
        assert_eq!(trusts(&list, &r.0.join("Contracts/way/a.pdf")), None);
        // A link outside to a file in it leads to the trusted file itself.
        symlink(r.0.join("Contracts/a.pdf"), r.0.join("Other/in.pdf")).unwrap();
        assert_eq!(trusts(&list, &r.0.join("Other/in.pdf")), Some(0));
        // The place itself is replaced by a link.
        std::fs::rename(r.0.join("Contracts"), r.0.join("Old")).unwrap();
        symlink(r.0.join("Other"), r.0.join("Contracts")).unwrap();
        assert_eq!(trusts(&list, &r.0.join("Contracts/a.pdf")), None);
        // What is chosen through a link is kept as what it leads to.
        assert_eq!(r.trust("Contracts").path, r.0.join("Other"));
    }

    /// On these systems the case of letters does not tell files apart.
    #[cfg(any(windows, target_os = "macos"))]
    #[test]
    fn the_case_of_letters_does_not_matter_where_the_system_ignores_it() {
        let r = Room::new("case");
        if !r.0.join("CONTRACTS").exists() {
            return;
        }
        let list = [r.trust("cONTRACTS"), r.trust("OTHER/A.PDF")];
        assert_eq!(list[0].path, r.0.join("Contracts"));
        assert_eq!(trusts(&list, &r.0.join("CONTRACTS/A.pdf")), Some(0));
        assert_eq!(trusts(&list, &r.0.join("Other/a.PDF")), Some(1));
        assert_eq!(trusts(&list, &r.0.join("CONTRACTS2/A.pdf")), None);
    }

    #[test]
    fn a_whole_disk_is_refused() {
        let root = std::env::temp_dir().ancestors().last().unwrap().to_owned();
        assert!(place(&root).unwrap_err().to_string().contains("whole disk"));
        assert!(place(Path::new("/no such place")).is_err());
        let list = [Place { path: real(&root).unwrap(), folder: true }];
        let r = Room::new("disk");
        assert_eq!(trusts(&list, &r.0.join("Other/a.pdf")), None);
    }

    #[test]
    fn windows_ways_are_shown_as_people_know_them() {
        assert_eq!(shown(Path::new(r"\\?\C:\Work\a.pdf")), r"C:\Work\a.pdf");
        assert_eq!(shown(Path::new(r"\\?\UNC\server\share\a.pdf")), r"\\server\share\a.pdf");
        assert_eq!(shown(Path::new("/Work/a.pdf")), "/Work/a.pdf");
    }
}
