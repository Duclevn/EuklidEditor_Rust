# merman-core-flow, with a change for Euklid Editor

Upstream: version 0.14.0 from crates.io, licence MIT or Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`).

Changed here, marked "Euklid Editor" in the source:

- `src/flowchart/lex.rs`: a `@` may stand anywhere in a label without quotes, as Mermaid 12 has it.
