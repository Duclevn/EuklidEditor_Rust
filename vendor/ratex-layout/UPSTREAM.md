# ratex-layout, with changes for Euklid Editor

Upstream: <https://github.com/erweixin/RaTeX>, version 0.1.16 from crates.io, licence MIT (`LICENSE`).

Changed here, so that a formula stands as KaTeX 0.19.1 sets it (compared by `tools/reference/katex.py`):

- `src/scoped_options.rs`, `src/lib.rs`: the font in force (`\mathbf`, `\text` ...) is carried into everything inside it;
  `layout_measured` lets the caller give the width of signs that the KaTeX fonts do not have.
- `src/engine.rs`: room between signs across colours, styles and sizes; which font a sign is taken from; units; brackets, roots,
  accents, limits, fractions and `\big` as in KaTeX's sources; big signs beside each other.
- `src/surd.rs` and `src/stacked_delim.rs`: roots of any height, arrows and moustaches as brackets.
- `src/to_display.rs`: the sign of a root.
- Tall brackets consist of whole pieces, spaces around `\underbrace`, no dashes of `--` in typewriter (`src/stacked_delim.rs`,
  `src/engine.rs`).
- Upstream's tests are left out: they hold figures that the changes are there to alter.
