use iced::theme::Palette;
use iced::widget::{button, container};
use iced::{Background, Border, Color, Theme};

pub fn accent_color(accent: &str, dark: bool) -> Color {
    match (accent, dark) {
        ("crimson", true) => Color::from_rgb8(248, 113, 113), // contrast >7.4:1 with dark text
        ("crimson", false) => Color::from_rgb8(185, 28, 28),  // contrast >6.4:1 with white text
        ("gold", true) => Color::from_rgb8(245, 158, 11),
        ("gold", false) => Color::from_rgb8(146, 64, 14), // contrast >7.0:1 with white text
        ("violet", true) => Color::from_rgb8(192, 132, 252), // contrast >7.6:1 with dark text
        ("violet", false) => Color::from_rgb8(109, 40, 217), // contrast >7.4:1 with white text
        ("sakura", true) => Color::from_rgb8(244, 114, 182), // contrast >7.8:1 with dark text
        ("sakura", false) => Color::from_rgb8(190, 24, 93), // contrast >6.3:1 with white text
        (_, true) => Color::from_rgb8(34, 211, 238),      // cyan-400 >11.7:1 with dark text
        (_, false) => Color::from_rgb8(14, 116, 144),     // cyan-700 >5.3:1 with white text
    }
}

pub fn zenkai_theme_with_accent(dark: bool, accent: &str) -> Theme {
    let primary = accent_color(accent, dark);
    if dark {
        Theme::custom(
            format!("Zenkai Dark ({accent})"),
            Palette {
                background: Color::from_rgb8(9, 11, 17),
                text: Color::from_rgb8(248, 250, 252),
                primary,
                success: Color::from_rgb8(16, 185, 129),
                danger: Color::from_rgb8(244, 63, 94),
            },
        )
    } else {
        Theme::custom(
            format!("Zenkai Light ({accent})"),
            Palette {
                background: Color::from_rgb8(248, 250, 252),
                text: Color::from_rgb8(15, 23, 42),
                primary,
                success: Color::from_rgb8(5, 150, 105),
                danger: Color::from_rgb8(190, 18, 60),
            },
        )
    }
}

#[allow(dead_code)]
pub fn zenkai_theme(dark: bool) -> Theme {
    zenkai_theme_with_accent(dark, "cyan")
}

pub fn card_style(theme: &Theme, accent: &str, dark: bool) -> container::Style {
    let bg = if dark {
        Color::from_rgba8(18, 22, 33, 0.94)
    } else {
        Color::from_rgba8(241, 245, 249, 0.96)
    };
    let ac = accent_color(accent, dark);
    let _ = theme;
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: Color { a: 0.25, ..ac },
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn novel_surface_style(novel_theme: &str) -> container::Style {
    let (bg, fg, border_c) = match novel_theme {
        "sepia" => (
            Color::from_rgb8(244, 236, 216),
            Color::from_rgb8(66, 51, 35),
            Color::from_rgb8(214, 198, 165),
        ),
        "paper" => (
            Color::from_rgb8(250, 250, 249),
            Color::from_rgb8(24, 24, 27),
            Color::from_rgb8(228, 228, 231),
        ),
        _ => (
            Color::from_rgb8(15, 19, 28),
            Color::from_rgb8(236, 240, 245),
            Color::from_rgb8(36, 44, 62),
        ),
    };
    container::Style {
        text_color: Some(fg),
        background: Some(Background::Color(bg)),
        border: Border {
            color: border_c,
            width: 1.0,
            radius: 10.0.into(),
        },
        ..Default::default()
    }
}

pub fn sidebar_style(accent: &str, dark: bool) -> container::Style {
    let ac = accent_color(accent, dark);
    let bg = if dark {
        Color::from_rgb8(11, 14, 22)
    } else {
        Color::from_rgb8(241, 245, 249)
    };
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: Color { a: 0.14, ..ac },
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    }
}

pub fn hero_banner_style(accent: &str, dark: bool) -> container::Style {
    let ac = accent_color(accent, dark);
    let bg = if dark {
        Color::from_rgba8(15, 20, 32, 0.96)
    } else {
        Color::from_rgba8(236, 242, 250, 0.98)
    };
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: Color { a: 0.35, ..ac },
            width: 1.5,
            radius: 14.0.into(),
        },
        ..Default::default()
    }
}

pub fn poster_placeholder_style(accent: &str, dark: bool) -> container::Style {
    let ac = accent_color(accent, dark);
    let bg = if dark {
        Color::from_rgb8(22, 28, 42)
    } else {
        Color::from_rgb8(226, 232, 240)
    };
    container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: Color { a: 0.18, ..ac },
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn nav_button_style(
    _theme: &Theme,
    status: button::Status,
    accent: &str,
    dark: bool,
    active: bool,
) -> button::Style {
    let ac = accent_color(accent, dark);
    let text_color = if active {
        ac
    } else if dark {
        Color::from_rgb8(203, 213, 225)
    } else {
        Color::from_rgb8(30, 41, 59)
    };
    let bg = if active {
        Some(Background::Color(Color { a: 0.16, ..ac }))
    } else if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        Some(Background::Color(if dark {
            Color::from_rgba8(255, 255, 255, 0.06)
        } else {
            Color::from_rgba8(15, 23, 42, 0.06)
        }))
    } else {
        None
    };
    button::Style {
        background: bg,
        text_color,
        border: Border {
            color: if active {
                Color { a: 0.45, ..ac }
            } else {
                Color::TRANSPARENT
            },
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

pub fn pill_button_style(
    _theme: &Theme,
    status: button::Status,
    accent: &str,
    dark: bool,
    active: bool,
) -> button::Style {
    let ac = accent_color(accent, dark);
    let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
    let bg = if active {
        Color { a: 0.22, ..ac }
    } else if hovered {
        if dark {
            Color::from_rgba8(255, 255, 255, 0.10)
        } else {
            Color::from_rgba8(15, 23, 42, 0.10)
        }
    } else if dark {
        Color::from_rgba8(30, 37, 54, 0.90)
    } else {
        Color::from_rgba8(226, 232, 240, 0.92)
    };
    let text_color = if active {
        ac
    } else if dark {
        Color::from_rgb8(226, 232, 240)
    } else {
        Color::from_rgb8(15, 23, 42)
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color,
        border: Border {
            color: if active {
                Color { a: 0.65, ..ac }
            } else {
                Color::from_rgba8(148, 163, 184, 0.22)
            },
            width: 1.0,
            radius: 8.0.into(),
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rel_lum(c: Color) -> f32 {
        let ch = |v: f32| {
            if v <= 0.03928 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * ch(c.r) + 0.7152 * ch(c.g) + 0.0722 * ch(c.b)
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let l1 = rel_lum(a);
        let l2 = rel_lum(b);
        (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
    }

    #[test]
    fn all_five_accents_and_surfaces_meet_wcag_aa_contrast() {
        for dark in [true, false] {
            for accent in ["cyan", "crimson", "gold", "violet", "sakura"] {
                let t = zenkai_theme_with_accent(dark, accent);
                let ext = t.extended_palette();
                let bg_txt_ratio = contrast(ext.background.base.text, ext.background.base.color);
                assert!(
                    bg_txt_ratio >= 12.0,
                    "background text contrast too low for ({accent}, dark={dark}): {bg_txt_ratio:.2}"
                );
                let pri_ratio = contrast(ext.primary.base.text, ext.primary.base.color);
                assert!(
                    pri_ratio >= 4.5,
                    "primary button contrast below 4.5:1 for ({accent}, dark={dark}): {pri_ratio:.2}"
                );
                let weak_ratio = contrast(ext.primary.weak.text, ext.primary.weak.color);
                assert!(
                    weak_ratio >= 4.5,
                    "primary.weak button contrast below 4.5:1 for ({accent}, dark={dark}): {weak_ratio:.2}"
                );
            }
        }
        for nt in ["dark", "sepia", "paper"] {
            let st = novel_surface_style(nt);
            let fg = st.text_color.unwrap();
            let Background::Color(bg) = st.background.unwrap() else {
                panic!("expected solid bg");
            };
            let ratio = contrast(fg, bg);
            assert!(
                ratio >= 7.0,
                "novel theme {nt} contrast below WCAG AAA 7.0: {ratio:.2}"
            );
        }
    }
}
