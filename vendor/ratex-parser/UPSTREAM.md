# ratex-parser, with changes for Euklid Editor

Upstream: <https://github.com/erweixin/RaTeX>, version 0.1.16 from crates.io, licence MIT (`LICENSE`).

Changed here:

- `src/parser.rs`: a letter with a mark that KaTeX has no accent for (as in Vietnamese) is one sign and keeps its mark.
- `src/parser.rs`: `\limits` counts for `\operatorname*` alone.
- `src/macro_expander.rs`: `\providecommand` leaves a command that is there as it is.
- `src/environments.rs`: the last row of an array stays when only its last cell is empty, and
  an `array` may have more columns than letters for them.
- The files of upstream's `tests` folder are left out.
