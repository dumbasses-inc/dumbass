use ratatui::style::{Color, Modifier, Style};
use ratatui_textarea::TextArea;

pub const PAPER: Color = Color::Rgb(252, 252, 251);
pub const SURFACE: Color = Color::Rgb(244, 242, 237);
pub const INK: Color = Color::Rgb(31, 30, 28);
pub const MUTED: Color = Color::Rgb(95, 94, 90);
pub const RULE: Color = Color::Rgb(220, 218, 212);
pub const ACCENT: Color = Color::Rgb(239, 159, 39);
pub const SUCCESS: Color = Color::Rgb(70, 112, 91);
pub const ERROR: Color = Color::Rgb(166, 57, 57);

pub fn base() -> Style {
    Style::default().fg(INK).bg(PAPER)
}

pub fn selection() -> Style {
    Style::default()
        .fg(Color::Rgb(65, 36, 2))
        .bg(ACCENT)
        .add_modifier(Modifier::BOLD)
}

pub fn style_input(input: &mut TextArea<'_>) {
    input.set_style(base());
    input.set_placeholder_style(base().fg(MUTED));
    input.set_cursor_line_style(base());
    input.set_cursor_style(Style::default().fg(Color::Rgb(65, 36, 2)).bg(ACCENT));
    input.set_selection_style(selection());
}
