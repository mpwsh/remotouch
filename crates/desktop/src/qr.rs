//! The pairing link as a QR code image: dark modules on white, with the
//! four-module quiet zone scanners expect.

use qrcode::{Color, EcLevel, QrCode};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

/// Modules of white around the code.
const QUIET: usize = 4;
/// Pixels per module; the window draws it pixelated at its own size.
const SCALE: usize = 8;

/// `text` as a QR code image; an empty image if it cannot be encoded
/// (a link far longer than any pairing link).
pub fn image(text: &str) -> Image {
    let Ok(code) = QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M) else {
        log::error!("the pairing link does not fit a QR code");
        return Image::default();
    };
    let modules = code.width();
    let side = (modules + 2 * QUIET) * SCALE;
    let side_u32 = u32::try_from(side).unwrap_or(u32::MAX);
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(side_u32, side_u32);
    let white = Rgba8Pixel::new(255, 255, 255, 255);
    let dark = Rgba8Pixel::new(13, 15, 19, 255);
    let colors = code.to_colors();
    for (i, pixel) in buffer.make_mut_slice().iter_mut().enumerate() {
        let (px, py) = (i % side, i / side);
        let (mx, my) = (px / SCALE, py / SCALE);
        let on = mx >= QUIET
            && my >= QUIET
            && mx < QUIET + modules
            && my < QUIET + modules
            && colors[(my - QUIET) * modules + (mx - QUIET)] == Color::Dark;
        *pixel = if on { dark } else { white };
    }
    Image::from_rgba8(buffer)
}
