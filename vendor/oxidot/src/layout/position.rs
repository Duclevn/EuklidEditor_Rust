//! Coordinate assignment (section 4): x by network simplex on the auxiliary graph,
//! y from rank heights and separations, plus cluster boxes.

use super::Ctx;
use super::ns;
use super::order::{LGraph, LKind};

/// Cluster extents in layout space, filled by `position`.
#[derive(Clone, Copy, Debug, Default)]
pub struct CBox {
    pub x0: f64,
    pub x1: f64,
    pub y0: f64,
    pub y1: f64,
    pub used: bool,
}

/// Above this many layered nodes, x coordinates use Brandes-Koepf (linear time)
/// instead of network simplex (dot's method, which is superlinear).
const NS_LIMIT: usize = 2500;

pub fn position(ctx: &Ctx, lg: &mut LGraph) {
    if lg.nodes.len() > NS_LIMIT {
        super::bk::xcoords(ctx, lg);
    } else {
        xcoords(ctx, lg);
        ycoords(ctx, lg);
        balance(ctx, lg);
        return;
    }
    ycoords(ctx, lg);
}

/// Minimum distance between the centers of rank neighbors u (left) and v,
/// including the margins of clusters that separate them.
pub fn separation(ctx: &Ctx, lg: &LGraph, u: usize, v: usize) -> f64 {
    let (pu, pv) = (&lg.paths[u], &lg.paths[v]);
    let k = pu.iter().zip(pv.iter()).take_while(|(a, b)| a == b).count();
    let margins: f64 = pu[k..].iter().map(|&c| ctx.clusters[c].margin).sum::<f64>()
        + pv[k..]
            .iter()
            .map(|&c| ctx.clusters[c].margin + cluster_label_across(ctx, c))
            .sum::<f64>();
    let s = if is_real(lg, u) && is_real(lg, v) {
        ctx.s.nodesep
    } else {
        ctx.s.nodesep / 2.0
    };
    lg.nodes[u].rw + lg.nodes[v].lw + s + margins
}

fn is_real(lg: &LGraph, v: usize) -> bool {
    matches!(lg.nodes[v].kind, LKind::Real(_))
}

/// Space the label of cluster c needs across ranks (layout orientation).
pub fn cluster_label_across(ctx: &Ctx, c: usize) -> f64 {
    match &ctx.clusters[c].label {
        Some(l) if ctx.s.rankdir.horizontal() => l.size().1 + 8.0,
        _ => 0.0,
    }
}

/// Space the label of cluster c needs along ranks (layout orientation).
pub fn cluster_label_along(ctx: &Ctx, c: usize) -> f64 {
    match &ctx.clusters[c].label {
        Some(l) if !ctx.s.rankdir.horizontal() => l.size().1 + 8.0,
        _ => 0.0,
    }
}

/// Euklid Editor: the room that the label of a flat edge takes between two neighbors of a rank (`ED_dist` of dot).
fn flat_label_room(ctx: &Ctx, lg: &LGraph) -> std::collections::HashMap<(usize, usize), f64> {
    let mut room = std::collections::HashMap::new();
    for f in &lg.flats {
        let (a, b) = if lg.nodes[f.tail].order < lg.nodes[f.head].order { (f.tail, f.head) } else { (f.head, f.tail) };
        if lg.nodes[b].order != lg.nodes[a].order + 1 {
            continue;
        }
        let widest = f.edges.iter().filter_map(|&e| {
            let at = &ctx.g.edges[e].attrs;
            let raw = at.get("label").filter(|l| !l.is_empty())?;
            let (w, h) = super::make_label(raw, super::node_font(at), &Default::default(), &mut Vec::new()).size();
            Some(if ctx.s.rankdir.horizontal() { h } else { w })
        });
        if let Some(w) = widest.reduce(f64::max) {
            room.insert((a, b), w);
        }
    }
    room
}

fn xcoords(ctx: &Ctx, lg: &mut LGraph) {
    let nl = lg.nodes.len();
    let nc = ctx.clusters.len();
    let cl_ln = |c: usize| nl + 2 * c;
    let cl_rn = |c: usize| nl + 2 * c + 1;
    let mut n = nl + 2 * nc;
    let mut edges: Vec<ns::Edge> = Vec::new();
    let sep = ctx.s.nodesep;
    let ceil = |x: f64| x.ceil() as i64;
    // Separation between neighbors in a rank.
    for rank in &lg.ranks {
        for w in rank.windows(2) {
            let (u, v) = (w[0], w[1]);
            let (pu, pv) = (&lg.paths[u], &lg.paths[v]);
            let k = pu.iter().zip(pv.iter()).take_while(|(a, b)| a == b).count();
            let (left, lo) = match pu.get(k) {
                Some(&c) => (cl_rn(c), 0.0),
                None => (u, lg.nodes[u].rw),
            };
            let (right, ro) = match pv.get(k) {
                // Euklid Editor: the label is part of the cluster already.
                Some(&c) => (cl_ln(c), 0.0),
                None => (v, lg.nodes[v].lw),
            };
            let mut s = if is_real(lg, u) && is_real(lg, v) {
                sep
            } else {
                sep / 2.0
            };
            // Euklid Editor: dot keeps a cluster's margin outside of it too, and `nodesep` between the nodes themselves.
            match (pu.get(k), pv.get(k)) {
                (Some(&c), None) | (None, Some(&c)) => {
                    let m = ctx.clusters[c].margin;
                    s = (s - m).max(m);
                }
                (Some(&c), Some(&d)) => {
                    let around = ctx.clusters[c].parent.map_or(ctx.s.margin, |p| ctx.clusters[p].margin);
                    s = (s - ctx.clusters[c].margin - ctx.clusters[d].margin).max(around);
                }
                _ => {}
            }
            edges.push(ns::Edge {
                tail: left,
                head: right,
                minlen: ceil(lo + ro + s),
                weight: 0,
            });
        }
    }
    for (&(u, v), w) in &flat_label_room(ctx, lg) {
        edges.push(ns::Edge { tail: u, head: v, minlen: ceil(lg.nodes[u].rw + lg.nodes[v].lw + sep + w), weight: 0 });
    }
    // Cluster containment.
    let mut used = vec![false; nc];
    for v in 0..nl {
        if let Some(&c) = lg.paths[v].last() {
            let m = ctx.clusters[c].margin;
            let nd = &lg.nodes[v];
            edges.push(ns::Edge {
                tail: cl_ln(c),
                head: v,
                minlen: ceil(nd.lw + m + cluster_label_across(ctx, c)),
                weight: 0,
            });
            edges.push(ns::Edge {
                tail: v,
                head: cl_rn(c),
                minlen: ceil(nd.rw + m),
                weight: 0,
            });
            for &a in &lg.paths[v] {
                used[a] = true;
            }
        }
    }
    for c in 0..nc {
        if !used[c] {
            continue;
        }
        let along = match &ctx.clusters[c].label {
            Some(l) if !ctx.s.rankdir.horizontal() => l.size().0 + 16.0,
            _ => 0.0,
        };
        // Keep clusters compact.
        edges.push(ns::Edge {
            tail: cl_ln(c),
            head: cl_rn(c),
            minlen: ceil(along),
            weight: 128,
        });
        if let Some(p) = ctx.clusters[c].parent {
            let m = ctx.clusters[p].margin;
            edges.push(ns::Edge {
                tail: cl_ln(p),
                head: cl_ln(c),
                minlen: ceil(m + cluster_label_across(ctx, p)),
                weight: 0,
            });
            edges.push(ns::Edge {
                tail: cl_rn(c),
                head: cl_rn(p),
                minlen: ceil(m),
                weight: 0,
            });
        }
    }
    // Edge straightening: aux node per layered edge (Omega = 1, 2, 8).
    for e in &lg.edges {
        let (u, v) = (e.tail, e.head);
        let omega = match (is_real(lg, u), is_real(lg, v)) {
            (true, true) => 1.0,
            (false, false) => 8.0,
            _ => 2.0,
        };
        let w = (e.weight * omega).round() as i64;
        if w == 0 {
            continue;
        }
        let c = e.tail_port.max(e.head_port);
        let aux = n;
        n += 1;
        edges.push(ns::Edge {
            tail: aux,
            head: u,
            minlen: (c - e.tail_port).round() as i64,
            weight: w,
        });
        edges.push(ns::Edge {
            tail: aux,
            head: v,
            minlen: (c - e.head_port).round() as i64,
            weight: w,
        });
    }
    // Flat edges pull their endpoints together.
    for f in &lg.flats {
        let w: f64 = f
            .edges
            .iter()
            .map(|&e| {
                super::attr_f64(ctx.g.edges[e].attrs.get("weight"))
                    .unwrap_or(1.0)
                    .max(0.0)
            })
            .sum();
        let w = w.round() as i64;
        if w == 0 {
            continue;
        }
        let aux = n;
        n += 1;
        for v in [f.tail, f.head] {
            edges.push(ns::Edge {
                tail: aux,
                head: v,
                minlen: 0,
                weight: w,
            });
        }
    }
    let x = ns::solve_with(n, &edges, 100 * nl + 1000, true);
    for v in 0..nl {
        lg.nodes[v].x = x[v] as f64;
    }
    for c in 0..nc {
        if used[c] {
            lg.cl_bounds[c] = Some((x[cl_ln(c)] as f64, x[cl_rn(c)] as f64));
        }
    }
    // Disconnected parts of the aux graph are normalized independently: lay the
    // components out left to right in rank order so they never overlap.
    pack_components(lg, &edges, n);
}

/// Shifts aux-graph components so that they appear left to right without overlap.
fn pack_components(lg: &mut LGraph, edges: &[ns::Edge], n: usize) {
    let nl = lg.nodes.len();
    let mut parent: Vec<usize> = (0..n).collect();
    fn find(p: &mut [usize], mut x: usize) -> usize {
        while p[x] != x {
            p[x] = p[p[x]];
            x = p[x];
        }
        x
    }
    for e in edges {
        let (a, b) = (find(&mut parent, e.tail), find(&mut parent, e.head));
        if a != b {
            parent[a.max(b)] = a.min(b);
        }
    }
    let comp: Vec<usize> = (0..nl).map(|v| find(&mut parent, v)).collect();
    let mut comps: Vec<usize> = comp.clone();
    comps.sort_unstable();
    comps.dedup();
    if comps.len() <= 1 {
        return;
    }
    // Rank neighbors always share a component (separation edges), so components
    // only differ for disconnected graphs; place them by first appearance.
    let mut order: Vec<usize> = Vec::new();
    for v in 0..nl {
        if !order.contains(&comp[v]) {
            order.push(comp[v]);
        }
    }
    let mut offset = 0.0;
    for c in order {
        let members: Vec<usize> = (0..nl).filter(|&v| comp[v] == c).collect();
        let min = members
            .iter()
            .map(|&v| lg.nodes[v].x - lg.nodes[v].lw)
            .fold(f64::MAX, f64::min);
        let max = members
            .iter()
            .map(|&v| lg.nodes[v].x + lg.nodes[v].rw)
            .fold(f64::MIN, f64::max);
        for &v in &members {
            lg.nodes[v].x += offset - min;
        }
        offset += max - min + 18.0;
    }
}

/// Centers nodes whose position is not determined by the objective: each node is
/// moved to the middle of its optimal interval, within the room its neighbors leave.
fn balance(ctx: &Ctx, lg: &mut LGraph) {
    let sep = ctx.s.nodesep;
    let labels = flat_label_room(ctx, lg);
    // Packed runs of virtual nodes free up from the outside in, so sweep in both
    // directions until nothing moves.
    for pass in 0..40 {
        let mut moved = false;
        for r in 0..lg.ranks.len() {
            let len = lg.ranks[r].len();
            for k in 0..len {
                let i = if pass % 2 == 0 { k } else { len - 1 - k };
                let v = lg.ranks[r][i];
                // Real nodes keep the network simplex balance; virtual nodes (edge
                // bends and labels) are centered between their neighbors.
                // Sources and sinks (all edges on one side) are centered too.
                let one_sided = lg.inn[v].is_empty() || lg.out[v].is_empty();
                if !matches!(lg.nodes[v].kind, LKind::Virtual | LKind::Label) && !one_sided {
                    continue;
                }
                // Targets: neighbor x adjusted by ports, weighted.
                let mut targets: Vec<(f64, f64)> = Vec::new();
                for &e in lg.out[v].iter().chain(lg.inn[v].iter()) {
                    let ed = &lg.edges[e];
                    let omega = match (is_real(lg, ed.tail), is_real(lg, ed.head)) {
                        (true, true) => 1.0,
                        (false, false) => 8.0,
                        _ => 2.0,
                    };
                    let w = ed.weight * omega;
                    if w <= 0.0 {
                        continue;
                    }
                    let t = if ed.tail == v {
                        lg.nodes[ed.head].x + ed.head_port - ed.tail_port
                    } else {
                        lg.nodes[ed.tail].x + ed.tail_port - ed.head_port
                    };
                    targets.push((t, w));
                }
                if targets.is_empty() {
                    continue;
                }
                targets.sort_by(|a, b| a.0.total_cmp(&b.0));
                let total: f64 = targets.iter().map(|t| t.1).sum();
                let mut acc = 0.0;
                let (mut lo, mut hi) = (targets[0].0, targets[targets.len() - 1].0);
                for k in 0..targets.len() {
                    acc += targets[k].1;
                    if (acc - total / 2.0).abs() < 1e-9 {
                        lo = targets[k].0;
                        hi = targets[k + 1].0;
                        break;
                    }
                    if acc > total / 2.0 {
                        lo = targets[k].0;
                        hi = targets[k].0;
                        break;
                    }
                }
                let x = lg.nodes[v].x;
                if x < lo - 1e-9 || x > hi + 1e-9 {
                    continue; // not on a plateau; NS already chose the best
                }
                // A bend with one edge up and one down sits on the straight line
                // between its neighbors (y is already known), so chains stay straight.
                let mut ideal = (lo + hi) / 2.0;
                if lg.inn[v].len() == 1 && lg.out[v].len() == 1 {
                    let a = &lg.nodes[lg.edges[lg.inn[v][0]].tail];
                    let b = &lg.nodes[lg.edges[lg.out[v][0]].head];
                    let (ax, bx) = (
                        a.x + lg.edges[lg.inn[v][0]].tail_port,
                        b.x + lg.edges[lg.out[v][0]].head_port,
                    );
                    if b.y > a.y {
                        let t = (lg.nodes[v].y - a.y) / (b.y - a.y);
                        ideal = (ax + (bx - ax) * t).clamp(lo, hi);
                    }
                }
                // Room left by the neighbors in the rank.
                let nd = &lg.nodes[v];
                let mut room_lo = f64::MIN;
                let mut room_hi = f64::MAX;
                if i > 0 {
                    let u = lg.ranks[r][i - 1];
                    let un = &lg.nodes[u];
                    room_lo = if un.cluster == nd.cluster {
                        let s = if is_real(lg, u) && is_real(lg, v) {
                            sep
                        } else {
                            sep / 2.0
                        };
                        un.x + un.rw + nd.lw + s + labels.get(&(u, v)).unwrap_or(&0.0)
                    } else {
                        x
                    };
                }
                if i + 1 < lg.ranks[r].len() {
                    let u = lg.ranks[r][i + 1];
                    let un = &lg.nodes[u];
                    room_hi = if un.cluster == nd.cluster {
                        let s = if is_real(lg, u) && is_real(lg, v) {
                            sep
                        } else {
                            sep / 2.0
                        };
                        un.x - un.lw - nd.rw - s - labels.get(&(v, u)).unwrap_or(&0.0)
                    } else {
                        x
                    };
                }
                // Euklid Editor: a node stays inside its cluster as the cluster was placed, or clusters would overlap.
                if let Some(&c) = lg.paths[v].last()
                    && let Some((left, right)) = lg.cl_bounds[c]
                {
                    let m = ctx.clusters[c].margin;
                    room_lo = room_lo.max(left + m + cluster_label_across(ctx, c) + nd.lw);
                    room_hi = room_hi.min(right - m - nd.rw);
                }
                let (a, b) = (lo.max(room_lo), hi.min(room_hi));
                if a > b {
                    continue;
                }
                let target = ideal.clamp(a, b).round();
                let target = target.clamp(a.ceil().min(b), b.floor().max(a));
                if (target - x).abs() >= 1.0 {
                    lg.nodes[v].x = target;
                    moved = true;
                }
            }
        }
        if !moved {
            break;
        }
    }
}

/// Assigns y (in layout orientation, top rank at the smallest y) and returns nothing;
/// cluster boxes are computed in `cluster_boxes`.
fn ycoords(ctx: &Ctx, lg: &mut LGraph) {
    let nr = lg.ranks.len();
    let ranksep = if ctx.has_edge_labels {
        ctx.s.ranksep / 2.0
    } else {
        ctx.s.ranksep
    };
    let mut above = vec![0.0f64; nr];
    let mut below = vec![0.0f64; nr];
    for v in 0..lg.nodes.len() {
        let nd = &lg.nodes[v];
        above[nd.rank] = above[nd.rank].max(nd.ht_above);
        below[nd.rank] = below[nd.rank].max(nd.ht_below);
    }
    // Effective extents including cluster margins and labels.
    let (mut eff_above, mut eff_below) = (above.clone(), below.clone());
    for h in cluster_heights(ctx, lg).into_iter().flatten() {
        eff_above[h.top] = eff_above[h.top].max(h.up);
        eff_below[h.bottom] = eff_below[h.bottom].max(h.down);
    }
    let mut y = vec![0.0f64; nr];
    for r in 0..nr {
        if r == 0 {
            y[0] = eff_above[0];
        } else {
            let normal = below[r - 1] + ranksep + above[r];
            let clusters = eff_below[r - 1] + eff_above[r] + 8.0;
            y[r] = y[r - 1] + normal.max(clusters);
        }
    }
    for v in 0..lg.nodes.len() {
        let r = lg.nodes[v].rank;
        lg.nodes[v].y = y[r];
    }
}

/// How far a cluster reaches above its first and below its last rank.
/// Euklid Editor: from its own nodes and the clusters in it alone, as dot's `clust_ht`; other nodes of the rank do not count.
struct ClusterHeight {
    top: usize,
    bottom: usize,
    up: f64,
    down: f64,
}

fn cluster_heights(ctx: &Ctx, lg: &LGraph) -> Vec<Option<ClusterHeight>> {
    let spans = cluster_spans(ctx, lg);
    let mut all: Vec<Option<ClusterHeight>> = spans.iter().map(|s| s.map(|(top, bottom)| ClusterHeight { top, bottom, up: 0.0, down: 0.0 })).collect();
    for (v, nd) in lg.nodes.iter().enumerate() {
        let Some(&c) = lg.paths[v].last() else { continue };
        let Some(h) = &mut all[c] else { continue };
        let m = ctx.clusters[c].margin;
        if nd.rank == h.top {
            h.up = h.up.max(nd.ht_above + m);
        }
        if nd.rank == h.bottom {
            h.down = h.down.max(nd.ht_below + m);
        }
    }
    // The innermost first, so that a parent finds its children done.
    let mut idx: Vec<usize> = (0..all.len()).collect();
    idx.sort_by_key(|&c| std::cmp::Reverse(ctx.clusters[c].depth));
    for c in idx {
        let Some(h) = &all[c] else { continue };
        let (top, bottom, mut up, mut down) = (h.top, h.bottom, h.up, h.down);
        let m = ctx.clusters[c].margin;
        for (d, cl) in ctx.clusters.iter().enumerate() {
            if let (Some(of), Some(k)) = (cl.parent, &all[d])
                && of == c
            {
                if k.top == top {
                    up = up.max(k.up + m);
                }
                if k.bottom == bottom {
                    down = down.max(k.down + m);
                }
            }
        }
        if ctx.clusters[c].label_top {
            up += cluster_label_along(ctx, c);
        } else {
            down += cluster_label_along(ctx, c);
        }
        all[c] = Some(ClusterHeight { top, bottom, up, down });
    }
    all
}

pub fn cluster_spans(ctx: &Ctx, lg: &LGraph) -> Vec<Option<(usize, usize)>> {
    let mut spans: Vec<Option<(usize, usize)>> = vec![None; ctx.clusters.len()];
    for v in 0..lg.nodes.len() {
        let r = lg.nodes[v].rank;
        for &c in &lg.paths[v] {
            spans[c] = Some(match spans[c] {
                None => (r, r),
                Some((a, b)) => (a.min(r), b.max(r)),
            });
        }
    }
    spans
}

/// Cluster boxes in layout space (x across ranks, y along ranks).
pub fn cluster_boxes(ctx: &Ctx, lg: &LGraph) -> Vec<CBox> {
    let nc = ctx.clusters.len();
    let mut boxes = vec![CBox::default(); nc];
    let heights = cluster_heights(ctx, lg);
    let mut ry = vec![0.0f64; lg.ranks.len()];
    for nd in &lg.nodes {
        ry[nd.rank] = nd.y;
    }
    // Process deepest clusters first so parents can include children.
    let mut idx: Vec<usize> = (0..nc).collect();
    idx.sort_by_key(|&c| std::cmp::Reverse(ctx.clusters[c].depth));
    for c in idx {
        let Some(h) = &heights[c] else { continue };
        let m = ctx.clusters[c].margin;
        let mut x0 = f64::MAX;
        let mut x1 = f64::MIN;
        for v in 0..lg.nodes.len() {
            if lg.paths[v].last() == Some(&c) {
                let nd = &lg.nodes[v];
                if matches!(nd.kind, LKind::Skeleton) {
                    continue;
                }
                x0 = x0.min(nd.x - nd.lw - m - cluster_label_across(ctx, c));
                x1 = x1.max(nd.x + nd.rw + m);
            }
        }
        let (y0, y1) = (ry[h.top] - h.up, ry[h.bottom] + h.down);
        if let Some((ln, rn)) = lg.cl_bounds[c] {
            x0 = x0.min(ln);
            x1 = x1.max(rn);
        }
        for (d, cl) in ctx.clusters.iter().enumerate() {
            if cl.parent == Some(c) && boxes[d].used {
                x0 = x0.min(boxes[d].x0 - m - cluster_label_across(ctx, c));
                x1 = x1.max(boxes[d].x1 + m);
            }
        }
        if x0 > x1 {
            continue;
        }
        // Wide enough for the label.
        if let Some(l) = &ctx.clusters[c].label
            && !ctx.s.rankdir.horizontal()
        {
            let need = l.size().0 + 16.0;
            if x1 - x0 < need {
                let grow = (need - (x1 - x0)) / 2.0;
                x0 -= grow;
                x1 += grow;
                // Stay inside the room network simplex reserved for the cluster.
                if let Some((ln, rn)) = lg.cl_bounds[c] {
                    if x0 < ln {
                        x1 += ln - x0;
                        x0 = ln;
                    }
                    if x1 > rn {
                        x0 -= x1 - rn;
                        x1 = rn;
                    }
                }
            }
        }
        boxes[c] = CBox {
            x0,
            x1,
            y0,
            y1,
            used: true,
        };
    }
    boxes
}
