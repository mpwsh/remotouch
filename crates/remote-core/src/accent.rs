//! The accent colour (SPEC.md D47): one colour the person picks, and the
//! family of shades the interface needs from it — the title bar, the
//! lit buttons, pressed states, and a lighter tint for text on black.
//!
//! Any colour works: the family is darkened until white reads on it
//! (WCAG 4.5:1) and its text tint lightened until it reads on black
//! (7:1). So a pale yellow comes back as a deep olive, and the person
//! sees that in the preview before saving.
//!
//! Pure: no UI types; the host turns [`Rgb`] into its own colours.

/// A colour, 8 bits a channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Rgb(pub u8, pub u8, pub u8);

/// The colours to choose from; the first is the default.
pub const PRESETS: [Rgb; 6] = [
    Rgb(0x52, 0x2B, 0xAC), // violet
    Rgb(0x0D, 0x67, 0xB3), // the N9's blue, darker
    Rgb(0x00, 0x6E, 0x78), // teal
    Rgb(0x30, 0x72, 0x18), // green
    Rgb(0xA3, 0x4B, 0x0E), // orange
    Rgb(0x90, 0x11, 0x5C), // magenta
];

/// Lightness of a colour made from a hue and a saturation, before the
/// family darkens it for contrast: on the dark side, as asked for.
const PICKED_LIGHTNESS: f32 = 0.42;

/// What the interface needs from one colour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Family {
    /// The colour itself, dark enough for white text.
    pub highlight: Rgb,
    /// Pressed.
    pub pressed: Rgb,
    /// As text or a thin line on black.
    pub text: Rgb,
    /// A lit button's face, top.
    pub face_top: Rgb,
    /// A lit button's face, bottom.
    pub face_bottom: Rgb,
    /// A pressed button's face, top (its bottom is `pressed`).
    pub pressed_top: Rgb,
    /// The title bar's top (its bottom is `highlight`).
    pub header_top: Rgb,
}

impl Family {
    /// The family of `base`.
    #[must_use]
    pub fn of(base: Rgb) -> Self {
        let mut c = Hsl::from(base);
        // White on the highlight: at least 4.5:1.
        for _ in 0..200 {
            if contrast(WHITE, c.rgb()) >= 4.5 {
                break;
            }
            c.l *= 0.97;
        }
        let mut text = c;
        // The tint on black: at least 7:1.
        for _ in 0..200 {
            if contrast(text.rgb(), BLACK) >= 7.0 || text.l >= 0.95 {
                break;
            }
            text.l = (text.l * 1.04).min(0.95);
        }
        Self {
            highlight: c.rgb(),
            pressed: c.lightness(0.62).rgb(),
            text: text.rgb(),
            face_top: c.lightness(1.18).rgb(),
            face_bottom: c.lightness(0.88).rgb(),
            pressed_top: c.lightness(0.5).rgb(),
            header_top: c.lightness(1.1).rgb(),
        }
    }
}

/// A colour from a hue (degrees) and a saturation (0–1), as the colour
/// picker makes them.
#[must_use]
pub fn from_hue(hue: f32, saturation: f32) -> Rgb {
    Hsl {
        h: hue.rem_euclid(360.0) / 360.0,
        s: saturation.clamp(0.0, 1.0),
        l: PICKED_LIGHTNESS,
    }
    .rgb()
}

/// A colour's hue (degrees) and saturation (0–1), to start the picker
/// where the colour is.
#[must_use]
pub fn hue_saturation(rgb: Rgb) -> (f32, f32) {
    let hsl = Hsl::from(rgb);
    (hsl.h * 360.0, hsl.s)
}

const WHITE: Rgb = Rgb(255, 255, 255);
const BLACK: Rgb = Rgb(0, 0, 0);

/// WCAG contrast ratio between two colours.
#[must_use]
pub fn contrast(a: Rgb, b: Rgb) -> f32 {
    let (la, lb) = (luminance(a), luminance(b));
    (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
}

fn luminance(c: Rgb) -> f32 {
    let lin = |v: u8| {
        let v = f32::from(v) / 255.0;
        if v <= 0.039_28 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.0) + 0.7152 * lin(c.1) + 0.0722 * lin(c.2)
}

/// Hue, saturation, lightness, each 0–1 (Python's `colorsys` HLS).
#[derive(Debug, Clone, Copy)]
struct Hsl {
    h: f32,
    s: f32,
    l: f32,
}

impl Hsl {
    /// The same hue and saturation, lightness scaled by `factor`.
    fn lightness(self, factor: f32) -> Self {
        Self {
            l: (self.l * factor).clamp(0.0, 1.0),
            ..self
        }
    }

    fn rgb(self) -> Rgb {
        let Self { h, s, l } = self;
        let (r, g, b) = if s == 0.0 {
            (l, l, l)
        } else {
            let m2 = if l <= 0.5 {
                l * (1.0 + s)
            } else {
                l + s - l * s
            };
            let m1 = 2.0 * l - m2;
            let v = |hue: f32| {
                let hue = hue.rem_euclid(1.0);
                if hue < 1.0 / 6.0 {
                    m1 + (m2 - m1) * hue * 6.0
                } else if hue < 0.5 {
                    m2
                } else if hue < 2.0 / 3.0 {
                    m1 + (m2 - m1) * (2.0 / 3.0 - hue) * 6.0
                } else {
                    m1
                }
            };
            (v(h + 1.0 / 3.0), v(h), v(h - 1.0 / 3.0))
        };
        Rgb(byte(r), byte(g), byte(b))
    }
}

impl From<Rgb> for Hsl {
    #[expect(
        clippy::many_single_char_names,
        reason = "the colour formula's own names"
    )]
    fn from(c: Rgb) -> Self {
        let (r, g, b) = (
            f32::from(c.0) / 255.0,
            f32::from(c.1) / 255.0,
            f32::from(c.2) / 255.0,
        );
        let max = r.max(g).max(b);
        let min = r.min(g).min(b);
        let l = f32::midpoint(max, min);
        if (max - min).abs() < f32::EPSILON {
            return Self { h: 0.0, s: 0.0, l };
        }
        let d = max - min;
        let s = if l <= 0.5 {
            d / (max + min)
        } else {
            d / (2.0 - max - min)
        };
        let rc = (max - r) / d;
        let gc = (max - g) / d;
        let bc = (max - b) / d;
        let h = if (r - max).abs() < f32::EPSILON {
            bc - gc
        } else if (g - max).abs() < f32::EPSILON {
            2.0 + rc - bc
        } else {
            4.0 + gc - rc
        };
        Self {
            h: (h / 6.0).rem_euclid(1.0),
            s,
            l,
        }
    }
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "clamped to 0–255 first"
)]
fn byte(v: f32) -> u8 {
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_preset_reads_white_on_it_and_tints_on_black() {
        for preset in PRESETS {
            let family = Family::of(preset);
            assert!(
                contrast(WHITE, family.highlight) >= 4.5,
                "{preset:?}: {family:?}"
            );
            assert!(
                contrast(family.text, BLACK) >= 7.0,
                "{preset:?}: {family:?}"
            );
        }
    }

    #[test]
    fn a_preset_dark_enough_already_stays_as_it_is() {
        assert_eq!(Family::of(PRESETS[0]).highlight, PRESETS[0]);
    }

    #[test]
    fn a_pale_colour_comes_back_dark_enough_for_white_text() {
        let family = Family::of(Rgb(0xFF, 0xF1, 0x76));
        assert!(contrast(WHITE, family.highlight) >= 4.5, "{family:?}");
    }

    #[test]
    fn a_picked_hue_round_trips() {
        let (hue, saturation) = hue_saturation(from_hue(200.0, 0.8));
        assert!((hue - 200.0).abs() < 1.5, "hue {hue}");
        assert!((saturation - 0.8).abs() < 0.02, "saturation {saturation}");
    }

    #[test]
    fn grey_has_no_hue_and_still_gets_a_family() {
        let family = Family::of(from_hue(0.0, 0.0));
        assert!(contrast(WHITE, family.highlight) >= 4.5, "{family:?}");
    }
}
