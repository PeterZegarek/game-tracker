//! "Which is better?": puts a shelf in order by asking about two games at a time.
//!
//! It goes down the shelf. Each game is first checked against the one above it,
//! so a shelf that's already right takes one pick fewer than it has games. Only a
//! game that wins is moved, halving the part above it each time. Every pick is
//! replayed from the start, which is also how Back works.

/// What was picked for a question: the game being placed, or the one it's held
/// against. A tie leaves things as they are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick {
    New,
    Other,
    Tie,
}

/// The next question: is `new` better than `other`?
#[derive(Debug, Clone, PartialEq)]
pub struct Question {
    pub new: i64,
    pub other: i64,
    /// The games in order so far, without `new`.
    pub placed: Vec<i64>,
}

/// Puts `new` in its place among `placed`, best first. With `check_last` it's
/// held against the last one first, and stays below it unless it wins.
fn insert(new: i64, placed: &mut Vec<i64>, check_last: bool, picks: &mut impl Iterator<Item = Pick>) -> Result<(), Question> {
    let (mut low, mut high) = (0, placed.len());
    let mut ask = |at: usize| picks.next().ok_or_else(|| Question { new, other: placed[at], placed: placed.clone() });
    if check_last && high > 0 {
        if ask(high - 1)? != Pick::New {
            placed.push(new);
            return Ok(());
        }
        high -= 1;
    }
    while low < high {
        let middle = (low + high) / 2;
        match ask(middle)? {
            Pick::New => high = middle,
            Pick::Other => low = middle + 1,
            Pick::Tie => {
                low = middle + 1;
                break;
            }
        }
    }
    placed.insert(low, new);
    Ok(())
}

/// Sorts `list`: the new order, or the next question.
pub fn sort(list: &[i64], picks: &[Pick]) -> Result<Vec<i64>, Question> {
    let mut picks = picks.iter().copied();
    let mut placed = Vec::new();
    for id in list {
        insert(*id, &mut placed, true, &mut picks)?;
    }
    Ok(placed)
}

/// Finds the place of a game that isn't on the shelf yet.
pub fn place(new: i64, list: &[i64], picks: &[Pick]) -> Result<usize, Question> {
    let mut placed = list.to_vec();
    insert(new, &mut placed, false, &mut picks.iter().copied())?;
    Ok(placed.iter().position(|id| *id == new).unwrap_or(list.len()))
}

/// The most picks `place` can take on a shelf of `n` games.
pub fn most_picks(n: usize) -> u32 {
    (n + 1).next_power_of_two().trailing_zeros()
}

/// The order when stopping partway: what was sorted, then the rest as it was.
pub fn stopped(list: &[i64], question: &Question) -> Vec<i64> {
    let rest = list.iter().filter(|id| !question.placed.contains(id));
    question.placed.iter().chain(rest).copied().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Answers every question, preferring the lower number.
    fn answer<T>(ask: impl Fn(&[Pick]) -> Result<T, Question>) -> (T, usize) {
        let mut picks = Vec::new();
        loop {
            match ask(&picks) {
                Ok(done) => return (done, picks.len()),
                Err(q) => picks.push(if q.new < q.other { Pick::New } else { Pick::Other }),
            }
        }
    }

    #[test]
    fn a_shelf_in_order_takes_one_pick_fewer_than_its_games() {
        assert_eq!(answer(|p| sort(&[1, 2, 3, 4, 5], p)), (vec![1, 2, 3, 4, 5], 4));
    }

    #[test]
    fn any_shelf_ends_up_in_order() {
        for list in [vec![7, 6, 5, 4, 3, 2, 1], vec![3, 1, 7, 2, 6, 4, 5], vec![2, 1], vec![4]] {
            let mut right = list.clone();
            right.sort_unstable();
            assert_eq!(answer(|p| sort(&list, p)).0, right);
        }
    }

    #[test]
    fn a_new_game_finds_its_place_within_the_promised_picks() {
        for n in 1..40_i64 {
            let list: Vec<i64> = (1..=n).map(|i| i * 2).collect();
            for new in (1..=n).map(|i| i * 2 - 1).chain([n * 2 + 1]) {
                let (at, picks) = answer(|p| place(new, &list, p));
                assert_eq!(at, list.iter().filter(|i| **i < new).count());
                assert!(picks <= most_picks(list.len()) as usize, "{picks} picks among {n}");
            }
        }
        assert_eq!((most_picks(6), most_picks(7), most_picks(8)), (3, 3, 4));
    }

    #[test]
    fn ties_change_nothing() {
        assert_eq!(sort(&[3, 1, 2], &[Pick::Tie, Pick::Tie]), Ok(vec![3, 1, 2]));
        // Too close to the middle one, so right after it.
        assert_eq!(place(9, &[1, 2, 3], &[Pick::Tie]), Ok(2));
    }

    #[test]
    fn stopping_keeps_what_was_sorted() {
        // 3 beats 5, then the next question is about 1.
        let question = sort(&[5, 3, 1, 4], &[Pick::New]).unwrap_err();
        assert_eq!((question.new, question.other), (1, 5));
        assert_eq!(stopped(&[5, 3, 1, 4], &question), [3, 5, 1, 4]);
    }
}
