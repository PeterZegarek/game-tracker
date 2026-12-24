//! The ten swords that can stand in for scores, 1 to 10. Each has a small
//! picture for anything up to 64 pixels, and a big one for the rest.

pub const NAMES: [&str; 10] = [
    "Stick",
    "Spoon",
    "Butter knife",
    "Rusty sword",
    "Shortsword",
    "Longsword",
    "Katana",
    "Greatsword",
    "Frostbrand",
    "Excalibur",
];

macro_rules! pictures {
    ($end:literal: $($n:literal)*) => {
        [$(include_bytes!(concat!("../assets/swords/", $n, $end)).as_slice()),*]
    };
}

/// 128 pixel PNGs.
const SMALL: [&[u8]; 10] = pictures!("-small.png": 1 2 3 4 5 6 7 8 9 10);
/// 320 pixel PNGs.
const BIG: [&[u8]; 10] = pictures!(".png": 1 2 3 4 5 6 7 8 9 10);

/// Name of the app's own route for the pictures, served in the UI.
pub const ROUTE: &str = "gtsword";

fn index(score: i64) -> usize {
    score.clamp(1, 10) as usize - 1
}

pub fn name(score: i64) -> &'static str {
    NAMES[index(score)]
}

/// The big picture, a 320 pixel PNG.
pub fn big(score: i64) -> &'static [u8] {
    BIG[index(score)]
}

/// What an `<img src>` should point at.
pub fn src(score: i64, big: bool) -> String {
    format!("/{ROUTE}/{}/{score}", if big { "big" } else { "small" })
}

/// The picture behind a `src` path.
pub fn picture(path: &str) -> Option<&'static [u8]> {
    let (size, score) = path.trim_start_matches('/').strip_prefix(ROUTE)?.trim_start_matches('/').split_once('/')?;
    let i = score.parse::<usize>().ok()?.checked_sub(1)?;
    match size {
        "small" => SMALL.get(i).copied(),
        "big" => BIG.get(i).copied(),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_score_has_both_pictures() {
        for score in 1..=10 {
            for (is_big, side) in [(false, 128), (true, 320)] {
                let img = image::load_from_memory(picture(&src(score, is_big)).unwrap()).unwrap();
                assert_eq!((img.width(), img.height()), (side, side));
            }
            assert_eq!(picture(&src(score, true)), Some(big(score)));
        }
        assert_eq!(picture("/gtsword/small/0"), None);
        assert_eq!(picture("/gtsword/big/11"), None);
        assert_eq!(picture("/gtsword/../7"), None);
    }
}
