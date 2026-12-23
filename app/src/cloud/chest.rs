//! What has to be remembered about connections lies in the key store of the system, with one entry for each account.
//! Some permissions are longer than such an entry may be. They are cut into parts, and the entry then names the parts.
use crate::keys::{self, Secret};
use anyhow::Result;

/// A little less than the 2560 bytes that the key store takes.
const MOST: usize = 2400;

/// A store of small entries.
pub trait Drawer {
    fn get(&self, name: &str) -> Result<Option<Secret>>;
    fn put(&self, name: &str, s: &Secret) -> Result<()>;
    fn drop(&self, name: &str) -> Result<()>;
    fn names(&self) -> Result<Vec<String>>;
}
/// The entries of the key store that belong to one service.
pub struct Store(pub String);
impl Drawer for Store {
    fn get(&self, name: &str) -> Result<Option<Secret>> {
        keys::get(&self.0, name)
    }
    fn put(&self, name: &str, s: &Secret) -> Result<()> {
        keys::set(&self.0, name, s)
    }
    fn drop(&self, name: &str) -> Result<()> {
        keys::remove(&self.0, name)
    }
    fn names(&self) -> Result<Vec<String>> {
        keys::list(&self.0)
    }
}

/// Names of entries have no spaces, so those of the parts cannot be mistaken for them.
fn part(name: &str, set: u32, i: usize) -> String {
    format!("{name} {set}.{i}")
}
/// Which parts an entry names, if it does not hold the data itself. The data always starts with a brace.
fn parts(s: &Secret) -> Option<(u32, usize)> {
    let (set, n) = s.show().split_once('.')?;
    Some((set.parse().ok()?, n.parse().ok()?))
}

pub fn read(d: &impl Drawer, name: &str) -> Result<Option<Secret>> {
    let Some(first) = d.get(name)? else { return Ok(None) };
    let Some((set, n)) = parts(&first) else { return Ok(Some(first)) };
    let mut all = zeroize::Zeroizing::new(String::with_capacity(n * MOST));
    for i in 0..n {
        match d.get(&part(name, set, i))? {
            Some(s) => all.push_str(s.show()),
            None => return Ok(None),
        }
    }
    Ok(Some(Secret::new(&**all)))
}
/// The new parts are there before the entry names them, so that a break in between loses nothing.
pub fn write(d: &impl Drawer, name: &str, data: &Secret) -> Result<()> {
    let old = d.get(name)?.as_ref().and_then(parts);
    let mut rest = data.show();
    if rest.len() <= MOST {
        d.put(name, data)?;
    } else {
        let set = old.map_or(0, |o| o.0.wrapping_add(1));
        let mut n = 0;
        while !rest.is_empty() {
            let mut at = rest.len().min(MOST);
            while !rest.is_char_boundary(at) {
                at -= 1;
            }
            d.put(&part(name, set, n), &Secret::new(&rest[..at]))?;
            (rest, n) = (&rest[at..], n + 1);
        }
        d.put(name, &Secret::new(format!("{set}.{n}")))?;
    }
    sweep(d, name, old)
}
pub fn clear(d: &impl Drawer, name: &str) -> Result<()> {
    let old = d.get(name)?.as_ref().and_then(parts);
    d.drop(name)?;
    sweep(d, name, old)
}
fn sweep(d: &impl Drawer, name: &str, old: Option<(u32, usize)>) -> Result<()> {
    let Some((set, n)) = old else { return Ok(()) };
    (0..n).try_for_each(|i| d.drop(&part(name, set, i)))
}
/// The entries, without their parts.
pub fn names(d: &impl Drawer) -> Result<Vec<String>> {
    Ok(d.names()?.into_iter().filter(|n| !n.contains(' ')).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Breaks once it has taken so many entries.
    struct Breaks(Store, Cell<usize>);
    impl Drawer for Breaks {
        fn get(&self, name: &str) -> Result<Option<Secret>> {
            self.0.get(name)
        }
        fn put(&self, name: &str, s: &Secret) -> Result<()> {
            let left = self.1.get().checked_sub(1).ok_or_else(|| anyhow::anyhow!("It broke."))?;
            self.1.set(left);
            self.0.put(name, s)
        }
        fn drop(&self, name: &str) -> Result<()> {
            self.0.drop(name)
        }
        fn names(&self) -> Result<Vec<String>> {
            self.0.names()
        }
    }
    #[test]
    fn long_entries_are_never_cut_off() {
        let d = Breaks(Store("chest test".into()), Cell::new(99));
        let is = |want: Option<&str>| assert!(read(&d, "a").unwrap().as_ref().map(|s| s.show()) == want);
        is(None);
        let long = format!("{{{}}}", "টোকেন-".repeat(700));
        write(&d, "a", &Secret::new(&*long)).unwrap();
        is(Some(&long));
        assert_eq!(names(&d).unwrap(), ["a"]);
        assert!(d.names().unwrap().len() > 4);
        // A break while a new one is written leaves the old one.
        d.1.set(2);
        assert!(write(&d, "a", &Secret::new("{x}".repeat(3000))).is_err());
        is(Some(&long));
        d.1.set(99);
        write(&d, "a", &Secret::new("{short}")).unwrap();
        is(Some("{short}"));
        write(&d, "a", &Secret::new(&*long)).unwrap();
        clear(&d, "a").unwrap();
        is(None);
        assert!(names(&d).unwrap().is_empty());
    }
}
