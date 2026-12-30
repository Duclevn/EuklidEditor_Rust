//! The box of an object (`EntityImageObject`): name and fields without a class spot.

use super::image::IEntityImage;
use super::image_class::{ClassStencil, MembersArea};
use super::types::{PortGeometry, ShapeType};
use crate::abel::{Entity, EntityPortion, Member};
use crate::cucadiagram::CucaDiagram;
use crate::json::JsonValue;
use crate::klimt::color::colors::ColorType;
use crate::klimt::color::HColor;
use crate::klimt::creole::body::LineBefore;
use crate::klimt::creole::display::Display;
use crate::klimt::creole::CreoleMode;
use crate::klimt::drawing::ugraphic::{UGraphic, ULine, URectangle, UShape, UTranslate};
use crate::klimt::font::{Dimension, StringBounder};
use crate::klimt::geom::HorizontalAlignment;
use crate::klimt::shape::{with_margin, EmptyBlock, InnerRect, TextBlock};
use crate::skin::SkinParam;
use crate::stereo::Guillemet;
use crate::style::{queries, Margins, PName, SName, Style};
use std::any::Any;
use std::rc::Rc;

fn empty_block() -> Rc<dyn TextBlock> {
    Rc::new(EmptyBlock {
        width: 0.0,
        height: 0.0,
    })
}

fn style_of(skin: &SkinParam, entity: &Entity, q: &crate::style::StyleQuery) -> Style {
    let q = q.with_stereotype_obj(entity.stereotype().as_ref());
    skin.style_builder()
        .merged_style(&q)
        .unwrap_or_else(|| panic!("no style for object"))
}

struct ObjectHeader {
    name: Rc<dyn TextBlock>,
    stereo: Rc<dyn TextBlock>,
}

impl ObjectHeader {
    fn dimension(&self, sb: &dyn StringBounder) -> Dimension {
        let name = self.name.calculate_dimension(sb);
        let stereo = self.stereo.calculate_dimension(sb);
        Dimension::new(name.width.max(stereo.width), name.height + stereo.height)
    }

    fn draw(&self, ug: &UGraphic, width: f64, height: f64) {
        let sb = ug.string_bounder();
        let dim = self.dimension(sb);
        let stereo = self.stereo.calculate_dimension(sb);
        let name = self.name.calculate_dimension(sb);
        let y = (height - dim.height) / 2.0;
        let x_stereo = (width - stereo.width) / 2.0;
        self.stereo
            .draw(&ug.apply_translate(UTranslate::new(x_stereo, y)));
        let x_name = (width - name.width) / 2.0;
        self.name
            .draw(&ug.apply_translate(UTranslate::new(x_name, y + stereo.height)));
    }
}

/// Euklid Editor: the keys and values of a map in two columns (`TextBlockMap`).
struct MapBody {
    rows: Vec<(Rc<dyn TextBlock>, Option<Rc<dyn TextBlock>>)>,
    color: HColor,
}

const DOT: f64 = 7.0;

impl MapBody {
    fn new(entity: &Entity, style: &Style, skin: &SkinParam) -> Self {
        let config = style.font_configuration(None);
        let (simple, wrap) = (skin.skin_simple(), style.wrap_width());
        let text = |s: &str| {
            let block = Display::with_newlines(Some(s)).create_block(
                &config,
                HorizontalAlignment::Left,
                &simple,
                &wrap,
                CreoleMode::Full,
                None,
                None,
                0.0,
                0.0,
            );
            with_margin(block, Margins::new(2.0, 5.0, 2.0, 5.0))
        };
        let data = entity.get();
        let rows = data.bodier.map_entries().iter().map(|(k, v)| (text(k), (v != "\0").then(|| text(v)))).collect();
        Self { rows, color: config.color().clone() }
    }

    fn columns(&self, sb: &dyn StringBounder) -> (f64, f64) {
        self.rows.iter().fold((0.0, 0.0), |(a, b), (k, v)| {
            let v = v.as_ref().map_or(DOT, |v| v.calculate_dimension(sb).width);
            (k.calculate_dimension(sb).width.max(a), v.max(b))
        })
    }

    fn row_height(row: &(Rc<dyn TextBlock>, Option<Rc<dyn TextBlock>>), sb: &dyn StringBounder) -> f64 {
        let v = row.1.as_ref().map_or(DOT, |v| v.calculate_dimension(sb).height);
        row.0.calculate_dimension(sb).height.max(v)
    }
}

impl TextBlock for MapBody {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        let (a, b) = self.columns(sb);
        Dimension::new(a + b, self.rows.iter().map(|r| Self::row_height(r, sb)).sum())
    }

    fn draw(&self, ug: &UGraphic) {
        let sb = ug.string_bounder();
        let (a, _) = self.columns(sb);
        let mut y = 0.0;
        for row in &self.rows {
            let line = ug.apply_translate(UTranslate::dy(y));
            line.draw(crate::klimt::shape::UHorizontalLine::infinite(1.0, '\0', None));
            let height = Self::row_height(row, sb);
            let width = row.0.calculate_dimension(sb).width;
            row.0.draw(&line.apply_translate(UTranslate::dx((a - width) / 2.0)));
            let right = line.apply_translate(UTranslate::dx(a));
            right.draw(crate::klimt::drawing::ugraphic::ULine::vline(height));
            match &row.1 {
                Some(v) => v.draw(&right),
                None => right
                    .apply_translate(UTranslate::new((DOT + 1.0) / 2.0, (height - DOT) / 2.0))
                    .apply_color(self.color.clone())
                    .apply_back_color(self.color.clone())
                    .draw(crate::klimt::drawing::ugraphic::UEllipse::build(DOT, DOT)),
            }
            y += height;
        }
    }
}

/// Euklid Editor: the value of a `json`, tables in the cells of tables (`TextBlockCucaJSon`).
enum JsonBody {
    Text(Rc<dyn TextBlock>),
    /// Keys and values, or values alone.
    Rows(Vec<(Option<Rc<dyn TextBlock>>, JsonBody)>),
}

impl JsonBody {
    fn new(value: &JsonValue, text: &dyn Fn(&str) -> Rc<dyn TextBlock>) -> Self {
        let words = match value {
            JsonValue::Object(all) => {
                return Self::Rows(all.iter().map(|(k, v)| (Some(text(k)), Self::new(v, text))).collect())
            }
            JsonValue::Array(all) => return Self::Rows(all.iter().map(|v| (None, Self::new(v, text))).collect()),
            JsonValue::String(s) | JsonValue::Number(s) => s.as_str(),
            JsonValue::True => "true",
            JsonValue::False => "false",
            JsonValue::Null => "null",
        };
        Self::Text(text(words))
    }

    fn keys(rows: &[(Option<Rc<dyn TextBlock>>, JsonBody)], sb: &dyn StringBounder) -> f64 {
        let width = |k: &Rc<dyn TextBlock>| k.calculate_dimension(sb).width;
        rows.iter().filter_map(|r| r.0.as_ref()).map(width).fold(0.0, f64::max)
    }

    fn row_height(row: &(Option<Rc<dyn TextBlock>>, JsonBody), sb: &dyn StringBounder) -> f64 {
        let key = row.0.as_ref().map_or(0.0, |k| k.calculate_dimension(sb).height);
        key.max(row.1.calculate_dimension(sb).height)
    }

    fn draw_in(&self, ug: &UGraphic, width: f64) {
        let sb = ug.string_bounder();
        let rows = match self {
            Self::Text(t) => return t.draw(ug),
            Self::Rows(rows) => rows,
        };
        let a = Self::keys(rows, sb);
        let object = rows.iter().any(|r| r.0.is_some());
        if object {
            let height = self.calculate_dimension(sb).height;
            ug.apply_translate(UTranslate::dx(a)).draw(ULine::vline(height));
        }
        let mut y = 0.0;
        for (i, row) in rows.iter().enumerate() {
            let line = ug.apply_translate(UTranslate::dy(y));
            if object || i > 0 {
                line.draw(ULine::hline(width));
            }
            if let Some(key) = &row.0 {
                key.draw(&line);
            }
            row.1.draw_in(&line.apply_translate(UTranslate::dx(a)), width - a);
            y += Self::row_height(row, sb);
        }
    }
}

impl TextBlock for JsonBody {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        match self {
            Self::Text(t) => t.calculate_dimension(sb),
            Self::Rows(rows) => {
                let b = rows.iter().map(|r| r.1.calculate_dimension(sb).width).fold(0.0, f64::max);
                Dimension::new(Self::keys(rows, sb) + b, rows.iter().map(|r| Self::row_height(r, sb)).sum())
            }
        }
    }

    fn draw(&self, ug: &UGraphic) {
        self.draw_in(ug, self.calculate_dimension(ug.string_bounder()).width);
    }
}

pub struct EntityImageObject {
    entity: Entity,
    header: ObjectHeader,
    body: Option<Rc<dyn TextBlock>>,
    json: Option<Rc<JsonBody>>,
    fields: Vec<Member>,
    round_corner: f64,
    style: Style,
    style_header: Style,
    hidden: bool,
}

impl EntityImageObject {
    pub fn new(entity: Entity, cuca: &CucaDiagram, skin: &SkinParam) -> EntityImageObject {
        let is_map = entity.leaf_type() == Some(crate::abel::LeafType::Map);
        let json = entity.get().bodier.json();
        let (own, header) = if json.is_some() {
            (&queries::OBJECTDIAG_JSON, &queries::OBJECTDIAG_JSON_HEADER)
        } else if is_map {
            (&queries::OBJECTDIAG_MAP, &queries::OBJECTDIAG_MAP_HEADER)
        } else {
            (&queries::OBJECTDIAG_OBJECT, &queries::OBJECTDIAG_OBJECT_HEADER)
        };
        let style = style_of(skin, &entity, own);
        let style_header = style_of(skin, &entity, header);
        let round_corner = style.value(PName::RoundCorner).as_double();
        let show_fields = cuca.show_portion(EntityPortion::Field, &entity);

        let mut display = entity.display();
        if skin.strict_uml_style() {
            display = display.underlined_name();
        }
        let skin_simple = skin.skin_simple();
        let name = display.create_block(
            &style_header.font_configuration(Some(&entity.colors())),
            HorizontalAlignment::Center,
            &skin_simple,
            &style_header.wrap_width(),
            CreoleMode::Full,
            None,
            None,
            0.0,
            0.0,
        );
        let name = if json.is_some() || is_map {
            with_margin(name, Margins::new(2.0, 2.0, 2.0, 2.0))
        } else {
            with_margin(name, style.padding())
        };

        let stereo = match (
            &entity.stereotype(),
            cuca.visible_stereotype_labels(&entity),
        ) {
            (Some(st), Some(labels))
                if st.label(Guillemet::DoubleComparator).is_some() && !labels.is_empty() =>
            {
                let q = queries::OBJECTDIAG_OBJECT
                    .add(SName::Stereotype)
                    .for_stereotype_itself(Some(st));
                let s = skin.style_builder().merged_style(&q).expect("stereo style");
                // Euklid Editor: its size is that of `skinparam` alone, whatever the style says.
                let size = skin.get_value("objectstereotypefontsize").and_then(|v| v.trim().parse().ok());
                let block = Display::create(&labels).create_block(
                    &s.font_configuration(None).change_size(size.unwrap_or(12.0)),
                    HorizontalAlignment::Center,
                    &skin_simple,
                    &crate::klimt::creole::LineBreakStrategy::NONE,
                    CreoleMode::Full,
                    None,
                    None,
                    0.0,
                    0.0,
                );
                with_margin(block, Margins::new(0.0, 1.0, 0.0, 1.0))
            }
            _ => empty_block(),
        };

        let fields = entity.get().bodier.fields_to_display();
        let json = json.map(|value| {
            let config = style.font_configuration(None);
            let text = |s: &str| {
                let block = Display::with_newlines(Some(s)).create_block(
                    &config,
                    HorizontalAlignment::Left,
                    &skin_simple,
                    &style.wrap_width(),
                    CreoleMode::Full,
                    None,
                    None,
                    0.0,
                    0.0,
                );
                with_margin(block, Margins::new(2.0, 5.0, 2.0, 5.0))
            };
            Rc::new(JsonBody::new(&value, &text))
        });
        let body: Option<Rc<dyn TextBlock>> = if let Some(json) = &json {
            Some(json.clone())
        } else if is_map {
            Some(Rc::new(MapBody::new(&entity, &style, skin)))
        } else if !show_fields {
            None
        } else if entity.get().bodier.is_body_enhanced() {
            let lines = entity.get().bodier.raw_body_without_hidden();
            Some(super::image_class::member_body(lines, &entity, &style, skin))
        } else if fields.is_empty() {
            Some(Rc::new(LineBefore {
                block: Rc::new(EmptyBlock {
                    width: 10.0,
                    height: 16.0,
                }),
                separator: '\0',
                title: None,
                default_thickness: style.value(PName::LineThickness).as_double(),
            }))
        } else {
            let area: Rc<dyn TextBlock> = Rc::new(MembersArea {
                members: fields.clone(),
                config: style.font_configuration(Some(&entity.colors())),
                wrap: style.wrap_width(),
                skin: skin.clone(),
                icon_size: skin.class_attribute_icon_size(),
                radius: skin.circled_character_radius(),
            });
            Some(Rc::new(LineBefore {
                block: with_margin(area, Margins::new(4.0, 6.0, 4.0, 6.0)),
                separator: '\0',
                title: None,
                default_thickness: style.value(PName::LineThickness).as_double(),
            }))
        };

        EntityImageObject {
            hidden: cuca.is_entity_hidden(&entity),
            entity,
            header: ObjectHeader { name, stereo },
            body,
            json,
            fields,
            round_corner,
            style,
            style_header,
        }
    }
}

impl TextBlock for EntityImageObject {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        let title = self.header.dimension(sb);
        let body = self
            .body
            .as_ref()
            .map_or(Dimension::new(0.0, 0.0), |b| b.calculate_dimension(sb));
        let mut width = body.width.max(title.width + 10.0);
        let min_class_width = self.style.value(PName::MinimumWidth).as_double();
        if width < min_class_width {
            width = min_class_width;
        }
        let height = if self.json.is_some() && body.height == 0.0 {
            13.0
        } else {
            body.height
        };
        Dimension::new(width, title.height + height)
    }

    fn inner_position(&self, member: &str, sb: &dyn StringBounder) -> Option<InnerRect> {
        let (x, y, w, h) = self.body.as_ref()?.inner_position(member, sb)?;
        Some((x, y + self.header.dimension(sb).height, w, h))
    }

    fn draw(&self, ug: &UGraphic) {
        let mut attrs: Vec<(&str, String)> = vec![("class", "entity".to_string())];
        attrs.push((
            "data-qualified-name",
            crate::skin::rose::line::fix_group_value(&self.entity.qualified_name()),
        ));
        if let Some(l) = self.entity.location() {
            attrs.push(("data-source-line", l.position.to_string()));
        }
        attrs.push(("id", self.entity.uid()));
        ug.start_group(&attrs);
        self.draw_internal(ug);
        ug.close_group();
    }
}

impl EntityImageObject {
    fn draw_internal(&self, ug: &UGraphic) {
        let sb = ug.string_bounder();
        let dim_total = self.calculate_dimension(sb);
        let dim_header = self.header.dimension(sb);
        let (width_total, height_total) = (dim_total.width, dim_total.height);
        let mut rect = URectangle::build(width_total, height_total).rounded(self.round_corner);
        let colors = self.entity.colors();
        let mut border = colors.color(ColorType::Line).cloned();
        let mut header_back = colors.color(ColorType::Header).cloned();
        let mut back = colors.color(ColorType::Back).cloned();
        let shadow = self.style.shadowing();
        let border = border
            .take()
            .unwrap_or_else(|| self.style.value(PName::LineColor).as_color());
        let header_back = header_back.take().unwrap_or_else(|| match &back {
            None => self.style_header.value(PName::BackGroundColor).as_color(),
            Some(b) => b.clone(),
        });
        let back = back
            .take()
            .unwrap_or_else(|| self.style.value(PName::BackGroundColor).as_color());
        rect.delta_shadow = shadow;
        let ug = ug.apply_color(border).apply_back_color(back.clone());
        let stroke = colors.mute_stroke(self.style.stroke());
        if back != header_back {
            let mut rect2 =
                URectangle::build(width_total, dim_header.height).rounded(self.round_corner);
            rect2.delta_shadow = 0.0;
            ug.clone()
                .apply_back_color(header_back)
                .apply_stroke(stroke)
                .draw(rect2);
            rect.delta_shadow = 0.0;
            ug.clone()
                .apply_stroke(stroke)
                .apply_back_color(HColor::TRANSPARENT)
                .draw(rect);
        } else {
            ug.apply_stroke(stroke).draw(rect);
        }
        self.header.draw(&ug, width_total, dim_header.height);
        if let Some(json) = &self.json {
            json.draw_in(&ug.apply_translate(UTranslate::dy(dim_header.height)), width_total);
        } else if let Some(body) = &self.body {
            let ug2 = ug.apply_stencil(Rc::new(ClassStencil(width_total)), stroke);
            body.draw(&ug2.apply_translate(UTranslate::dy(dim_header.height)));
        }
    }
}

impl IEntityImage for EntityImageObject {
    fn shape_type(&self) -> ShapeType {
        if super::ports::has_ports(&self.entity) {
            ShapeType::RectangleHtmlForPorts
        } else {
            ShapeType::Rectangle
        }
    }

    fn ports(&self, sb: &dyn StringBounder) -> Vec<PortGeometry> {
        super::ports::member_ports(&self.entity, &self.fields, sb, |m, sb| {
            self.inner_position(m, sb)
        })
    }

    fn shield(&self, _sb: &dyn StringBounder) -> Margins {
        self.entity.margins()
    }

    fn is_hidden(&self) -> bool {
        self.hidden
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

fn _unused(_: &UShape) {}
