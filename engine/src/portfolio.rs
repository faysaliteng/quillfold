//! Portfolios: one PDF that holds other files, which stay as they are, and shows them as a list.
use crate::attach::{listed, seat, set_listed};
use crate::{drawn::stamp, file::*, lock, Doc, Engine, Paper, Source};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object};
use std::path::Path;

/// A file on its way into a document.
pub struct NewFile {
    pub name: String,
    pub data: Vec<u8>,
    /// When it was changed last, as PDF writes it. Empty if that is not known.
    pub date: String,
    pub note: String,
}
impl NewFile {
    pub fn read(path: &Path) -> Result<NewFile> {
        let name = path.file_name().context("Choose a file.")?.to_string_lossy().into_owned();
        let data = std::fs::read(path).with_context(|| format!("Could not read {}", path.display()))?;
        let date = std::fs::metadata(path).and_then(|m| m.modified()).map(stamp).unwrap_or_default();
        Ok(NewFile { name, data, date, note: String::new() })
    }
}

const COVER: &str = "<p>This PDF is a portfolio: a collection of files that stay as they are.</p><p>If you see only this page, open the list of attachments of your PDF program. The files are there.</p>";

/// What a list of files shows, for programs that know portfolios.
fn collection() -> Dictionary {
    let field = |kind: &str, name: &str, order: i64| dictionary! { "Type" => "CollectionField", "Subtype" => kind, "N" => text_string(name), "O" => order };
    dictionary! {
        "Type" => "Collection",
        "View" => "D",
        "Schema" => dictionary! { "Type" => "CollectionSchema", "File" => field("F", "Name", 0), "About" => field("Desc", "Description", 1), "Changed" => field("ModDate", "Changed", 2), "Size" => field("Size", "Size", 3) },
        "Sort" => dictionary! { "Type" => "CollectionSort", "S" => "File", "A" => true },
    }
}

impl Engine {
    /// A new portfolio with these files. Its only page says what it is, for programs that show nothing but pages.
    pub fn portfolio(&self, title: &str, files: &[NewFile]) -> Result<Doc> {
        if files.is_empty() {
            bail!("Choose the files for the portfolio.");
        }
        let title = title.replace('&', "&amp;").replace('<', "&lt;");
        let mut d = self.typeset(Source::Html, &format!("<h1>{title}</h1>{COVER}"), None, &Paper { numbers: false, ..Paper::default() })?;
        d.add_files(files)?;
        d.set_portfolio(true)?;
        Ok(d)
    }
}

fn is_portfolio(f: &Document) -> bool {
    f.catalog().is_ok_and(|c| dict(f, c, "Collection").is_some())
}

impl Doc {
    /// Whether the document is a portfolio, not pages with some files attached.
    pub fn is_portfolio(&self) -> Result<bool> {
        Ok(is_portfolio(&self.parsed()?))
    }
    /// Makes a document with attachments a portfolio, or a portfolio an ordinary document again.
    pub fn set_portfolio(&mut self, on: bool) -> Result<()> {
        self.change(if on { "Make portfolio" } else { "Make ordinary PDF" }, lock::MODIFY, |d| {
            d.surgery(|f| {
                let c = f.catalog_mut()?;
                if on {
                    c.set("Collection", collection());
                    c.set("PageMode", "UseAttachments");
                } else {
                    c.remove(b"Collection");
                    c.remove(b"PageMode");
                }
                Ok(())
            })
        })
    }
    /// Attaches several files in one step.
    pub fn add_files(&mut self, files: &[NewFile]) -> Result<()> {
        self.change(if files.len() == 1 { "Attach file" } else { "Attach files" }, lock::MODIFY, |d| d.surgery(|f| files.iter().try_for_each(|n| crate::attach::attach(f, n))))
    }
    /// Changes the description of an attached file.
    pub fn describe_attachment(&mut self, id: usize, text: &str) -> Result<()> {
        self.change("Describe file", lock::MODIFY, |d| {
            d.surgery(|f| {
                let mut all = listed(f);
                let at = seat(f, id).context("That file is no longer in the list.")?;
                let spec = &mut all[at].1;
                let holder = spec.as_reference().ok();
                let mut x = match holder {
                    Some(r) => f.get_dictionary(r)?.clone(),
                    None => spec.as_dict()?.clone(),
                };
                if text.trim().is_empty() { drop(x.remove(b"Desc")) } else { x.set("Desc", text_string(text.trim())) }
                match holder {
                    Some(r) => f.set_object(r, x),
                    None => {
                        *spec = Object::from(x);
                        set_listed(f, all)?;
                    }
                }
                Ok(())
            })
        })
    }
}
