//! The key store of the system itself. This writes into it, so it only runs on a computer that is thrown away afterwards:
//! `check.yml` prepares one and says so with QUILLFOLD_REAL_KEYS. All other tests keep their secrets in memory.
#![cfg(all(not(feature = "devserver"), any(target_os = "macos", windows)))]
use editor::keys::{get, has, list, remove, set, Secret};
use std::process::Command;

const ONE: &str = "Test of the store";
const TWO: &str = "Test of the store, two";
const HERE: &str = "https://one.example/v1";
const THERE: &str = "https://two.example/v1";

fn kept(service: &str, address: &str) -> Option<String> {
    get(service, address).unwrap().map(|s| s.show().to_owned())
}
fn clear() {
    for service in [ONE, TWO] {
        for address in [HERE, THERE] {
            remove(service, address).unwrap();
        }
    }
}
/// Asks a program of the system whether the entry is there. Without this, a store in memory would pass as well.
fn system_knows(service: &str, address: &str) -> bool {
    let service = format!("Quillfold {service}");
    if cfg!(windows) {
        let out = Command::new("cmdkey").arg("/list").output().unwrap();
        let name = format!("{address}.{service}");
        return String::from_utf8_lossy(&out.stdout).lines().any(|l| l.trim_end().ends_with(&name));
    }
    Command::new("security").args(["find-generic-password", "-s", &service, "-a", address]).output().unwrap().status.success()
}

/// Also when a check has failed.
struct Cleaned;
impl Drop for Cleaned {
    fn drop(&mut self) {
        clear();
    }
}

#[test]
#[ignore = "writes into the key store of this computer"]
fn the_store_of_the_system_keeps_secrets() {
    assert_eq!(std::env::var("QUILLFOLD_REAL_KEYS").as_deref(), Ok("1"), "only for computers that are thrown away");
    clear();
    let _cleaned = Cleaned;

    assert_eq!(kept(ONE, HERE), None);
    assert!(!has(ONE, HERE).unwrap() && !system_knows(ONE, HERE));
    remove(ONE, HERE).unwrap();

    set(ONE, HERE, &Secret::new("made-up-1")).unwrap();
    assert_eq!(kept(ONE, HERE).as_deref(), Some("made-up-1"));
    assert!(has(ONE, HERE).unwrap() && system_knows(ONE, HERE));

    // A new one takes the place of the old one. Letters of all kinds and the longest that is allowed come back whole.
    let longest = "k".repeat(2560);
    for secret in ["made-up-2", "möglich 键 🔑", &longest] {
        set(ONE, HERE, &Secret::new(secret)).unwrap();
        assert_eq!(kept(ONE, HERE).as_deref(), Some(secret));
    }
    assert_eq!(list(ONE).unwrap(), [HERE]);

    // Another address and another service are other entries.
    assert_eq!((kept(ONE, THERE), kept(TWO, HERE)), (None, None));
    assert!(!has(TWO, HERE).unwrap());
    set(ONE, THERE, &Secret::new("made-up-3")).unwrap();
    set(TWO, HERE, &Secret::new("made-up-4")).unwrap();
    assert_eq!(list(ONE).unwrap(), [HERE, THERE]);
    assert_eq!(list(TWO).unwrap(), [HERE]);

    remove(ONE, HERE).unwrap();
    assert_eq!(kept(ONE, HERE), None);
    assert!(!has(ONE, HERE).unwrap() && !system_knows(ONE, HERE));
    assert_eq!(kept(ONE, THERE).as_deref(), Some("made-up-3"));
    assert_eq!(kept(TWO, HERE).as_deref(), Some("made-up-4"));

    remove(ONE, THERE).unwrap();
    remove(TWO, HERE).unwrap();
    assert!(list(ONE).unwrap().is_empty() && list(TWO).unwrap().is_empty());
}
