//! Decides how games stand on a shelf. Boxes face out while they fit. When a
//! row is full the lowest ranked turn spine out, but the top three never do.
//! When that isn't enough the shelf gets another row, and the best games face
//! out again. Nothing shrinks because of how many games there are.

/// One game's place on a shelf.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Index into the list given to `pack`.
    pub index: usize,
    pub front: bool,
    /// Turned boxes near the right edge swing their cover out to the left.
    pub flip: bool,
}

/// What `pack` needs to know about a game.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Item {
    /// Hours printed on the spine: `None` when there are none or they're switched off.
    pub hours: Option<f64>,
    /// Always face out, for the game being placed while finishing it.
    pub keep_front: bool,
}

/// Gap after a turned box, in pixels.
pub const SIDE_GAP: f64 = 5.0;

pub fn cover_width(height: f64) -> f64 {
    (height * 0.75).round()
}

/// Spine beside a cover that faces out: thicker for longer games.
pub fn spine_width(hours: Option<f64>) -> f64 {
    hours.map_or(13.0, |h| (20.0 + h.min(120.0) * 0.32).round())
}

/// Whole box when turned spine out. Wide enough to read its name.
pub fn side_width(hours: Option<f64>) -> f64 {
    hours.map_or(34.0, |h| (36.0 + h.min(120.0) * 0.22).round())
}

/// `width` is the case's inner width plus one `gap`, because every box
/// carries its gap on the right.
pub fn pack(items: &[Item], height: f64, width: f64, gap: f64) -> Vec<Vec<Spot>> {
    let cover = cover_width(height);
    let front: Vec<f64> = items.iter().map(|g| spine_width(g.hours) + cover + gap).collect();
    let side: Vec<f64> = items.iter().map(|g| side_width(g.hours) + SIDE_GAP).collect();
    // Lays the games out with the first `k` facing out.
    let lay = |k: usize| {
        let mut rows: Vec<Vec<Spot>> = vec![Vec::new()];
        let mut x = 0.0;
        for (index, item) in items.iter().enumerate() {
            let is_front = index < k || item.keep_front;
            let w = if is_front { front[index] } else { side[index] };
            if x + w > width && x > 0.0 {
                rows.push(Vec::new());
                x = 0.0;
            }
            rows.last_mut().unwrap().push(Spot { index, front: is_front, flip: x + w + cover > width });
            x += w;
        }
        rows
    };
    let fewest = lay(items.len().min(3)).len();
    (0..=items.len()).rev().map(lay).find(|rows| rows.len() <= fewest).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn games(n: usize) -> Vec<Item> {
        vec![Item { hours: Some(20.0), keep_front: false }; n]
    }

    fn shape(rows: &[Vec<Spot>]) -> Vec<(usize, usize)> {
        rows.iter().map(|r| (r.iter().filter(|s| s.front).count(), r.iter().filter(|s| !s.front).count())).collect()
    }

    #[test]
    fn faces_out_then_turns_then_adds_a_row() {
        let at = |n| shape(&pack(&games(n), 200.0, 1300.0, 16.0));
        assert_eq!(at(0), [(0, 0)]);
        assert_eq!(at(6), [(6, 0)]);
        assert_eq!(at(7), [(6, 1)]);
        assert_eq!(at(19), [(3, 16)]);
        // One more opens a second row, and the best games face out again.
        let two = at(20);
        assert_eq!(two.len(), 2);
        assert!(two[0].0 + two[1].0 > 3);
    }

    #[test]
    fn order_is_kept_and_nothing_is_dropped() {
        for n in 0..80 {
            let rows = pack(&games(n), 200.0, 1300.0, 16.0);
            let order: Vec<usize> = rows.concat().iter().map(|s| s.index).collect();
            assert_eq!(order, (0..n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn the_game_being_placed_always_faces_out() {
        let mut list = games(17);
        list[16].keep_front = true;
        assert!(pack(&list, 200.0, 1300.0, 16.0).concat()[16].front);
    }
}
