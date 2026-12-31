//! The documentation of an API: every word that Swagger UI 5 shows, and what a hand can do with it.
//! The samples in `data/apis` are made up. Their words in `data/apis-words` were compared with those of Swagger UI by
//! `tools/reference/openapi.py`; `EUKLID_WRITE=1` writes them anew.
use euklid_paint::{Canvas, Color};
use euklid_preview::draw::DiagramColors;
use euklid_preview::flow::{Api, Block, Kind};
use euklid_preview::structured::Written;
use euklid_preview::{openapi, Action, Page, Theme};
use std::path::Path;
use std::time::Duration;

fn color(s: &str) -> Color {
    Color::hex(s).unwrap()
}
fn theme() -> Theme {
    let (white, black, grey) = (color("#FFFFFF"), color("#202020"), color("#808080"));
    Theme {
        background: white,
        foreground: black,
        muted: grey,
        link: black,
        accent: black,
        code_background: white,
        border: grey,
        rule: grey,
        quote: grey,
        subtle: white,
        paper: white,
        paper_border: grey,
        api_paper: white,
        api_border: grey,
        selection: grey,
        error: black,
        alert_note: grey,
        alert_good: grey,
        alert_careful: grey,
        alert_danger: grey,
        syntax: [black; euklid_syntax::Class::COUNT],
        diagram: DiagramColors { background: white, text: black, fill: white, stroke: grey, accent: black, line: grey },
    }
}
fn page(text: &str) -> Page {
    let mut p = Page::new(theme(), || {});
    p.resize(900, 900, 1.0);
    p.set_blocks(openapi::blocks(text, Written::Yaml).unwrap());
    p
}
fn words(p: &mut Page) -> String {
    while p.work(Duration::from_secs(5)) {}
    p.select_all();
    let s = p.selected_text().unwrap_or_default();
    p.clear_selection();
    s
}
fn all_open(text: &str) -> String {
    let mut p = page(text);
    p.open_operations();
    words(&mut p)
}
/// The words between two others, on one line.
fn between<'s>(s: &'s str, from: &str, to: &str) -> &'s str {
    let at = s.find(from).unwrap_or_else(|| panic!("no {from:?} in {s}")) + from.len();
    let rest = &s[at..];
    &rest[..rest.find(to).unwrap_or(rest.len())]
}
fn api(paths: &str, more: &str) -> String {
    format!("{{\"openapi\":\"3.0.3\",\"info\":{{\"title\":\"T\",\"version\":\"1\"}},\"paths\":{paths}{more}}}")
}
/// The example for a schema of OpenAPI 3.0 beside some named ones.
fn example(media: &str, schema: &str, named: &str) -> String {
    let s = all_open(&api(
        &format!("{{\"/a\":{{\"get\":{{\"responses\":{{\"200\":{{\"description\":\"ok\",\"content\":{{\"{media}\":{{\"schema\":{schema}}}}}}}}}}}}}}}"),
        &format!(",\"components\":{{\"schemas\":{{{named}}}}}"),
    ));
    between(&s, "Example Value\nSchema\n", "\nNo links").to_owned()
}

/// Presses what the page shows of an action, wherever that is.
fn press(p: &mut Page, mut which: impl FnMut(&Action) -> bool) -> bool {
    press_within(p, 900, &mut which)
}
fn press_within(p: &mut Page, width: usize, which: &mut impl FnMut(&Action) -> bool) -> bool {
    words(p);
    let mut y = 0.0;
    while y < p.content_height() {
        p.scroll_to(y);
        for py in (0..900).step_by(5) {
            for px in (0..width).step_by(7) {
                match p.action_at(px as f32, py as f32) {
                    Some(a) if which(&a) => {
                        match a {
                            Action::Fold(id) => p.fold(id),
                            Action::Pick(id, n) => p.pick(id, n),
                            _ => {}
                        }
                        return true;
                    }
                    _ => {}
                }
            }
        }
        y += 850.0;
    }
    false
}

#[test]
fn every_word_is_there() {
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
    let mut files: Vec<_> = std::fs::read_dir(data.join("apis")).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    assert!(files.len() >= 4);
    // Where a time is asked for, the example has the one of now.
    let now = regex::Regex::new(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z").unwrap();
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let mut p = page(&text);
        let mut all = format!("##### As it comes\n{}", words(&mut p));
        p.open_operations();
        all += &format!("\n##### With every operation open\n{}", words(&mut p));
        p.show_schemas(2);
        all += &format!("\n##### With the schemas in place of the examples\n{}\n", words(&mut p));
        let all = now.replace_all(&all, "NOW").into_owned();
        let known = data.join("apis-words").join(format!("{}.txt", f.file_stem().unwrap().to_string_lossy()));
        if std::env::var_os("EUKLID_WRITE").is_some() {
            std::fs::create_dir_all(known.parent().unwrap()).unwrap();
            std::fs::write(&known, &all).unwrap();
        }
        let was = std::fs::read_to_string(&known).unwrap().replace("\r\n", "\n");
        for (i, (a, b)) in all.lines().zip(was.lines()).enumerate() {
            assert_eq!(a, b, "{} line {}", known.display(), i + 1);
        }
        assert_eq!(all.lines().count(), was.lines().count(), "{}", known.display());
    }
}

#[test]
fn examples_are_made_as_there() {
    let e = |s: &str| example("application/json", s, "\"P\":{\"type\":\"object\",\"properties\":{\"p\":{\"$ref\":\"#/components/schemas/P\"},\"n\":{\"type\":\"integer\"}}}");
    assert_eq!(e("{\"type\":\"string\"}"), "\"string\"");
    assert_eq!(e("{\"type\":\"string\",\"format\":\"email\"}"), "\"user@example.com\"");
    assert_eq!(e("{\"type\":\"string\",\"format\":\"uuid\"}"), "\"3fa85f64-5717-4562-b3fc-2c963f66afa6\"");
    assert_eq!(e("{\"type\":\"string\",\"minLength\":9}"), "\"stringstr\"");
    assert_eq!(e("{\"type\":\"string\",\"maxLength\":3}"), "\"str\"");
    assert_eq!(e("{\"type\":\"integer\"}"), "0");
    assert_eq!(e("{\"type\":\"number\",\"minimum\":2.5}"), "2.5");
    assert_eq!(e("{\"type\":\"boolean\"}"), "true");
    assert_eq!(e("{\"type\":\"array\",\"items\":{\"type\":\"boolean\"},\"minItems\":2}"), "[\n  true,\n  true\n]");
    assert_eq!(e("{\"type\":\"string\",\"default\":\"d\",\"example\":\"e\"}"), "\"e\"");
    assert_eq!(e("{\"type\":\"string\",\"enum\":[\"b\",\"a\"]}"), "\"b\"");
    // From here on it would go round in circles.
    assert_eq!(e("{\"$ref\":\"#/components/schemas/P\"}"), "{\n  \"p\": \"string\",\n  \"n\": 0\n}");
    let x = example("application/xml", "{\"$ref\":\"#/components/schemas/P\"}", "\"P\":{\"type\":\"object\",\"xml\":{\"name\":\"pet\"},\"properties\":{\"id\":{\"type\":\"integer\",\"xml\":{\"attribute\":true}},\"t\":{\"type\":\"array\",\"xml\":{\"wrapped\":true},\"items\":{\"type\":\"string\",\"example\":\"a<b\"}}}}");
    assert_eq!(x, "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<pet id=\"0\">\n        <t>\n                <t>a&lt;b</t>\n        </t>\n</pet>");
}

/// What each part of an `allOf` refers to lies on the way to its own members, not to those of the parts beside it: a base
/// that a schema and what it holds are both made from is no circle.
#[test]
fn a_base_may_come_again_further_down() {
    let base = r#""Base":{"type":"object","properties":{"id":{"type":"integer"}}}"#;
    let named = format!(
        r##"{base},"Person":{{"allOf":[{{"$ref":"#/components/schemas/Base"}},{{"type":"object","properties":{{"name":{{"type":"string"}}}}}}]}},"Story":{{"allOf":[{{"$ref":"#/components/schemas/Base"}},{{"type":"object","properties":{{"by":{{"type":"array","items":{{"$ref":"#/components/schemas/Person"}}}}}}}}]}}"##
    );
    let e = |s: &str, named: &str| example("application/json", s, named).split_whitespace().collect::<String>();
    assert_eq!(e(r##"{"$ref":"#/components/schemas/Story"}"##, &named), r#"{"id":0,"by":[{"id":0,"name":"string"}]}"#);
    // A base that holds itself goes round in circles all the same, and no further.
    let tree = r##""Node":{"type":"object","properties":{"next":{"$ref":"#/components/schemas/Node"}}},"Leaf":{"allOf":[{"$ref":"#/components/schemas/Node"},{"properties":{"n":{"type":"integer"},"up":{"$ref":"#/components/schemas/Leaf"}}}]}"##;
    assert_eq!(e(r##"{"$ref":"#/components/schemas/Leaf"}"##, tree), r#"{"next":"string","n":0,"up":"string"}"#);
    // Nothing of how that is noted shows.
    let all = all_open(&api("{}", &format!(",\"components\":{{\"schemas\":{{{tree}}}}}")));
    assert!(!all.contains('\0'));
}
/// The list of schemas names one that is shut as the document does, and by the title of its parts once it is open.
#[test]
fn a_schema_that_is_shut_has_its_own_name() {
    let text = api("{}", r##","components":{"schemas":{"statusOfSms":{"allOf":[{"type":"object","title":"SMS","properties":{"a":{"type":"string"}}}]},"other":{"type":"object","title":"Other"}}}"##);
    let mut p = page(&text);
    let shown = words(&mut p);
    assert!(shown.contains("statusOfSms") && !shown.contains("SMS\n") && shown.contains("Other"), "{shown}");
}
/// XML that is written out in the document is not put as a text into more XML.
#[test]
fn an_example_of_xml_is_shown_as_it_is() {
    let given = r#"{"/a":{"get":{"responses":{"200":{"description":"ok","content":{"text/xml":{"example":"<a x=\"1\">\n  <b>2 &lt; 3</b>\n</a>"}}}}}}}"#;
    let shown = all_open(&api(given, ""));
    assert!(shown.contains("<a x=\"1\">\n  <b>2 &lt; 3</b>\n</a>") && !shown.contains("notagname"), "{shown}");
}

#[test]
fn a_huge_example_ends_and_says_so() {
    // Ten in ten in ten: a million million of them.
    let mut named = vec!["\"S0\":{\"type\":\"string\"}".to_owned()];
    for i in 1..12 {
        let members: Vec<String> = (0..10).map(|m| format!("\"m{m}\":{{\"$ref\":\"#/components/schemas/S{}\"}}", i - 1)).collect();
        named.push(format!("\"S{i}\":{{\"type\":\"object\",\"properties\":{{{}}}}}", members.join(",")));
    }
    let start = std::time::Instant::now();
    let s = example("application/json", "{\"$ref\":\"#/components/schemas/S11\"}", &named.join(","));
    assert!(s.len() < 4_000_000, "{}", s.len());
    assert!(s.ends_with("This example is not complete: all of it would be too large."), "{}", &s[s.len() - 300..]);
    assert!(start.elapsed() < Duration::from_secs(20), "{:?}", start.elapsed());
}

/// JSON stands chosen in an answer that has it, whatever comes first. The body of a request begins with the first.
#[test]
fn json_comes_first_in_an_answer() {
    let of = |a: &str, b: &str| format!(r#"{{"application/{a}":{{"example":"<{a}/>"}},"application/{b}":{{"example":{{"{b}":1}}}}}}"#);
    let text = api(&format!(r#"{{"/a":{{"post":{{"requestBody":{{"content":{}}},"responses":{{"200":{{"description":"ok","content":{}}}}}}}}}}}"#, of("xml", "json"), of("xml", "json")), "");
    let all = all_open(&text);
    let (body, answer) = all.split_once("Responses").expect("both parts");
    assert!(body.contains("\n<xml/>") && !body.contains("\"json\": 1"), "{body}");
    assert!(answer.contains("\"json\": 1") && !answer.contains("<xml/>"), "{answer}");
}
/// Tabs were drawn as boxes; an example that is a text is read as YAML where YAML is asked for.
#[test]
fn xml_and_yaml_are_set_as_there() {
    let pet = r#"{"type":"object","xml":{"name":"pet"},"properties":{"name":{"type":"string"}}}"#;
    let shown = example("application/xml", pet, "");
    assert!(shown.contains("\n        <name>string</name>\n"), "{shown}");
    let shown = all_open(&api(r#"{"/a":{"get":{"responses":{"200":{"description":"ok","content":{"application/yaml":{"example":"a: 1\nb: [2]\n"}}}}}}}"#, ""));
    assert!(shown.contains("a: 1\nb:\n  - 2"), "{shown}");
}
#[test]
fn a_choice_changes_what_is_shown() {
    let text = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/apis/kitchen-3.0.yaml")).unwrap();
    let mut p = page(&text);
    assert!(!words(&mut p).contains("Computed URL"));
    // The list of servers opens and one is taken from it.
    let mut seen = vec![];
    assert!(press_within(&mut p, 400, &mut |a| matches!(a, Action::Fold(_))));
    assert!(press(&mut p, |a| match a {
        Action::Pick(_, n) => {
            seen.push(*n);
            *n == 1
        }
        _ => false,
    }));
    let s = words(&mut p);
    assert!(s.contains("Computed URL:\nhttps://hanoi.kitchen.example:8443"), "{s}");
}

#[test]
fn what_is_wrong_is_said_and_can_be_hidden() {
    let text = api("{\"/a\":{\"get\":{\"responses\":{\"200\":{\"$ref\":\"#/components/responses/Gone\"}}}}}", "");
    let mut p = page(&text);
    let s = words(&mut p);
    assert!(s.starts_with("Errors\nHide\nResolver error\nat paths./a.get.responses.200.$ref\nCould not resolve reference: Could not resolve pointer: /components/responses/Gone does not exist in document"), "{s}");
    assert!(press(&mut p, |a| matches!(a, Action::Fold(_))));
    let s = words(&mut p);
    assert!(s.starts_with("Errors\nShow\n\nT"), "{s}");
    // An example may hold whatever it likes.
    let text = api("{\"/a\":{\"get\":{\"responses\":{\"200\":{\"description\":\"\",\"content\":{\"application/json\":{\"example\":{\"$ref\":\"#/nothing\"}}}}}}}}", "");
    assert!(!words(&mut page(&text)).contains("Errors"));
}

#[test]
fn references_to_elsewhere_are_refused() {
    for to in ["https://example.org/a.json", "other.yaml#/a", "file:///etc/passwd", "#//example.org/a", "#http://example.org"] {
        let b = openapi::blocks(&api(&format!("{{\"/a\":{{\"$ref\":\"{to}\"}}}}"), ""), Written::Yaml).unwrap();
        assert!(matches!(&b[0].kind, Kind::Problem(s) if s.contains("OpenAPI references are not allowed: $.paths./a.$ref: only same-document fragment references are allowed")), "{to}: {:?}", b[0].kind);
        // Its source is there all the same.
        assert!(b.iter().any(|b| matches!(&b.kind, Kind::Code { text, .. } if text.contains(to))), "{to}");
    }
}

#[test]
fn links_and_pictures_in_the_words_lead_nowhere() {
    let text = api("{}", ",\"tags\":[{\"name\":\"a\",\"description\":\"[here](https://example.org/x) ![p](https://example.org/p.png) <img src=https://example.org/q.png> <script>alert(1)</script>\"}]").replace("\"version\":\"1\"", "\"version\":\"1\",\"description\":\"[there](javascript:alert(1)) <a href='https://example.org'>go</a>\"");
    let mut p = page(&text);
    let s = words(&mut p);
    assert!(s.contains("there") && s.contains("go"), "{s}");
    // A script is taken out, as in 1.1.1.
    assert!(!s.contains("alert") && !s.contains("javascript") && !s.contains("example.org"), "{s:?}");
    assert!(!press(&mut p, |a| !matches!(a, Action::Fold(_))), "something can be pressed");
}

/// Long code scrolls in itself, and then the page goes on.
#[test]
fn a_long_example_scrolls_in_itself() {
    let members: Vec<String> = (0..60).map(|i| format!("\"member{i}\":{{\"type\":\"string\"}}")).collect();
    let text = api(&format!("{{\"/a\":{{\"get\":{{\"responses\":{{\"200\":{{\"description\":\"ok\",\"content\":{{\"application/json\":{{\"schema\":{{\"type\":\"object\",\"properties\":{{{}}}}}}}}}}}}}}}}}}}", members.join(",")), "");
    let mut p = page(&text);
    p.resize(900, 600, 1.0);
    p.open_operations();
    words(&mut p);
    assert!(p.content_height() < 1500.0, "{}", p.content_height());
    let mut px = vec![0; 900 * 600 * 4];
    p.scroll_to(p.content_height() - 700.0);
    let top = p.scroll();
    p.paint(&mut Canvas::new(&mut px, 900, 600));
    let before = px.clone();
    p.scroll_by(400.0, 400.0, 0.0, 60.0);
    assert_eq!(p.scroll(), top);
    p.paint(&mut Canvas::new(&mut px, 900, 600));
    assert!(px != before);
    // What is found further down comes into view.
    let f = euklid_core::find::Finder::new("member58", Default::default()).unwrap();
    assert_eq!(p.find(Some(&f)), 1);
    p.find_step(true);
    p.show_found();
    let after = px.clone();
    p.paint(&mut Canvas::new(&mut px, 900, 600));
    assert!(px != after);
    for _ in 0..80 {
        p.scroll_by(400.0, 300.0, 0.0, 60.0);
    }
    assert!(p.scroll() > top);
}

#[test]
fn only_what_changed_is_laid_out_anew() {
    let one = "{\"/a\":{\"get\":{\"summary\":\"A\",\"responses\":{}}},\"/b\":{\"get\":{\"summary\":\"B\",\"responses\":{}}}}";
    let blocks = |s: &str| -> Vec<Block> { openapi::blocks(&api(s, ""), Written::Yaml).unwrap().into_iter().filter(|b| matches!(b.kind, Kind::Api(Api::Operation { .. }))).collect() };
    let (a, b) = (blocks(one), blocks(&one.replace("\"B\"", "\"New\"")));
    assert_eq!(a.len(), 2);
    assert!(a[0] == b[0]);
    assert!(a[1] != b[1]);
}

/// YAML would take it, but no tool that reads the file as JSON does: the preview says where the mistake is.
#[test]
fn broken_json_is_not_drawn_as_if_it_were_whole() {
    let good = r#"{"openapi": "3.0.0", "info": {"title": "Sách", "version": "1"}, "paths": {}}"#;
    assert!(matches!(openapi::blocks(good, Written::Json).unwrap()[0].kind, Kind::Api(_)));
    for bad in [good.replace("{}}", "{},}"), good.replace("{}}", "{}"), good.replace('"', "'"), good.replace("{}}", "{}} x"), format!("// words\n{good}")] {
        let b = openapi::blocks(&bad, Written::Json).unwrap();
        assert!(matches!(&b[0].kind, Kind::Problem(p) if p.contains("not valid JSON") && p.contains("line ")), "{bad}");
        assert!(matches!(&b[1].kind, Kind::Code { language, text } if language == "json" && *text == bad));
    }
}

/// A version without quotes is a number. 1.1.1 and Swagger UI don't take it for an API either.
#[test]
fn a_version_that_is_a_number_makes_no_api() {
    for t in ["swagger: 2.0\npaths: {}\n", "openapi: 3.0\npaths: {}\n", "swagger: \"1.2\"\n", "- openapi: \"3.0.0\"\n"] {
        assert!(openapi::blocks(t, Written::Yaml).is_none(), "{t}");
    }
    assert!(openapi::blocks("swagger: \"2.0\"\npaths: {}\n", Written::Yaml).is_some());
    assert!(openapi::blocks("openapi: 3.0.0\npaths: {}\n", Written::Yaml).is_some());
}
