# taffy 0.17.0

From crates.io (DioxusLabs/taffy), MIT. Changes, each marked "Euklid Editor" in the source:

- Blocks beside a float stand where their margins really put them (`src/compute/block.rs`): the margin of a first child that
  ends up outside of its parent is not counted inside of it, and a block that its first children push down is laid out again.
- An empty block that clears a float which has already ended keeps the margins around it apart.
- The examples are left out.
