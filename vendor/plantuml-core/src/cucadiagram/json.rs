//! Euklid Editor: `json Name { … }` in the diagrams of entities (`CommandCreateJson`, `CommandCreateJsonSingleLine`).

use super::CucaHolder;
use crate::abel::LeafType;
use crate::classdiagram::commands::back_color;
use crate::command::{
    Command, CommandControl, CommandExecutionResult, ParserPass, SingleLineCommand,
};
use crate::json::JsonValue;
use crate::klimt::creole::display::Display;
use crate::regex::{IRegex, RegexResult};
use crate::stereo::Stereotype;
use crate::text::{BlocLines, LineLocation};
use crate::url::{UrlBuilder, UrlMode};

fn head() -> Vec<IRegex> {
    vec![
        IRegex::start(),
        IRegex::named("TYPE", "(json)"),
        IRegex::space_one_or_more(),
        IRegex::named("NAME", "(?:[%g]([^%g]+)[%g][%s]+as[%s]+)?([%pLN_.]+)"),
        IRegex::space_zero_or_more(),
        crate::stereo::optional_pattern("STEREO"),
        IRegex::space_zero_or_more(),
        crate::url::optional(),
        IRegex::space_zero_or_more(),
        back_color().regex(),
        IRegex::space_zero_or_more(),
    ]
}

fn create<D: CucaHolder>(
    d: &mut D,
    location: Option<LineLocation>,
    arg: &RegexResult,
    json: JsonValue,
) -> CommandExecutionResult {
    let id = d.cuca().clean_id(arg.get("NAME", 1)).unwrap_or_default();
    let quark = match d.cuca_mut().quark_in_context(false, &id) {
        Ok(q) => q,
        Err((m, s)) => return CommandExecutionResult::error_with_score(m, s),
    };
    if quark.data().is_some() {
        return CommandExecutionResult::error(format!("JSON already exists: {}", quark.name()));
    }
    let display = arg
        .get("NAME", 0)
        .map_or_else(|| quark.name().to_string(), str::to_string);
    let entity = d.cuca_mut().really_create_leaf(
        location,
        quark,
        Display::with_newlines(Some(&display)),
        LeafType::Json,
    );
    entity.set_json(json);
    if let Some(st) = arg.get("STEREO", 0) {
        let radius = d.cuca().base.skin_param.circled_character_radius();
        entity.set_stereotype(Some(Stereotype::build_complex(st, radius)));
        entity.set_stereostyle(st);
    }
    if let Some(u) = arg.get(crate::url::URL_KEY, 0) {
        let top = d.cuca().base.skin_param.get_value("topurl");
        if let Some(url) = UrlBuilder::new(top, UrlMode::Strict).url(u) {
            entity.add_url(url);
        }
    }
    let Some(colors) = back_color().colors(arg) else {
        return CommandExecutionResult::bad_color();
    };
    entity.set_colors(colors);
    CommandExecutionResult::ok()
}

struct CreateJson {
    starting: IRegex,
}

/// The value between the braces, once they are all closed.
fn value(lines: &BlocLines) -> Option<JsonValue> {
    let mut text = String::from("{");
    for l in lines.sub_extract(1, 0).iter() {
        text.push('\n');
        text.push_str(l.string());
    }
    JsonValue::parse(&text).ok()
}

impl<D: CucaHolder> Command<D> for CreateJson {
    fn is_valid(&self, lines: &BlocLines) -> CommandControl {
        let Some(first) = lines.first() else {
            return CommandControl::NotOk;
        };
        // Asked for each line that comes in, so the first is looked at once.
        if lines.size() == 1 {
            return if self.starting.is_match(first.trimmed().string()) {
                CommandControl::OkPartial
            } else {
                CommandControl::NotOk
            };
        }
        let closed = lines.last().trimmed().string().ends_with('}');
        if closed && value(lines).is_some() {
            CommandControl::Ok
        } else {
            CommandControl::OkPartial
        }
    }

    fn execute(&self, d: &mut D, lines: &BlocLines, _: ParserPass) -> CommandExecutionResult {
        let first = lines.first().expect("first").trimmed();
        let arg = self.starting.matcher(first.string()).expect("starts");
        match value(lines) {
            Some(json) => create(d, lines.location(), &arg, json),
            None => CommandExecutionResult::error("Bad data"),
        }
    }
}

pub fn commands<D: CucaHolder + 'static>() -> Vec<Box<dyn Command<D>>> {
    let mut many = head();
    many.extend([IRegex::leaf(r"\{"), IRegex::space_zero_or_more(), IRegex::end()]);
    let mut one = head();
    one.extend([
        IRegex::named(
            "DATA",
            r#"(true|false|-?\d+|null|".*"|\[.*\]|\{[%s]*[%g](?:\\[%g]|[^%g])+[%g][%s]*:.*\})"#,
        ),
        IRegex::end(),
    ]);
    vec![
        Box::new(CreateJson {
            starting: IRegex::concat(many),
        }),
        Box::new(SingleLineCommand::new(
            IRegex::concat(one),
            |d: &mut D, loc, arg, _| match JsonValue::parse(arg.get("DATA", 0).unwrap_or("")) {
                Ok(json) => create(d, loc, arg, json),
                Err(_) => CommandExecutionResult::error("Bad data"),
            },
        )),
    ]
}
