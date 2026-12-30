//! A package with nothing inside, drawn as a leaf (`EntityImageEmptyPackage`). Euklid Editor.

use crate::abel::Entity;
use crate::cucadiagram::CucaDiagram;
use crate::klimt::color::colors::ColorType;
use crate::klimt::creole::display::Display;
use crate::klimt::drawing::ugraphic::UGraphic;
use crate::klimt::fashion::Fashion;
use crate::klimt::font::{Dimension, StringBounder};
use crate::klimt::geom::HorizontalAlignment;
use crate::klimt::shape::{EmptyBlock, TextBlock};
use crate::skin::SkinParam;
use crate::style::{queries, PName, SName};
use std::any::Any;
use std::rc::Rc;

use super::image::IEntityImage;
use super::types::ShapeType;

const MARGIN: f64 = 10.0;

pub struct EntityImageEmptyPackage {
    entity: Entity,
    desc: Rc<dyn TextBlock>,
    stereo: Rc<dyn TextBlock>,
    fashion: Fashion,
    symbol: Rc<dyn crate::decoration::usymbol::USymbol>,
    alignment: HorizontalAlignment,
    hidden: bool,
}

impl EntityImageEmptyPackage {
    pub fn new(entity: &Entity, cuca: &CucaDiagram, skin: &SkinParam) -> Self {
        let colors = entity.colors();
        let query = queries::PACKAGE_TITLE
            .clone()
            .add(skin.diagram_style_name())
            .with_stereotype_obj(entity.stereotype().as_ref());
        let style = skin.style_builder().merged_style(&query).expect("package style").override_colors(&colors);
        let alignment = style.horizontal_alignment();
        let desc = entity.display().create_simple_block(&style.font_configuration(Some(&colors)), alignment, &skin.skin_simple());
        let stereo = match (entity.stereotype(), cuca.visible_stereotype_labels(entity)) {
            (Some(st), Some(visible)) => {
                let q = queries::PACKAGE_TITLE.clone().add(SName::Stereotype).for_stereotype_itself(Some(&st));
                let s = skin.style_builder().merged_style(&q).expect("stereotype style");
                Display::create(&visible).create_simple_block(&s.font_configuration(None).unbold().italic(), alignment, &skin.skin_simple())
            }
            _ => Rc::new(EmptyBlock { width: 0.0, height: 0.0 }),
        };
        let back = colors
            .color(ColorType::Back)
            .cloned()
            .unwrap_or_else(|| style.value(PName::BackGroundColor).as_color());
        let fashion = Fashion::new(Some(back), Some(style.value(PName::LineColor).as_color()))
            .with_delta_shadow(style.shadowing())
            .with_stroke(colors.specific_line_stroke().unwrap_or_else(|| style.stroke()))
            .with_corner(style.value(PName::RoundCorner).as_double(), style.value(PName::DiagonalCorner).as_double());
        let symbol = skin.package_style().to_usymbol().unwrap_or_else(crate::decoration::usymbol::usymbols::package);
        Self { entity: entity.clone(), desc, stereo, fashion, symbol, alignment, hidden: cuca.is_entity_hidden(entity) }
    }
}

impl TextBlock for EntityImageEmptyPackage {
    fn calculate_dimension(&self, sb: &dyn StringBounder) -> Dimension {
        let desc = self.desc.calculate_dimension(sb);
        let both = desc.merge_tb(self.stereo.calculate_dimension(sb));
        Dimension::new(both.width + 2.0 * MARGIN, both.height.max(2.0 * desc.height) + 2.0 * MARGIN)
    }

    fn draw(&self, ug: &UGraphic) {
        let dim = self.calculate_dimension(ug.string_bounder());
        ug.start_group(&[
            ("class", "entity".to_string()),
            ("data-qualified-name", crate::skin::rose::line::fix_group_value(&self.entity.qualified_name())),
            ("id", self.entity.uid()),
        ]);
        self.symbol
            .as_big(
                self.desc.clone(),
                self.alignment,
                self.stereo.clone(),
                dim.width,
                dim.height,
                self.fashion.clone(),
                HorizontalAlignment::Center,
            )
            .draw(ug);
        ug.close_group();
    }
}

impl IEntityImage for EntityImageEmptyPackage {
    fn shape_type(&self) -> ShapeType {
        ShapeType::Rectangle
    }

    fn is_hidden(&self) -> bool {
        self.hidden
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}
