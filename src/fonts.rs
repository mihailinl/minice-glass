//! The type of both apps (handoff §2): Geist for text, JetBrains Mono for paths, PIDs and file previews. Both are
//! bundled (SIL OFL 1.1, `assets/fonts/`) so a desktop without them still looks right; load them with
//! [`load`] (iced `application(..).font(..)` for each of [`BYTES`]).
use iced::font::{Family, Weight};
use iced::Font;

pub const GEIST: &[u8] = include_bytes!("../assets/fonts/Geist.ttf");
pub const JETBRAINS_MONO: &[u8] = include_bytes!("../assets/fonts/JetBrainsMono-Regular.ttf");
pub const BYTES: [&[u8]; 2] = [GEIST, JETBRAINS_MONO];

pub const SANS: Font = Font { family: Family::Name("Geist"), weight: Weight::Normal, ..Font::DEFAULT };
pub const MEDIUM: Font = Font { weight: Weight::Medium, ..SANS };
pub const SEMIBOLD: Font = Font { weight: Weight::Semibold, ..SANS };
pub const MONO: Font = Font { family: Family::Name("JetBrains Mono"), weight: Weight::Normal, ..Font::DEFAULT };

/// Load the bundled fonts into an iced application.
pub fn load<P: iced::Program>(app: iced::Application<P>) -> iced::Application<P> {
    BYTES.iter().fold(app, |a, b| a.font(*b))
}
