use bevy::prelude::*;

/// Replace this resource before startup or change it at runtime. Font sources
/// accept asset handles, named families and Bevy's default font.
#[derive(Resource, Clone, Debug)]
pub struct ReaderTheme {
    pub body_font: FontSource,
    pub heading_font: FontSource,
    pub code_font: FontSource,
    pub control_font: FontSource,
    pub body_size: f32,
    pub heading_sizes: [f32; 6],
    pub control_size: f32,
    pub line_height: f32,
    pub block_gap: f32,
    pub article_width: f32,
    pub article_padding: f32,
    pub index_width: f32,
    pub background: Color,
    pub panel: Color,
    pub inset: Color,
    pub rule: Color,
    pub text: Color,
    pub secondary: Color,
    pub heading: Color,
    pub link: Color,
    pub accent: Color,
    pub error: Color,
    pub z_index: i32,
}

impl Default for ReaderTheme {
    fn default() -> Self {
        Self {
            body_font: default(),
            heading_font: default(),
            code_font: default(),
            control_font: default(),
            body_size: 18.,
            heading_sizes: [34., 27., 23., 20., 18., 16.],
            control_size: 15.,
            line_height: 1.45,
            block_gap: 14.,
            article_width: 860.,
            article_padding: 32.,
            index_width: 272.,
            background: Color::srgb(0.083, 0.091, 0.111),
            panel: Color::srgb(0.115, 0.127, 0.15),
            inset: Color::srgb(0.155, 0.17, 0.20),
            rule: Color::srgb(0.255, 0.276, 0.305),
            text: Color::srgb(0.88, 0.873, 0.83),
            secondary: Color::srgb(0.676, 0.702, 0.72),
            heading: Color::srgb(1., 0.93, 0.79),
            link: Color::srgb(0.60, 0.835, 0.89),
            accent: Color::srgb(0.97, 0.736, 0.44),
            error: Color::srgb(1., 0.62, 0.52),
            z_index: 20,
        }
    }
}

impl ReaderTheme {
    pub(crate) fn control(&self) -> TextFont {
        TextFont {
            font: self.control_font.clone(),
            font_size: FontSize::Px(self.control_size),
            ..default()
        }
    }

    pub(crate) fn heading(&self, level: u8) -> TextFont {
        TextFont {
            font: self.heading_font.clone(),
            font_size: FontSize::Px(self.heading_sizes[usize::from(level.clamp(1, 6) - 1)]),
            weight: FontWeight::BOLD,
            ..default()
        }
    }

    pub(crate) fn body(&self) -> TextFont {
        TextFont {
            font: self.body_font.clone(),
            font_size: FontSize::Px(self.body_size),
            ..default()
        }
    }

    pub(crate) fn code(&self) -> TextFont {
        TextFont {
            font: self.code_font.clone(),
            font_size: FontSize::Px(self.body_size * 0.93),
            ..default()
        }
    }
}
