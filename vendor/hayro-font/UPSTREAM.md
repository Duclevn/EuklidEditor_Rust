# hayro-font 0.6.0

From crates.io, MIT or Apache-2.0; the fonts in `assets` are those of PDFium (BSD). Changes, each marked "Euklid Editor" in the source:

- A simple font that is not in the file is asked for by its name first; only then does one of the 14 standard ones stand in
  (`src/standard_font.rs`, `src/cid.rs`).
- TrueType fonts whose `loca` is out of order or of another width than `head` says are put right first (`src/repair.rs`).
- A letter that a stand-in font lacks stays empty, where the glyph with the number of its code was drawn before; hyphens, spaces
  and a few signs take their like (`src/cid.rs`).
- A query says whether the font has letters of one width.
- Letters named by their code, such as `uni1EA1`, are found in it.
