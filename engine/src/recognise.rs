//! Reads the text in a picture with what the system has for it: Vision on a Mac, Windows.Media.Ocr on Windows.
//! Nothing leaves the computer.
use anyhow::Result;

/// A picture with four bytes for each pixel: red, green, blue, and one that does not count.
pub(crate) struct Pixels {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

/// A piece of text without blanks, in pixels from the top left.
#[derive(Clone, Debug)]
pub(crate) struct Piece {
    pub text: String,
    /// Bottom left, bottom right and top left corner, as the text stands.
    pub at: [(f32, f32); 3],
    /// How certain the system is, from 0 to 100. None if it does not say.
    pub sure: Option<u8>,
    /// Whether a blank follows.
    pub blank: bool,
}
pub(crate) type Row = Vec<Piece>;

impl Pixels {
    /// The same picture, turned clockwise by quarter turns.
    pub fn turned(&self, turns: usize) -> Pixels {
        let (w, h) = (self.w as usize, self.h as usize);
        let (nw, nh) = if turns % 2 == 0 { (w, h) } else { (h, w) };
        let mut px = Vec::with_capacity(self.px.len());
        for y in 0..nh {
            for x in 0..nw {
                let (u, v) = match turns % 4 {
                    0 => (x, y),
                    1 => (y, h - 1 - x),
                    2 => (w - 1 - x, h - 1 - y),
                    _ => (w - 1 - y, x),
                };
                let i = (v * w + u) * 4;
                px.extend_from_slice(&self.px[i..i + 4]);
            }
        }
        Pixels { w: nw as u32, h: nh as u32, px }
    }
}

/// Splits text at blanks, and where scripts without blanks meet others. Gives byte ranges, and whether a blank follows.
#[cfg(any(target_os = "macos", test))]
fn split(text: &str) -> Vec<(std::ops::Range<usize>, bool)> {
    let kind = |c: char| matches!(c as u32, 0x0E00..=0x0EFF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF | 0x20000..=0x3FFFF);
    let mut out: Vec<(std::ops::Range<usize>, bool)> = vec![];
    let mut last: Option<char> = None;
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            if last.is_some_and(|l| !l.is_whitespace()) {
                out.last_mut().unwrap().1 = true;
            }
        } else if last.is_none_or(|l| l.is_whitespace() || kind(l) != kind(c)) {
            out.push((i..i + c.len_utf8(), false));
        } else {
            out.last_mut().unwrap().0.end = i + c.len_utf8();
        }
        last = Some(c);
    }
    out
}

/// Vision knows three steps: 30, 50 and 100. In some languages, such as Russian and Hindi, it never says more
/// than 50, however clear the text is. There 50 means that all is well.
#[cfg(any(target_os = "macos", test))]
fn level(mut sure: Vec<&mut Option<u8>>) {
    if sure.iter().all(|s| s.is_some_and(|s| s <= 50)) {
        sure.iter_mut().filter(|s| ***s == Some(50)).for_each(|s| **s = Some(75));
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::*;
    use anyhow::{anyhow, bail};
    use objc2::rc::{autoreleasepool, Retained};
    use objc2::{msg_send, AnyThread};
    use objc2_core_foundation::CGPoint;
    use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSRange, NSString};
    use objc2_vision::{VNImageRequestHandler, VNRecognizeTextRequest, VNRectangleObservation, VNRequest, VNRequestTextRecognitionLevel};

    pub fn languages() -> Vec<String> {
        autoreleasepool(|_| {
            let r = VNRecognizeTextRequest::new();
            r.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
            unsafe { r.supportedRecognitionLanguagesAndReturnError() }.map(|l| l.iter().map(|s| s.to_string()).collect()).unwrap_or_default()
        })
    }
    pub fn longest_side() -> u32 {
        8000
    }

    /// An uncompressed picture file.
    fn bitmap(p: &Pixels) -> Vec<u8> {
        let row = (p.w as usize * 3).next_multiple_of(4);
        let size = 54 + row * p.h as usize;
        let mut out = Vec::with_capacity(size);
        out.extend(b"BM");
        for v in [size as u32, 0, 54, 40, p.w, p.h, 1 | 24 << 16, 0, (size - 54) as u32, 11811, 11811, 0, 0] {
            out.extend(v.to_le_bytes());
        }
        for line in p.px.chunks_exact(p.w as usize * 4).rev() {
            out.extend(line.chunks_exact(4).flat_map(|c| [c[2], c[1], c[0]]));
            out.extend(std::iter::repeat_n(0, row - p.w as usize * 3));
        }
        out
    }

    /// Reads twice, the second time without the help of a dictionary. Vision calls almost everything certain,
    /// so the words on which the two readings differ are the ones to doubt.
    pub fn read(p: &Pixels, languages: &[String]) -> Result<Vec<Row>> {
        autoreleasepool(|_| {
            let handler = VNImageRequestHandler::initWithData_options(VNImageRequestHandler::alloc(), &NSData::with_bytes(&bitmap(p)), &NSDictionary::new());
            let mut rows = pass(p, languages, &handler, true)?;
            let plain = pass(p, languages, &handler, false)?;
            let text = |rows: &[Row]| rows.iter().flatten().map(|q| q.text.clone()).collect::<Vec<_>>();
            let sure: Vec<Option<u8>> = plain.iter().flatten().map(|q| q.sure).collect();
            let mut said = vec![Some(40); rows.iter().map(Vec::len).sum()];
            for op in similar::capture_diff_slices(similar::Algorithm::Myers, &text(&rows), &text(&plain)) {
                if let similar::DiffOp::Equal { old_index, new_index, len } = op {
                    said[old_index..old_index + len].copy_from_slice(&sure[new_index..new_index + len]);
                }
            }
            rows.iter_mut().flatten().zip(said).for_each(|(q, s)| q.sure = q.sure.min(s));
            level(rows.iter_mut().flatten().map(|q| &mut q.sure).collect());
            Ok(rows)
        })
    }
    fn pass(p: &Pixels, languages: &[String], handler: &VNImageRequestHandler, dictionary: bool) -> Result<Vec<Row>> {
        let r = VNRecognizeTextRequest::new();
        r.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
        r.setUsesLanguageCorrection(dictionary);
        if languages.is_empty() {
            r.setAutomaticallyDetectsLanguage(true);
        } else {
            r.setRecognitionLanguages(&NSArray::from_retained_slice(&languages.iter().map(|l| NSString::from_str(l)).collect::<Vec<_>>()));
        }
        let request: &VNRequest = &r;
        handler.performRequests_error(&NSArray::from_slice(&[request])).map_err(|e| anyhow!("The system could not read the text: {}", e.localizedDescription()))?;
        let Some(found) = r.results() else { bail!("The system could not read the text.") };
        let point = |c: CGPoint| (c.x as f32 * p.w as f32, (1.0 - c.y as f32) * p.h as f32);
        let mut out = vec![];
        for line in found.iter() {
            let Some(best) = line.topCandidates(1).firstObject() else { continue };
            let text = best.string().to_string();
            let sure = Some((best.confidence() * 100.0).round().clamp(0.0, 100.0) as u8);
            let units = |s: &str| s.encode_utf16().count();
            let mut row = vec![];
            for (range, blank) in split(&text) {
                let part = &text[range.clone()];
                let within = NSRange::new(units(&text[..range.start]), units(part));
                let place: Result<Retained<VNRectangleObservation>, Retained<NSError>> = unsafe { msg_send![&*best, boundingBoxForRange: within, error: _] };
                let Ok(b) = place else { continue };
                let at = unsafe { [point(b.bottomLeft()), point(b.bottomRight()), point(b.topLeft())] };
                row.push(Piece { text: part.to_owned(), at, sure, blank });
            }
            if !row.is_empty() {
                out.push(row);
            }
        }
        Ok(out)
    }
}

#[cfg(windows)]
mod system {
    use super::*;
    use anyhow::Context;
    use windows::{
        core::HSTRING,
        Globalization::Language,
        Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
        Media::Ocr::OcrEngine,
        Storage::Streams::DataWriter,
    };

    pub fn languages() -> Vec<String> {
        let list = || -> windows::core::Result<Vec<String>> { OcrEngine::AvailableRecognizerLanguages()?.into_iter().map(|l| Ok(l.LanguageTag()?.to_string())).collect() };
        list().unwrap_or_default()
    }
    pub fn longest_side() -> u32 {
        OcrEngine::MaxImageDimension().unwrap_or(2600).min(8000)
    }

    /// Windows reads one language at a time, and does not say how certain it is.
    pub fn read(p: &Pixels, languages: &[String]) -> Result<Vec<Row>> {
        const MISSING: &str = "Windows cannot read text in this language yet. Add the language in the settings of Windows, under Time & language.";
        let engine = match languages.first() {
            Some(l) => OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from(l.as_str()))?),
            None => OcrEngine::TryCreateFromUserProfileLanguages(),
        }
        .context(MISSING)?;
        let data = DataWriter::new()?;
        data.WriteBytes(&p.px.chunks_exact(4).flat_map(|c| [c[2], c[1], c[0], 255]).collect::<Vec<u8>>())?;
        let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&data.DetachBuffer()?, BitmapPixelFormat::Bgra8, p.w as i32, p.h as i32)?;
        let found = engine.RecognizeAsync(&bitmap)?.join()?;
        // The boxes are given as if the text were level. The angle turns them around the middle of the picture.
        let angle = found.TextAngle().and_then(|a| a.Value()).unwrap_or(0.0).to_radians() as f32;
        let (sin, cos) = angle.sin_cos();
        let (mx, my) = (p.w as f32 / 2.0, p.h as f32 / 2.0);
        let turn = |x: f32, y: f32| (mx + (x - mx) * cos - (y - my) * sin, my + (x - mx) * sin + (y - my) * cos);
        let mut out = vec![];
        for line in found.Lines()? {
            // Words without blanks between them, such as Chinese, come one by one.
            let whole = line.Text()?.to_string();
            let mut rest = whole.as_str();
            let mut row = vec![];
            for w in line.Words()? {
                let (b, text) = (w.BoundingRect()?, w.Text()?.to_string());
                rest = rest.find(&text).map_or(rest, |i| &rest[i + text.len()..]);
                let (l, t, r, b) = (b.X, b.Y, b.X + b.Width, b.Y + b.Height);
                row.push(Piece { text, at: [turn(l, b), turn(r, b), turn(l, t)], sure: None, blank: rest.starts_with(' ') });
            }
            out.push(row);
        }
        Ok(out)
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    use super::*;
    pub fn languages() -> Vec<String> {
        vec![]
    }
    pub fn longest_side() -> u32 {
        8000
    }
    pub fn read(_: &Pixels, _: &[String]) -> Result<Vec<Row>> {
        anyhow::bail!("This system has no text recognition.")
    }
}

pub(crate) use system::{languages, longest_side, read};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_at_blanks_and_scripts() {
        let s = "Der  Weg 東京タワー2024年 end";
        let got: Vec<_> = split(s).into_iter().map(|(r, b)| (&s[r], b)).collect();
        assert_eq!(got, [("Der", true), ("Weg", true), ("東京タワー", false), ("2024", false), ("年", true), ("end", false)]);
        assert!(split("  ").is_empty());
    }

    #[test]
    fn half_sure_is_enough_where_nothing_is_surer() {
        let run = |v: &[u8]| {
            let mut v: Vec<_> = v.iter().map(|s| Some(*s)).collect();
            level(v.iter_mut().collect());
            v.into_iter().map(Option::unwrap).collect::<Vec<_>>()
        };
        assert_eq!(run(&[50, 30, 50, 40]), [75, 30, 75, 40]);
        assert_eq!(run(&[50, 30, 100]), [50, 30, 100]);
    }

    #[test]
    fn quarter_turns() {
        let p = Pixels { w: 2, h: 1, px: vec![1, 1, 1, 1, 2, 2, 2, 2] };
        let t = p.turned(1);
        assert_eq!((t.w, t.h, t.px[0], t.px[4]), (1, 2, 1, 2));
        let t = p.turned(3);
        assert_eq!((t.w, t.h, t.px[0], t.px[4]), (1, 2, 2, 1));
    }
}
