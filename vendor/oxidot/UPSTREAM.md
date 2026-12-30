# oxidot, with changes for Euklid Editor

Upstream: <https://github.com/balx/oxidot>, version 0.1.0 from crates.io, licence MIT (`LICENSE`).

Changed here, each marked "Euklid Editor" in the source, so that clusters stand as Graphviz's `dot` puts them:

- `src/layout/position.rs`: a cluster is as high as its own nodes, not as the whole rank; its margin is kept outside too;
  clusters are pulled together as strongly as in `dot`.
- `src/layout/order.rs`: with clusters, the parts of a drawing and the nodes of a cluster are taken in `dot`'s order.
- `src/html.rs`: a table with `FIXEDSIZE="TRUE"` is as large as it says. `src/layout/mod.rs`: no room around an empty label,
  and the `margin` of the graph itself. `src/layout/splines.rs`: the drawing has room above and below a cluster.
- `src/layout/xlabels.rs` is new: head, tail and external labels stand where `addXLabels` puts them, clear of nodes and of
  each other. A label between two neighbors of a rank has room of its own.
- `src/layout/position.rs`: a node that is moved to the middle stays inside its cluster, so that clusters cannot overlap.
- `examples/boxes.rs` tells where nodes, clusters and labels stand, for comparing with `dot -Tjson0`.
- Pictures, scripts and files for upstream's own releases are left out.

Of 1,095 inputs that PlantUML's own test diagrams make, 981 had every node and cluster within 2 points of where `dot` 2.43
puts it; before the changes 821 had. The rest are arranged otherwise where several arrangements cross equally few lines.

The changes are, like the rest of Euklid Editor, under GPL-3.0-or-later; the crate itself stays MIT.
