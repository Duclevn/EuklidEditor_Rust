//! Euklid Editor: TrueType fonts whose table of glyphs is not in order, or says the wrong width of its entries.
//! PDFium and browsers read them; skrifa found some or all of their glyphs empty.

fn u16_at(d: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_be_bytes(d.get(at..at + 2)?.try_into().ok()?) as usize)
}
fn u32_at(d: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(d.get(at..at + 4)?.try_into().ok()?) as usize)
}

pub(crate) fn sfnt(data: Vec<u8>) -> Vec<u8> {
    repaired(&data).unwrap_or(data)
}

fn repaired(d: &[u8]) -> Option<Vec<u8>> {
    if !matches!(d.get(..4)?, [0, 1, 0, 0] | b"true") {
        return None;
    }
    let count = u16_at(d, 4)?;
    let entry = |tag: &[u8; 4]| (0..count).map(|i| 12 + 16 * i).find(|&at| d.get(at..at + 4) == Some(tag));
    let table = |tag| {
        let at = entry(tag)?;
        let from = u32_at(d, at + 8)?;
        d.get(from..from.checked_add(u32_at(d, at + 12)?)?.min(d.len()))
    };
    let (head, loca, glyf) = (table(b"head")?, table(b"loca")?, table(b"glyf")?);
    let glyphs = u16_at(table(b"maxp")?, 4)?;
    let format = u16_at(head, 50)?;
    let long = format != 0 && loca.len() != 2 * (glyphs + 1);
    let offsets: Vec<usize> = if long {
        loca.chunks_exact(4).map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]) as usize).take(glyphs + 1).collect()
    } else {
        loca.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]]) as usize * 2).take(glyphs + 1).collect()
    };
    let ordered = offsets.windows(2).all(|w| w[0] <= w[1]);
    if ordered && format == usize::from(long) {
        return None;
    }

    let mut sorted = offsets.clone();
    sorted.sort_unstable();
    let (mut new_glyf, mut new_loca) = (Vec::with_capacity(glyf.len()), Vec::with_capacity(4 * offsets.len()));
    for w in offsets.windows(2) {
        new_loca.extend((new_glyf.len() as u32).to_be_bytes());
        let end = if w[1] >= w[0] {
            w[1]
        } else {
            sorted.get(sorted.partition_point(|&o| o <= w[0])).copied().unwrap_or(glyf.len())
        };
        new_glyf.extend(glyf.get(w[0]..end.min(glyf.len())).unwrap_or_default());
        while new_glyf.len() % 4 != 0 {
            new_glyf.push(0);
        }
        // One glyph listed again and again must not fill the memory.
        if new_glyf.len() > 64 * 1024 * 1024 {
            return None;
        }
    }
    // The last ones may be missing, and stay empty.
    for _ in offsets.len()..=glyphs + 1 {
        new_loca.extend((new_glyf.len() as u32).to_be_bytes());
    }

    let mut out = d.to_vec();
    for (tag, table) in [(b"glyf", new_glyf), (b"loca", new_loca)] {
        while out.len() % 4 != 0 {
            out.push(0);
        }
        let (at, from) = (entry(tag)?, out.len() as u32);
        out[at + 8..at + 12].copy_from_slice(&from.to_be_bytes());
        out[at + 12..at + 16].copy_from_slice(&(table.len() as u32).to_be_bytes());
        out.extend(table);
    }
    let at = u32_at(d, entry(b"head")? + 8)? + 50;
    out.get_mut(at..at + 2)?.copy_from_slice(&[0, 1]);
    Some(out)
}
