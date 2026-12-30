//! Windows' own rasterizer.

use crate::{Lcd, Look, Request};
use linebender_resource_handle::Blob;
use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::ManuallyDrop;
use std::sync::OnceLock;
use windows::core::Interface;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Whether the user has smooth text with colored edges, which is how Windows comes.
pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let ask = |what| {
            let mut v = 0u32;
            unsafe { SystemParametersInfoW(what, 0, Some((&raw mut v).cast()), Default::default()) }.ok().map(|_| v)
        };
        ask(SPI_GETFONTSMOOTHING) != Some(0) && ask(SPI_GETFONTSMOOTHINGTYPE).is_none_or(|t| t == FE_FONTSMOOTHINGCLEARTYPE)
    })
}

/// The gamma of Qt's text: the system's contrast, 1.4 where it was never set.
pub fn smoothing_contrast() -> f32 {
    let mut v = 0u32;
    let ok = unsafe { SystemParametersInfoW(SPI_GETFONTSMOOTHINGCONTRAST, 0, Some((&raw mut v).cast()), Default::default()) }.is_ok();
    if ok && (1000..=5000).contains(&v) { v as f32 / 1000.0 } else { 1.4 }
}

#[derive(PartialEq, Eq, Hash, Clone)]
struct FaceKey {
    font: u64,
    index: u32,
    bold: bool,
    coords: Vec<i16>,
}

struct Face {
    face: IDWriteFontFace,
    units: f32,
    /// The face reads the font's own bytes, so they stay.
    _font: Blob<u8>,
}

struct Writer {
    factory: IDWriteFactory5,
    loader: IDWriteInMemoryFontFileLoader,
    faces: HashMap<FaceKey, Option<Face>>,
    advances: HashMap<(u64, u32, u32, u32), (f32, f32)>,
}

impl Writer {
    fn new() -> windows::core::Result<Self> {
        unsafe {
            let factory: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_ISOLATED)?;
            let loader = factory.CreateInMemoryFontFileLoader()?;
            factory.RegisterFontFileLoader(&loader)?;
            Ok(Self { factory, loader, faces: HashMap::new(), advances: HashMap::new() })
        }
    }

    fn open(&self, font: &Blob<u8>, key: &FaceKey) -> windows::core::Result<Face> {
        let data = font.data();
        unsafe {
            // An owner is named, so that the bytes are not copied.
            let owner: windows::core::IUnknown = self.factory.cast()?;
            let factory: IDWriteFactory = self.factory.cast()?;
            let file = self.loader.CreateInMemoryFontFileReference(&factory, data.as_ptr().cast(), data.len() as u32, &owner)?;
            let how = if key.bold { DWRITE_FONT_SIMULATIONS_BOLD } else { DWRITE_FONT_SIMULATIONS_NONE };
            let face: IDWriteFontFace = if key.coords.iter().any(|&c| c != 0) {
                let axes = axes(data, key.index, &key.coords);
                let resource = self.factory.cast::<IDWriteFactory6>()?.CreateFontResource(&file, key.index)?;
                resource.CreateFontFace(how, &axes)?.cast()?
            } else {
                let (mut known, mut kind, mut face_kind, mut faces) = Default::default();
                file.Analyze(&mut known, &mut kind, Some(&mut face_kind), &mut faces)?;
                self.factory.CreateFontFace(face_kind, &[Some(file)], key.index, how)?
            };
            let mut m = DWRITE_FONT_METRICS::default();
            face.GetMetrics(&mut m);
            Ok(Face { face, units: m.designUnitsPerEm as f32, _font: font.clone() })
        }
    }

    fn face(&mut self, font: &Blob<u8>, index: u32, bold: bool, coords: &[i16]) -> Option<&Face> {
        let key = FaceKey { font: font.id(), index, bold, coords: coords.to_vec() };
        if !self.faces.contains_key(&key) {
            let f = self.open(font, &key).ok();
            self.faces.insert(key.clone(), f);
        }
        self.faces[&key].as_ref()
    }
}

/// The user's own values of the axes of a variable font, found from the normalized ones.
fn axes(data: &[u8], index: u32, coords: &[i16]) -> Vec<DWRITE_FONT_AXIS_VALUE> {
    let Some(f) = swash::FontRef::from_index(data, index as usize) else { return vec![] };
    f.variations()
        .zip(coords)
        .map(|(v, &want)| {
            let (mut low, mut high) = (v.min_value(), v.max_value());
            for _ in 0..24 {
                let middle = (low + high) / 2.0;
                if v.normalize(middle) < want { low = middle } else { high = middle }
            }
            // The tag's letters stand the other way round.
            DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG(v.tag().swap_bytes()), value: (high * 8.0).round() / 8.0 }
        })
        .collect()
}

thread_local!(static WRITER: RefCell<Option<Option<Writer>>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut Writer) -> Option<R>) -> Option<R> {
    if !on() {
        return None;
    }
    WRITER.with(|w| f(w.borrow_mut().get_or_insert_with(|| Writer::new().ok()).as_mut()?))
}

/// The advance as the font has it and as Qt rounds it, in pixels.
pub fn advances(font: &Blob<u8>, index: u32, glyph: u32, size: f32, coords: &[i16]) -> Option<(f32, f32)> {
    let key = (font.id() ^ (coords.iter().fold(0u64, |h, &c| h.wrapping_mul(31).wrapping_add(c as u16 as u64)) << 32), index, glyph, size.to_bits());
    with(|w| {
        if let Some(&a) = w.advances.get(&key) {
            return Some(a);
        }
        let f = w.face(font, index, false, coords)?;
        let id = glyph as u16;
        let (mut own, mut whole) = (DWRITE_GLYPH_METRICS::default(), DWRITE_GLYPH_METRICS::default());
        unsafe {
            f.face.GetDesignGlyphMetrics(&id, 1, &mut own, false).ok()?;
            f.face.GetGdiCompatibleGlyphMetrics(size, 1.0, None, false, &id, 1, &mut whole, false).ok()?;
        }
        let k = size / f.units;
        let a = (own.advanceWidth as f32 * k, (whole.advanceWidth as f32 * k).round());
        w.advances.insert(key, a);
        Some(a)
    })
}

pub fn render(r: &Request) -> Option<Lcd> {
    // Large letters are drawn from their outline, as Qt and the browser do.
    if r.size > 256.0 {
        return None;
    }
    with(|w| {
        let factory = w.factory.clone();
        let f = w.face(r.font, r.index, r.bold, r.coords)?;
        let (advance, offset) = (0f32, DWRITE_GLYPH_OFFSET::default());
        let mut run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(f.face.clone())),
            fontEmSize: r.size,
            glyphCount: 1,
            glyphIndices: &r.glyph,
            glyphAdvances: &advance,
            glyphOffsets: &offset,
            isSideways: false.into(),
            bidiLevel: 0,
        };
        let (mode, measure) = match r.look {
            Look::Whole => (DWRITE_RENDERING_MODE_GDI_CLASSIC, DWRITE_MEASURING_MODE_GDI_CLASSIC),
            Look::Scaled => (DWRITE_RENDERING_MODE_NATURAL, DWRITE_MEASURING_MODE_NATURAL),
            Look::Page => (DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC, DWRITE_MEASURING_MODE_NATURAL),
        };
        let lean = DWRITE_MATRIX { m11: 1.0, m12: 0.0, m21: -r.skew.to_radians().tan(), m22: 1.0, dx: 0.0, dy: 0.0 };
        let lcd = (|| unsafe {
            let transform = (r.skew != 0.0).then_some(&raw const lean);
            let a = factory.cast::<IDWriteFactory>()?.CreateGlyphRunAnalysis(&run, 1.0, transform, mode, measure, r.shift, 0.0)?;
            let b = a.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1)?;
            let (width, height) = ((b.right - b.left).max(0) as u32, (b.bottom - b.top).max(0) as u32);
            let mut data = vec![0u8; (width * height * 3) as usize];
            if !data.is_empty() {
                a.CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &b, &mut data)?;
            }
            windows::core::Result::Ok(Lcd { left: b.left, top: -b.top, width, height, data })
        })();
        unsafe { ManuallyDrop::drop(&mut run.fontFace) };
        lcd.ok()
    })
}
