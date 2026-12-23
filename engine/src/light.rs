//! Files with large parts that are not compressed. PDFium compresses such parts whenever it writes the file, one after the
//! other, and it writes the file for every change. Here that is done once, on all processors.
use anyhow::Result;
use flate2::{write::ZlibEncoder, Compression};
use lopdf::Object;
use std::io::Write;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Below this, all of it together is not worth the effort.
const LEAST: usize = 2_000_000;

/// The same file with these parts compressed, or None if it has none of them or cannot be read as a whole.
pub(crate) fn light(pdf: &[u8]) -> Option<Vec<u8>> {
    if pdf.len() < LEAST {
        return None;
    }
    let mut d = crate::whole(pdf).ok()?;
    let plain: Vec<_> = d
        .objects
        .iter()
        .filter_map(|(id, o)| {
            let s = o.as_stream().ok()?;
            // The description of the document stays readable for other programs, and `F` means that the data is in another file.
            let not = s.dict.has(b"Filter") || s.dict.has(b"F") || s.dict.has_type(b"Metadata") || s.content.is_empty();
            (!not).then_some((*id, &s.content))
        })
        .collect();
    if plain.iter().map(|p| p.1.len()).sum::<usize>() < LEAST {
        return None;
    }
    let next = AtomicUsize::new(0);
    let work = || -> Result<Vec<_>> {
        let mut out = vec![];
        while let Some((id, data)) = plain.get(next.fetch_add(1, Ordering::Relaxed)) {
            // A third of the time of the usual effort, and at most a tenth larger: measured with scans and photos.
            let mut z = ZlibEncoder::new(Vec::with_capacity(data.len() / 2), Compression::fast());
            z.write_all(data)?;
            out.push((*id, z.finish()?));
        }
        Ok(out)
    };
    let n = std::thread::available_parallelism().map_or(1, |n| n.get());
    let done = std::thread::scope(|s| {
        let all: Vec<_> = (0..n).map(|_| s.spawn(work)).collect();
        all.into_iter().map(|t| t.join().ok()?.ok()).collect::<Option<Vec<_>>>()
    })?;
    for (id, data) in done.into_iter().flatten() {
        let Some(Object::Stream(s)) = d.objects.get_mut(&id) else { continue };
        s.set_content(data);
        s.dict.set("Filter", "FlateDecode");
        s.dict.remove(b"DecodeParms");
    }
    let mut out = Vec::with_capacity(pdf.len());
    d.save_to(&mut out).ok()?;
    Some(out)
}
