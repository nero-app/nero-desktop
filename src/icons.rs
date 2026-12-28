// Generated automatically by iced_lucide at build time.
// Do not edit manually.
// c46733a8d74b95f8076e160a4ead7e45ff7330b2b7ffbe8ee0415bb2eb23be6b
use iced::Font;
use iced::widget::{Text, text};

pub const FONT: &[u8] = include_bytes!("../fonts/lucide.ttf");

/// All icons as `(name, codepoint_str)` pairs.
/// Use this to populate an icon-picker widget.
#[allow(dead_code)]
pub const ALL_ICONS: &[(&str, &str)] = &[
    ("blocks", "\u{E4FA}"),
    ("bookmark", "\u{E060}"),
    ("bookmark_check", "\u{E51F}"),
    ("image_off", "\u{E1C0}"),
    ("play", "\u{E13C}"),
    ("search", "\u{E151}"),
    ("share", "\u{E156}"),
    ("star", "\u{E176}"),
    ("star_half", "\u{E20B}"),
    ("thumbs_up", "\u{E18A}"),
    ("triangle_down", "\u{E06D}"),
    ("x", "\u{E1B2}"),
];

pub fn blocks<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E4FA}")
}

pub fn bookmark<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E060}")
}

pub fn bookmark_check<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E51F}")
}

pub fn image_off<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E1C0}")
}

pub fn play<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E13C}")
}

pub fn search<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E151}")
}

pub fn share<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E156}")
}

pub fn star<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E176}")
}

pub fn star_half<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E20B}")
}

pub fn thumbs_up<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E18A}")
}

pub fn triangle_down<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E06D}")
}

pub fn x<'a, Theme, Renderer>() -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    icon("\u{E1B2}")
}

/// Render any Lucide icon by its codepoint string.
/// Use this together with [`ALL_ICONS`] to display icons dynamically:
/// ```ignore
/// for (name, cp) in ALL_ICONS {
///     button(render(cp)).on_press(Msg::Pick(name.to_string()))
///
/// ```
pub fn render<'a, Theme, Renderer>(codepoint: &'a str) -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    text(codepoint).font(Font::new("lucide")).line_height(1.0)
}

fn icon<'a, Theme, Renderer>(codepoint: &'a str) -> Text<'a, Theme, Renderer>
where
    Theme: iced::widget::text::Catalog + 'a,
    Renderer: iced::advanced::text::Renderer<Font = Font>,
{
    render(codepoint)
}
