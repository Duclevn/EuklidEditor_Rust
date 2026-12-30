//! Euklid Editor: layered layout by `oxidot`, told in the form of Graphviz's JSON that the drawings read.

use oxidot::layout::{Arrow, Layout, Point};
use oxidot::Graph;
use std::fmt::Write;

fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32).unwrap(),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Graphviz counts `y` from the bottom.
fn at(lay: &Layout, p: Point) -> String {
    format!("{:.3},{:.3}", p.x, lay.height - p.y)
}

/// Lays `dot` out and tells it as `json` or `svg`.
pub(crate) fn render_dot(dot: &str, format: &str) -> Result<String, String> {
    // A fault in the layout of one odd diagram must not end more than that diagram.
    let (g, lay) = std::panic::catch_unwind(|| {
        let g = oxidot::parse(dot).map_err(|e| format!("{e:?}"))?;
        let mut lay = oxidot::layout(&g);
        same_tails(&g, &mut lay);
        reach_sides(&g, &mut lay);
        Ok::<_, String>((g, lay))
    })
    .map_err(|_| "the layout stopped".to_owned())??;
    Ok(match format {
        "json" => json(&g, &lay),
        _ => oxidot::svg::render(&g, &lay, &mut Vec::new()),
    })
}

/// Size of a node as it is drawn: a table is smaller than the node around it.
fn drawn_size(l: &oxidot::layout::NodeLayout) -> (f64, f64) {
    match &l.label {
        oxidot::layout::Label::Html(t) => (t.width, t.height),
        _ => (l.width, l.height),
    }
}

/// A link to one row of a node ends beside it, at the edge of the room around the table: bring it to the table.
fn reach_sides(g: &Graph, lay: &mut Layout) {
    const ROOM: f64 = 12.0;
    let near = |n: &oxidot::layout::NodeLayout, p: &mut Point| {
        if !matches!(n.label, oxidot::layout::Label::Html(_)) {
            return;
        }
        let (w, h) = drawn_size(n);
        let x = p.x.clamp(n.pos.x - w / 2.0, n.pos.x + w / 2.0);
        let y = p.y.clamp(n.pos.y - h / 2.0, n.pos.y + h / 2.0);
        if (p.x - x).abs() < ROOM && (p.y - y).abs() < ROOM {
            *p = Point::new(x, y);
        }
    };
    for (e, l) in g.edges.iter().zip(&mut lay.edges) {
        if let [first, .., last] = &mut l.points[..] {
            near(&lay.nodes[e.tail], first);
            near(&lay.nodes[e.head], last);
        }
    }
}

/// Links that ask for it (`sametail`) leave their node at one point, where one triangle stands for them all.
fn same_tails(g: &Graph, lay: &mut Layout) {
    let mut groups: std::collections::BTreeMap<(usize, String), Vec<usize>> = Default::default();
    for (i, e) in g.edges.iter().enumerate() {
        if let Some(name) = e.attrs.get("sametail") {
            groups.entry((e.tail, name.to_string())).or_default().push(i);
        }
    }
    for edges in groups.values() {
        let drawn: Vec<usize> = edges.iter().copied().filter(|i| lay.edges[*i].points.len() > 1).collect();
        if drawn.len() < 2 {
            continue;
        }
        let (mut x, mut y) = (0.0, 0.0);
        for i in &drawn {
            x += lay.edges[*i].points[0].x / drawn.len() as f64;
            y += lay.edges[*i].points[0].y / drawn.len() as f64;
        }
        for i in drawn {
            let p = &mut lay.edges[i].points;
            let (dx, dy) = (x - p[0].x, y - p[0].y);
            p[0] = Point::new(x, y);
            p[1] = Point::new(p[1].x + dx, p[1].y + dy);
        }
    }
}

fn json(g: &Graph, lay: &Layout) -> String {
    let mut objects = Vec::new();
    for c in &lay.clusters {
        let (r, h) = (c.rect, lay.height);
        objects.push(format!(
            "{{\"name\":{},\"bb\":\"{:.3},{:.3},{:.3},{:.3}\"}}",
            quoted(&g.subgraphs[c.subgraph].name), r.x, h - r.y - r.height, r.x + r.width, h - r.y
        ));
    }
    for (n, l) in g.nodes.iter().zip(&lay.nodes) {
        let (x, y) = (l.pos.x, lay.height - l.pos.y);
        let (w, h) = drawn_size(l);
        let (a, b) = (w / 2.0, h / 2.0);
        objects.push(format!(
            "{{\"name\":{},\"pos\":\"{x:.3},{y:.3}\",\"_draw_\":[{{\"op\":\"p\",\"points\":[[{:.3},{:.3}],[{:.3},{:.3}]]}}]}}",
            quoted(&n.name), x - a, y - b, x + a, y + b
        ));
    }
    let mut edges = Vec::new();
    for l in &lay.edges {
        let mut parts: Vec<String> = Vec::new();
        if !l.points.is_empty() {
            let mut pos = String::new();
            let mut tip = |key: &str, a: &Option<Arrow>| {
                if let Some(a) = a {
                    write!(pos, "{key},{} ", at(lay, a.tip)).unwrap();
                }
            };
            tip("s", &l.tail_arrow);
            tip("e", &l.head_arrow);
            let points: Vec<String> = l.points.iter().map(|p| at(lay, *p)).collect();
            parts.push(format!("\"pos\":\"{pos}{}\"", points.join(" ")));
        }
        for (key, label) in [("lp", &l.label), ("head_lp", &l.head_label), ("tail_lp", &l.tail_label)] {
            if let Some(label) = label {
                parts.push(format!("\"{key}\":\"{}\"", at(lay, label.pos)));
            }
        }
        edges.push(format!("{{{}}}", parts.join(",")));
    }
    format!("{{\"objects\":[{}],\"edges\":[{}]}}", objects.join(","), edges.join(","))
}
