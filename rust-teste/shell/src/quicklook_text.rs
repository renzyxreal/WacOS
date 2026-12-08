use comum::windows::core::*;
use comum::windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
use comum::windows::Media::Ocr::OcrEngine;
use comum::windows::Storage::Streams::DataWriter;
use comum::windows::Win32::Foundation::E_INVALIDARG;
use comum::windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use comum::{rf, RectF};

pub struct Word {
    pub text: String,
    pub bounds: RectF,
    pub line: usize,
    pub before: String,
}

#[derive(Default)]
pub struct LiveText {
    pub active: bool,
    pub busy: bool,
    pub failed: bool,
    pub complete: bool,
    pub words: Vec<Word>,
    pub selection: Option<(usize, usize)>,
    pub anchor: Option<usize>,
    pub revision: u64,
}

impl LiveText {
    pub fn reset(&mut self) {
        let revision = self.revision.wrapping_add(1);
        *self = Self { revision, ..Self::default() };
    }

    pub fn selected(&self, index: usize) -> bool {
        self.selection.is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&index))
    }

    pub fn text(&self) -> String {
        let Some((a, b)) = self.selection else { return String::new() };
        let mut out = String::new();
        let mut previous_line = None;
        for word in self.words.iter().take(a.max(b) + 1).skip(a.min(b)) {
            if let Some(line) = previous_line {
                out.push_str(if line == word.line { &word.before } else { "\n" });
            }
            out.push_str(&word.text);
            previous_line = Some(word.line);
        }
        out
    }

    pub fn hit(&self, x: f32, y: f32, nearest: bool) -> Option<usize> {
        let mut best = None;
        let mut distance = f32::INFINITY;
        for (index, word) in self.words.iter().enumerate() {
            let r = word.bounds;
            if x >= r.left && x <= r.right && y >= r.top && y <= r.bottom {
                return Some(index);
            }
            if nearest {
                let dx = x - x.clamp(r.left, r.right);
                let dy = y - y.clamp(r.top, r.bottom);
                let d = dx * dx + dy * dy;
                if d < distance {
                    best = Some(index);
                    distance = d;
                }
            }
        }
        best
    }
}

pub fn recognize(mut pixels: Vec<u8>, width: u32, height: u32) -> Result<Vec<Word>> {
    unsafe { RoInitialize(RO_INIT_MULTITHREADED)? };
    let result = (|| {
        let expected = u64::from(width).checked_mul(u64::from(height)).and_then(|n| n.checked_mul(4));
        if width == 0 || height == 0 || expected != Some(pixels.len() as u64) {
            return Err(E_INVALIDARG.into());
        }
        let engine = OcrEngine::TryCreateFromUserProfileLanguages().or_else(|_| {
            let languages = OcrEngine::AvailableRecognizerLanguages()?;
            OcrEngine::TryCreateFromLanguage(&languages.GetAt(0)?)
        })?;
        let max = OcrEngine::MaxImageDimension()?;
        let scale = (max as f64 / width.max(height) as f64).min(1.0);
        let (w, h) = ((width as f64 * scale).max(1.0) as u32, (height as f64 * scale).max(1.0) as u32);
        if (w, h) != (width, height) {
            let mut resized = vec![0; (w * h * 4) as usize];
            for y in 0..h {
                for x in 0..w {
                    let source = (((y as u64 * height as u64 / h as u64) * width as u64 + x as u64 * width as u64 / w as u64) * 4) as usize;
                    let target = ((y * w + x) * 4) as usize;
                    resized[target..target + 4].copy_from_slice(&pixels[source..source + 4]);
                }
            }
            pixels = resized;
        }
        for pixel in pixels.chunks_exact_mut(4) {
            let white = 255 - pixel[3];
            for channel in &mut pixel[..3] {
                *channel = channel.saturating_add(white);
            }
            pixel[3] = 255;
        }
        let writer = DataWriter::new()?;
        writer.WriteBytes(&pixels)?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w as i32, h as i32, BitmapAlphaMode::Ignore)?;
        let recognized = engine.RecognizeAsync(&bitmap)?.get()?;
        let mut words = Vec::new();
        let lines = recognized.Lines()?;
        for line_id in 0..lines.Size()? {
            let line = lines.GetAt(line_id)?;
            let text = line.Text()?.to_string();
            let mut cursor = 0;
            let items = line.Words()?;
            for i in 0..items.Size()? {
                let word = items.GetAt(i)?;
                let value = word.Text()?.to_string();
                let r = word.BoundingRect()?;
                let start = text[cursor..].find(&value).map(|offset| cursor + offset).unwrap_or(cursor);
                let before = text[cursor..start].to_string();
                if text[start..].starts_with(&value) {
                    cursor = start + value.len();
                }
                words.push(Word {
                    text: value, before, line: line_id as usize,
                    bounds: rf(r.X / w as f32, r.Y / h as f32, (r.X + r.Width) / w as f32, (r.Y + r.Height) / h as f32),
                });
            }
        }
        bitmap.Close()?;
        Ok(words)
    })();
    unsafe { RoUninitialize() };
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> LiveText {
        LiveText { words: vec![
            Word { text: "Hello".into(), bounds: rf(0.1, 0.1, 0.3, 0.2), line: 0, before: "".into() },
            Word { text: "world".into(), bounds: rf(0.4, 0.1, 0.6, 0.2), line: 0, before: " ".into() },
            Word { text: "次の行".into(), bounds: rf(0.1, 0.3, 0.5, 0.4), line: 1, before: "".into() },
        ], ..LiveText::default() }
    }

    #[test]
    #[ignore = "requires WACOS_LIVE_TEXT_FIXTURE and an installed Windows OCR language"]
    fn recognizes_image_with_windows_ocr() {
        use comum::windows::Win32::System::Com::*;
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok().unwrap() };
        let path = std::env::var("WACOS_LIVE_TEXT_FIXTURE").unwrap();
        let image = crate::ui::load_photo(&path, 1600).unwrap();
        let words = recognize(image.px, image.w, image.h).unwrap();
        assert!(!words.is_empty());
        assert!(words.iter().all(|word| word.bounds.right <= 1.0 && word.bounds.bottom <= 1.0));
        let state = LiveText { selection: Some((0, words.len() - 1)), words, ..LiveText::default() };
        assert!(state.text().contains("Hello Quick Look"));
        assert!(state.text().contains("Select these words"));
        unsafe { CoUninitialize() };
    }

    #[test]
    fn backwards_selection_preserves_line_breaks() {
        let mut state = sample();
        state.selection = Some((2, 0));
        assert_eq!(state.text(), "Hello world\n次の行");
        state.selection = Some((1, 1));
        assert_eq!(state.text(), "world");
    }

    #[test]
    fn normalized_hit_testing_and_dragging() {
        let state = sample();
        assert_eq!(state.hit(0.15, 0.15, false), Some(0));
        assert_eq!(state.hit(0.35, 0.15, false), None);
        assert_eq!(state.hit(2.0, 0.15, true), Some(1));
        assert_eq!(state.hit(0.2, 0.35, false), Some(2));
    }

    #[test]
    fn reset_invalidates_pending_recognition() {
        let mut state = sample();
        state.busy = true;
        let old = state.revision;
        state.reset();
        assert_ne!(state.revision, old);
        assert!(state.words.is_empty());
        assert!(!state.busy);
    }
}
