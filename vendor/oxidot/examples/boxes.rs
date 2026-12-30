//! Tells where nodes, clusters and the labels of edges (label, tail, head) stand: `cargo run -p oxidot --example boxes -- files.dot…`, one JSON line each.
fn main() {
    for f in std::env::args().skip(1) {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        let done = std::panic::catch_unwind(|| {
            let g = oxidot::parse(&text).ok()?;
            let lay = oxidot::layout(&g);
            let nodes: Vec<String> = lay.nodes.iter().zip(&g.nodes).map(|(l, n)| format!("[{:?},{:.1},{:.1},{:.1},{:.1}]", n.name, l.pos.x, lay.height - l.pos.y, l.width, l.height)).collect();
            let clusters: Vec<String> = lay.clusters.iter().map(|c| format!("[{:?},{:.1},{:.1},{:.1},{:.1}]", g.subgraphs[c.subgraph].name, c.rect.x, lay.height - c.rect.y - c.rect.height, c.rect.x + c.rect.width, lay.height - c.rect.y)).collect();
            let labels: Vec<String> = lay.edges.iter().map(|e| {
                let one = |l: &Option<oxidot::layout::LabelLayout>| l.as_ref().map_or("null".to_owned(), |l| format!("[{:.1},{:.1}]", l.pos.x, lay.height - l.pos.y));
                format!("[{},{},{}]", one(&e.label), one(&e.tail_label), one(&e.head_label))
            }).collect();
            Some(format!("{{\"file\":{f:?},\"w\":{:.1},\"h\":{:.1},\"nodes\":[{}],\"clusters\":[{}],\"labels\":[{}]}}", lay.width, lay.height, nodes.join(","), clusters.join(","), labels.join(",")))
        });
        match done {
            Ok(Some(l)) => println!("{l}"),
            _ => println!("{{\"file\":{f:?}}}"),
        }
    }
}
