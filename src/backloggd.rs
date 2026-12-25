//! Reads the games out of a Backloggd page the user copied in their browser.
//!
//! Backloggd has no export and asks programs to stay off its pages, so the app
//! never requests one. The copied HTML has each game's IGDB id and rating. It's
//! read here and dropped: never shown, saved or logged.

use std::collections::HashMap;

use crate::db::NewGame;
use crate::igdb::{self, Credentials, SearchResult};

pub const SITE: &str = "https://backloggd.com/";

/// A game on a copied page.
#[derive(Debug, Clone, PartialEq)]
pub struct Card {
    pub igdb_id: i64,
    pub title: String,
    /// 1 to 10, the way it's stored here too.
    pub rating: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Page {
    pub cards: Vec<Card>,
    /// How many games the whole list has, if the page says so.
    pub total: Option<usize>,
}

/// An opening tag, with what matters of it.
struct Tag<'a> {
    name: &'a str,
    attributes: Vec<(&'a str, String)>,
    /// The tag it's in.
    parent: Option<usize>,
    /// Where its content starts, and where it ends as a place in the text and
    /// in the list of tags.
    start: usize,
    end: usize,
    last: usize,
}

impl Tag<'_> {
    fn get(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| *n == name).map(|(_, value)| value.as_str())
    }

    fn has_class(&self, class: &str) -> bool {
        self.get("class").is_some_and(|c| c.split_ascii_whitespace().any(|c| c == class))
    }

    fn rating(&self) -> Option<Option<i64>> {
        self.get("data-rating").map(|r| r.trim().parse().ok().filter(|r| (1..=10).contains(r)))
    }
}

/// These have no end tag.
const EMPTY: [&str; 14] = ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr", "param"];

/// What browsers put on the clipboard is written by the browser itself, from
/// the page it already understood, so tags are quoted and closed properly.
/// Anything else must only not crash.
fn tags(html: &str) -> Vec<Tag<'_>> {
    let mut tags: Vec<Tag> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    let mut at = 0;
    while let Some(next) = html[at..].find('<') {
        at += next + 1;
        let rest = &html[at..];
        if let Some(comment) = rest.strip_prefix("!--") {
            at += 3 + comment.find("-->").map_or(comment.len(), |i| i + 3);
            continue;
        }
        let closing = rest.starts_with('/');
        let from = at + usize::from(closing);
        let name = &html[from..from + html[from..].find(|c: char| !c.is_ascii_alphanumeric()).unwrap_or(html.len() - from)];
        if name.is_empty() {
            continue;
        }
        let (attributes, end) = attributes(html, from + name.len());
        if closing {
            if let Some(i) = open.iter().rposition(|t| tags[*t].name.eq_ignore_ascii_case(name)) {
                let count = tags.len();
                for t in open.drain(i..) {
                    (tags[t].end, tags[t].last) = (at - 1, count);
                }
            }
        } else {
            let parent = open.last().copied();
            let empty = EMPTY.iter().any(|e| name.eq_ignore_ascii_case(e));
            if !empty {
                open.push(tags.len());
            }
            let last = if empty { tags.len() + 1 } else { usize::MAX };
            tags.push(Tag { name, attributes, parent, start: end, end: if empty { end } else { html.len() }, last });
        }
        at = end;
    }
    let count = tags.len();
    for tag in &mut tags {
        tag.last = tag.last.min(count);
    }
    tags
}

/// Reads up to the end of a tag, and returns where that is. Keeps only the
/// attributes that are used, because browsers add long styles to everything.
fn attributes(html: &str, mut at: usize) -> (Vec<(&str, String)>, usize) {
    const USED: [&str; 4] = ["game_id", "data-rating", "alt", "class"];
    let mut found = Vec::new();
    loop {
        at += html[at..].len() - html[at..].trim_start_matches(|c: char| c.is_whitespace() || c == '/').len();
        let rest = &html[at..];
        let Some(first) = rest.chars().next() else { return (found, html.len()) };
        if first == '>' {
            return (found, at + 1);
        }
        // At least one letter, so a stray sign can't stop it from moving on.
        let skip = first.len_utf8();
        let length = rest[skip..].find(|c: char| c.is_whitespace() || matches!(c, '=' | '>' | '/')).map_or(rest.len(), |i| i + skip);
        let name = &rest[..length];
        at += length;
        let after = html[at..].trim_start();
        let Some(value) = after.strip_prefix('=') else { continue };
        let value = value.trim_start();
        at = html.len() - value.len();
        let (text, used) = match value.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let inside = &value[1..];
                let end = inside.find(quote).unwrap_or(inside.len());
                (&inside[..end], (end + 2).min(value.len()))
            }
            _ => {
                let end = value.find(|c: char| c.is_whitespace() || c == '>').unwrap_or(value.len());
                (&value[..end], end)
            }
        };
        at += used;
        if USED.contains(&name) {
            found.push((name, plain(text)));
        }
    }
}

/// "Ratchet &amp; Clank" as it's read.
fn plain(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let end = rest.find(';').filter(|end| *end < 12);
        let sign = end.and_then(|end| match &rest[1..end] {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            code => {
                let code = code.strip_prefix('#')?;
                let number = match code.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16),
                    None => code.parse(),
                };
                char::from_u32(number.ok()?)
            }
        });
        match (sign, end) {
            (Some(sign), Some(end)) => {
                out.push(sign);
                rest = &rest[end + 1..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// The words between tags.
fn words(html: &str) -> String {
    let mut text = String::new();
    for (i, part) in html.split('<').enumerate() {
        text.push(' ');
        text.push_str(if i == 0 { part } else { part.split_once('>').map_or("", |(_, after)| after) });
    }
    plain(&text).split_whitespace().collect::<Vec<_>>().join(" ")
}

pub fn read(html: &str) -> Page {
    let tags = tags(html);
    let mut cards: Vec<Card> = Vec::new();
    for (i, tag) in tags.iter().enumerate() {
        let Some(igdb_id) = tag.get("game_id").and_then(|id| id.trim().parse().ok()).filter(|id| *id > 0) else { continue };
        let inside = &tags[i + 1..tag.last.max(i + 1)];
        let image = inside.iter().filter(|t| t.name.eq_ignore_ascii_case("img")).find_map(|t| t.get("alt").filter(|a| !a.trim().is_empty()));
        let title = match image {
            Some(alt) => alt.trim().to_string(),
            None => inside.iter().find(|t| t.has_class("game-text-centered")).map(|t| words(&html[t.start..t.end])).unwrap_or_default(),
        };
        if title.is_empty() {
            continue;
        }
        // On the card itself, or anywhere in the frame around it.
        let mut frame = Some(i);
        while let Some(f) = frame.filter(|f| !tags[*f].has_class("rating-hover")) {
            frame = tags[f].parent;
        }
        let frame = frame.unwrap_or(i);
        let around = || tags[frame + 1..tags[frame].last.max(frame + 1)].iter().find_map(Tag::rating);
        let rating = tag.rating().or_else(around).flatten();
        match cards.iter_mut().find(|c| c.igdb_id == igdb_id) {
            Some(card) => card.rating = card.rating.or(rating),
            None => cards.push(Card { igdb_id, title, rating }),
        }
    }
    let total = tags.iter().filter(|t| t.has_class("subtitle-text")).find_map(|t| total(&words(&html[t.start..t.end])));
    Page { cards, total }
}

/// "1,204 Games"
fn total(text: &str) -> Option<usize> {
    let (number, word) = text.split_once(' ')?;
    if !word.eq_ignore_ascii_case("games") && !word.eq_ignore_ascii_case("game") {
        return None;
    }
    number.replace(',', "").parse().ok()
}

/// Gets the games' names and covers from IGDB, in the same order. One it
/// doesn't know keeps the name it was copied with.
pub async fn look_up(creds: &Credentials, cards: &[Card]) -> Result<Vec<NewGame>, String> {
    let ids: Vec<i64> = cards.iter().map(|c| c.igdb_id).collect();
    let known: HashMap<i64, SearchResult> = igdb::games(creds, &ids).await?.into_iter().map(|g| (g.igdb_id, g)).collect();
    Ok(cards.iter().map(|card| to_game(card, known.get(&card.igdb_id))).collect())
}

fn to_game(card: &Card, known: Option<&SearchResult>) -> NewGame {
    match known.filter(|g| same_game(&g.title, &card.title)) {
        Some(g) => NewGame {
            igdb_id: Some(g.igdb_id),
            title: g.title.clone(),
            cover_url: g.cover_url.clone(),
            release_year: g.release_year,
            owned_on: Vec::new(),
            catalog_platforms: g.platforms.iter().map(|(id, _)| *id).collect(),
        },
        None => NewGame { title: card.title.clone(), ..Default::default() },
    }
}

/// Names can be written a little differently, but share a word. If they don't,
/// the id means another game in IGDB.
fn same_game(a: &str, b: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty() && !matches!(*w, "the" | "of" | "a")).map(str::to_string).collect()
    };
    let (a, b) = (words(a), words(b));
    a.is_empty() || b.is_empty() || a.iter().any(|w| b.contains(w))
}

/// Watches the clipboard for something new. Whatever was on it before is left
/// alone.
#[cfg(windows)]
pub struct Copies {
    /// Goes up with every copy, so the clipboard is only opened after one.
    seen: Option<std::num::NonZeroU32>,
}

#[cfg(windows)]
impl Copies {
    pub fn new() -> Copies {
        Copies { seen: clipboard_win::seq_num() }
    }

    /// The HTML of a new copy, or nothing in it if it had none. None when there
    /// is no new copy.
    pub fn newest(&mut self) -> Option<String> {
        let now = clipboard_win::seq_num();
        if now.is_none() || now == self.seen {
            return None;
        }
        // Another program can be using it. Then it's still new the next time.
        let _open = clipboard_win::Clipboard::new_attempts(5).ok()?;
        let mut bytes = Vec::new();
        if let Some(format) = clipboard_win::register_format("HTML Format") {
            // It starts with a few lines about itself, which have no tags.
            let _ = clipboard_win::raw::get_vec(format.get(), &mut bytes);
        }
        // Reading can count as a change when the browser only now hands it over.
        self.seen = clipboard_win::seq_num();
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }
}

#[cfg(not(windows))]
pub struct Copies {
    seen: String,
}

#[cfg(not(windows))]
impl Copies {
    pub fn new() -> Copies {
        Copies { seen: Self::html() }
    }

    fn html() -> String {
        arboard::Clipboard::new().and_then(|mut c| c.get().html()).unwrap_or_default()
    }

    pub fn newest(&mut self) -> Option<String> {
        let now = Self::html();
        if now == self.seen {
            return None;
        }
        self.seen = now.clone();
        Some(now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const COPIED: &str = r#"Version:0.9
StartHTML:0000000105
EndHTML:0000002000
<html><body><!--StartFragment--><p class="subtitle-text" style="color: red">1,204 <b>Games</b></p>
<div class="col rating-hover"><div class="card game-cover" game_id="119133" data-rating="9" style="background: url(&quot;a>b&quot;)"><img class="card-img" src="x" alt="Pokémon Légendes™"></div></div>
<div class="col rating-hover"><div class="card" game_id="7"><div><img alt=""></div><div class="game-text-centered">Ratchet &amp; Clank<br></div></div><span data-rating='10'></span></div>
<div class="col rating-hover"><div game_id=8 data-rating=0><img alt="It&#39;s &#x4E00; & more"></div></div>
<div><div game_id="9"><img alt="Not rated"></div><i data-rating="3"></i></div>
<div game_id="9" data-rating="4"><img alt="Not rated"></div>
<div game_id="10"></div><div game_id="x"><img alt="No"></div>
<!-- <div game_id="11"><img alt="Hidden"></div> --><!--EndFragment--></body></html>"#;

    #[test]
    fn a_copied_page_is_read() {
        let page = read(COPIED);
        let seen: Vec<_> = page.cards.iter().map(|c| (c.igdb_id, c.title.as_str(), c.rating)).collect();
        let wanted = [(119133, "Pokémon Légendes™", Some(9)), (7, "Ratchet & Clank", Some(10)), (8, "It's 一 & more", None), (9, "Not rated", Some(4))];
        assert_eq!(seen, wanted);
        assert_eq!(page.total, Some(1204));
    }

    #[test]
    fn anything_else_is_nothing() {
        for other in ["", "hello", "<p>5 games</p>", "<", "<a", "<a b", "<a b=", "<a b='", "</", "</a>", "<!--", "é<é é=é é>é", "<div game_id=\"5\"", "<div game_id='5'><img alt='"] {
            assert_eq!(read(other), Page::default(), "{other}");
        }
        // Cut off anywhere, even inside a letter's neighbour, it doesn't crash.
        for (i, _) in COPIED.char_indices() {
            read(&COPIED[..i]);
            read(&COPIED[i..]);
        }
    }

    /// Replaces what's on the clipboard, so it only runs when asked to.
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn windows_copies_are_noticed() {
        let mut copies = Copies::new();
        assert_eq!(copies.newest(), None);
        let copy = |html: &str| arboard::Clipboard::new().unwrap().set().html(html, Some("x")).unwrap();
        for _ in 0..2 {
            copy(r#"<div game_id="7" data-rating="9"><img alt="Pokémon™"></div>"#);
            let page = read(&copies.newest().unwrap());
            assert_eq!(page.cards, [Card { igdb_id: 7, title: "Pokémon™".into(), rating: Some(9) }]);
            assert_eq!(copies.newest(), None);
        }
        arboard::Clipboard::new().unwrap().set_text("words").unwrap();
        assert_eq!(read(&copies.newest().unwrap()), Page::default());
    }

    #[test]
    fn another_game_under_the_same_number_is_not_used() {
        let known = SearchResult { igdb_id: 5, title: "The Legend of Zelda".into(), release_year: Some(1986), cover_url: None, platforms: vec![(18, "NES".into())] };
        let card = |title: &str| Card { igdb_id: 5, title: title.into(), rating: None };
        assert_eq!(to_game(&card("Zelda 1"), Some(&known)).igdb_id, Some(5));
        let other = to_game(&card("The Tower of Druaga"), Some(&known));
        assert_eq!((other.igdb_id, other.title.as_str()), (None, "The Tower of Druaga"));
        assert_eq!(to_game(&card("Gone"), None).title, "Gone");
    }
}
