//! Picks a game's color from its cover art. The color paints the box's spine
//! and the light behind it.

use image::DynamicImage;
use image::imageops::FilterType;

/// For covers with no real color in them, and games without a cover.
pub const NEUTRAL: &str = "#8a8792";

const BINS: usize = 24;

/// Up to five colors from the cover, strongest first. The first is the one to
/// use; the rest are offered when someone wants a different one. Never empty.
pub fn candidates(cover: &DynamicImage) -> Vec<String> {
    let small = cover.resize_exact(60, 80, FilterType::Triangle).to_rgb8();
    // Per hue: total weight, and weighted sums of lightness, a and b.
    let mut bins = [[0f32; 4]; BINS];
    for p in small.pixels() {
        let (l, a, b) = to_oklab(p.0);
        let chroma = a.hypot(b);
        // Near-black, near-white and gray say nothing about the cover's color.
        if !(0.22..=0.95).contains(&l) || chroma < 0.045 {
            continue;
        }
        let hue = b.atan2(a).to_degrees().rem_euclid(360.0);
        let bin = &mut bins[(hue / 360.0 * BINS as f32) as usize % BINS];
        // Vivid pixels count for more, so a bold logo can beat a dull backdrop.
        let weight = chroma.powf(1.5);
        bin[0] += weight;
        bin[1] += weight * l;
        bin[2] += weight * a;
        bin[3] += weight * b;
    }
    // Neighboring hues belong together: score each bin with half its neighbors.
    let score = |i: usize| bins[i][0] + 0.5 * (bins[(i + 1) % BINS][0] + bins[(i + BINS - 1) % BINS][0]);
    let mut order: Vec<usize> = (0..BINS).filter(|i| bins[*i][0] > 0.0).collect();
    order.sort_by(|a, b| score(*b).total_cmp(&score(*a)));

    let enough = small.pixels().len() as f32 * 0.0006;
    let mut picked: Vec<usize> = Vec::new();
    for i in order {
        let apart = |j: &usize| (i.abs_diff(*j)).min(BINS - i.abs_diff(*j)) >= 3;
        if picked.len() < 5 && score(i) >= enough && picked.iter().all(apart) {
            picked.push(i);
        }
    }
    let mut colors: Vec<String> = picked
        .into_iter()
        .map(|i| {
            let [w, l, a, b] = bins[i];
            let (l, a, b) = (l / w, a / w, b / w);
            // Averaging dulls a color, so give some back. Keep it bright enough to
            // glow and calm enough to look at daily.
            let chroma = a.hypot(b);
            let k = (chroma * 1.25).clamp(0.07, 0.19) / chroma;
            to_hex(from_oklab(l.clamp(0.48, 0.80), a * k, b * k))
        })
        .collect();
    if colors.is_empty() {
        colors.push(NEUTRAL.to_string());
    }
    colors
}

/// Spine background and text color for a game color. Mid-tones are darkened
/// until white text reads at 4.5:1; light colors keep their tone and get dark text.
pub fn spine(color: &str) -> (String, &'static str) {
    let mut rgb = parse_hex(color);
    if luminance(rgb) > 0.30 {
        return (to_hex(rgb), "#1a1206");
    }
    while luminance(rgb) > 0.183 {
        rgb = rgb.map(|c| (c as f32 * 0.97) as u8);
    }
    (to_hex(rgb), "#ffffff")
}

fn luminance(rgb: [u8; 3]) -> f32 {
    let [r, g, b] = rgb.map(to_linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_oklab(rgb: [u8; 3]) -> (f32, f32, f32) {
    let [r, g, b] = rgb.map(to_linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    (
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    )
}

fn from_oklab(l: f32, a: f32, b: f32) -> [u8; 3] {
    let l_ = (l + 0.396_337_78 * a + 0.215_803_76 * b).powi(3);
    let m_ = (l - 0.105_561_346 * a - 0.063_854_17 * b).powi(3);
    let s_ = (l - 0.089_484_18 * a - 1.291_485_5 * b).powi(3);
    let to_srgb = |c: f32| {
        let c = c.clamp(0.0, 1.0);
        let c = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
        (c * 255.0).round() as u8
    };
    [
        to_srgb(4.076_741_7 * l_ - 3.307_711_6 * m_ + 0.230_969_94 * s_),
        to_srgb(-1.268_438 * l_ + 2.609_757_4 * m_ - 0.341_319_4 * s_),
        to_srgb(-0.004_196_086_3 * l_ - 0.703_418_6 * m_ + 1.707_614_7 * s_),
    ]
}

fn to_hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn parse_hex(color: &str) -> [u8; 3] {
    let v = u32::from_str_radix(color.trim_start_matches('#'), 16).unwrap_or(0x8a8792);
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgb, RgbImage};

    fn cover(paint: impl Fn(u32, u32) -> [u8; 3]) -> DynamicImage {
        DynamicImage::ImageRgb8(RgbImage::from_fn(60, 80, |x, y| Rgb(paint(x, y))))
    }

    #[test]
    fn black_white_and_gray_fall_back_to_neutral() {
        for c in [[0, 0, 0], [255, 255, 255], [120, 120, 124]] {
            assert_eq!(candidates(&cover(|_, _| c)), [NEUTRAL]);
        }
    }

    #[test]
    fn a_bold_color_beats_a_larger_dark_background() {
        let found = candidates(&cover(|x, _| if x < 12 { [220, 30, 40] } else { [12, 12, 16] }));
        let [r, g, b] = parse_hex(&found[0]);
        assert!(r > 150 && g < 90 && b < 90, "{found:?}");
    }

    #[test]
    fn offers_clearly_different_colors() {
        let found = candidates(&cover(|x, _| if x < 40 { [30, 90, 220] } else { [240, 200, 40] }));
        assert_eq!(found.len(), 2, "{found:?}");
    }

    #[test]
    fn spine_text_always_reads() {
        for r in (0..=255).step_by(51) {
            for g in (0..=255).step_by(51) {
                for b in (0..=255).step_by(51) {
                    let (bg, ink) = spine(&to_hex([r, g, b]));
                    let (x, y) = (luminance(parse_hex(&bg)), luminance(parse_hex(ink)));
                    let contrast = (x.max(y) + 0.05) / (x.min(y) + 0.05);
                    assert!(contrast >= 4.5, "{bg} {ink} {contrast}");
                }
            }
        }
    }
}
