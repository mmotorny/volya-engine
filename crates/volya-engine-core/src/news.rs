// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The player's news list (docs/behavior/game-news.md, cited by section):
//! its items (1), adding news (2.2) and the talk record (3), the delay
//! queue (2.4), the HUD line's one-line text (2.3) and the list's life
//! across saving and loading (4, `sav` 9 part 5). What adding hands to the
//! HUD and the PDA (2.2 steps 3 and 4) is the caller's.

use volya_engine_formats::cp1251;
use volya_engine_formats::sav::registries::News as SavedNews;

/// The show time an item gets when none is given, and every loaded item's
/// (1, 2.1), ms.
pub const DEFAULT_SHOW_TIME: u32 = 5_000;

/// An item's type (1): 0, news (2).
pub const NEWS: u32 = 0;
/// An item's type (1): 1, a talk record (3). No other value is made.
pub const TALK_RECORD: u32 = 1;

/// A news item (1). Texts are the scripts' Windows-1251 bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct NewsItem {
    /// [`NEWS`] or [`TALK_RECORD`]; a loaded item keeps the saved value.
    pub news_type: u32,
    pub text: Vec<u8>,
    /// The game time it was added to the list, ms (`sav` 12).
    pub time: u64,
    /// The picture's texture name; may be empty.
    pub texture: Vec<u8>,
    /// The picture inside the texture: x, y, width, height in texture
    /// pixels.
    pub rect: [f32; 4],
    /// How long the HUD line stays, ms (2.3); not saved.
    pub show_time: u32,
}

impl NewsItem {
    /// An item of type news (2.1): show time `show`, or
    /// [`DEFAULT_SHOW_TIME`] when `show` is 0. Its time is set when it is
    /// added.
    pub fn news(text: Vec<u8>, texture: Vec<u8>, rect: [f32; 4], show: u32) -> Self {
        Self {
            news_type: NEWS,
            text,
            time: 0,
            texture,
            rect,
            show_time: if show == 0 { DEFAULT_SHOW_TIME } else { show },
        }
    }

    /// The HUD's text of the item (2.3): its time's hour and minute
    /// (`time` 2.2), two digits each, as `hh:mm `, then its text.
    pub fn one_line_text(&self) -> Vec<u8> {
        let seconds = self.time / 1000;
        let (hour, minute) = (seconds / 3600 % 24, seconds / 60 % 60);
        let mut line = format!("{hour:02}:{minute:02} ").into_bytes();
        line.extend_from_slice(&self.text);
        line
    }

    fn saved(&self) -> SavedNews {
        SavedNews {
            news_type: self.news_type,
            text: cp1251::decode(&self.text),
            time: self.time,
            texture: cp1251::decode(&self.texture),
            texture_rectangle: self.rect,
        }
    }
}

/// An item waiting in the delay queue (2.4).
#[derive(Clone, Debug, PartialEq)]
struct Queued {
    /// The frame clock's `time_global()` it is due at, ms.
    due: u32,
    /// The order it was queued in.
    order: u64,
    item: NewsItem,
}

/// The player's news list and its delay queue (2.4). The queue is not
/// saved (2.4): a list made by [`News::from_saved`] starts with none.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct News {
    items: Vec<NewsItem>,
    queue: Vec<Queued>,
    queued: u64,
}

impl News {
    pub fn new() -> Self {
        Self::default()
    }

    /// The list a load makes (4): the saved items in order, each with show
    /// time [`DEFAULT_SHOW_TIME`].
    pub fn from_saved(saved: &[SavedNews]) -> Self {
        let items = (saved.iter())
            .map(|n| NewsItem {
                news_type: n.news_type,
                text: cp1251::encode(&n.text).unwrap_or_default(),
                time: n.time,
                texture: cp1251::encode(&n.texture).unwrap_or_default(),
                rect: n.texture_rectangle,
                show_time: DEFAULT_SHOW_TIME,
            })
            .collect();
        Self {
            items,
            ..Self::default()
        }
    }

    /// The items to save (`sav` 9 part 5), in the list's order.
    pub fn saved(&self) -> Vec<SavedNews> {
        self.items.iter().map(NewsItem::saved).collect()
    }

    /// The items, oldest first (4).
    pub fn items(&self) -> &[NewsItem] {
        &self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Adds `item` at game time `now` (2.2 steps 1 and 2): its time set,
    /// appended at the end, with no length limit. The HUD line and the
    /// PDA's flags (steps 3 and 4) are the caller's, from the item
    /// returned.
    pub fn add(&mut self, mut item: NewsItem, now: u64) -> &NewsItem {
        item.time = now;
        self.items.push(item);
        self.items.last().expect("just added")
    }

    /// A talk record (3): type 1, at game time `now`, show time
    /// [`DEFAULT_SHOW_TIME`], appended with no HUD line and no flags.
    pub fn add_talk_record(&mut self, text: Vec<u8>, texture: Vec<u8>, rect: [f32; 4], now: u64) {
        self.items.push(NewsItem {
            news_type: TALK_RECORD,
            text,
            time: now,
            texture,
            rect,
            show_time: DEFAULT_SHOW_TIME,
        });
    }

    /// Queues `item` (2.4) due at frame clock time `due`, ms.
    pub fn queue(&mut self, item: NewsItem, due: u32) {
        self.queue.push(Queued {
            due,
            order: self.queued,
            item,
        });
        self.queued += 1;
    }

    /// The number of items waiting in the queue.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// Takes the queued item due first if its due time is at most `now`
    /// (2.4): the earliest due time; among the same due time, the one
    /// queued later. TODO(#1517): with more than 32 queued entries the
    /// order among the same due time is unestablished; the same rule is
    /// kept.
    pub fn take_due(&mut self, now: u32) -> Option<NewsItem> {
        let next = (self.queue.iter().enumerate())
            .min_by_key(|(_, q)| (q.due, std::cmp::Reverse(q.order)))
            .filter(|(_, q)| q.due <= now)
            .map(|(i, _)| i)?;
        Some(self.queue.remove(next).item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn news(text: &str) -> NewsItem {
        NewsItem::news(text.into(), b"ui\\tex".to_vec(), [1.0, 2.0, 3.0, 4.0], 0)
    }

    /// 2.1: a show time of 0 is 5,000.
    #[test]
    fn show_time() {
        assert_eq!(news("a").show_time, 5_000);
        let n = NewsItem::news(Vec::new(), Vec::new(), [0.0; 4], 3000);
        assert_eq!(n.show_time, 3000);
    }

    /// 2.2: the time set on adding, appended at the end, no limit.
    #[test]
    fn adding() {
        let mut list = News::new();
        for i in 0..1000 {
            list.add(news(&i.to_string()), i);
        }
        assert_eq!(list.len(), 1000);
        assert_eq!(list.items()[0].text, b"0");
        assert_eq!(list.items()[999].time, 999);
        assert_eq!(list.items()[999].news_type, NEWS);
    }

    /// 2.3's example: added at 63,471,533,400,000 with text `abc`.
    #[test]
    fn one_line_text() {
        let mut list = News::new();
        let item = list.add(news("abc"), 63_471_533_400_000);
        assert_eq!(item.one_line_text(), b"05:30 abc");
        let item = list.add(news(""), 9 * 3_600_000 + 7 * 60_000 + 59_999);
        assert_eq!(item.one_line_text(), b"09:07 ");
    }

    /// 3: type 1, the time given, show time 5,000.
    #[test]
    fn talk_record() {
        let mut list = News::new();
        list.add_talk_record(b"a >> b".to_vec(), b"t".to_vec(), [0.0, 0.0, 5.0, 6.0], 42);
        let r = &list.items()[0];
        assert_eq!(r.news_type, TALK_RECORD);
        assert_eq!((r.time, r.show_time), (42, 5000));
    }

    /// 2.4: earliest due first, the later queued first among the same due
    /// time, nothing before it is due.
    #[test]
    fn queue_order() {
        let mut list = News::new();
        list.queue(news("b1"), 200);
        list.queue(news("a"), 100);
        list.queue(news("b2"), 200);
        list.queue(news("c"), 300);
        assert_eq!(list.take_due(99), None);
        let mut taken = Vec::new();
        while let Some(item) = list.take_due(250) {
            taken.push(item.text);
        }
        assert_eq!(taken, [b"a".to_vec(), b"b2".to_vec(), b"b1".to_vec()]);
        assert_eq!(list.queued(), 1);
    }

    /// 4: saving writes every item in order; loading reads them back with
    /// show time 5,000 and an empty queue.
    #[test]
    fn saving_and_loading() {
        let mut list = News::new();
        let mut item = news("");
        item.text = vec![b'x', 0xC0, b'%'];
        item.show_time = 3000;
        list.add(item, 7);
        list.add_talk_record(b"r".to_vec(), Vec::new(), [1.0; 4], 8);
        list.queue(news("later"), 10);
        let saved = list.saved();
        assert_eq!(saved[0].news_type, 0);
        assert_eq!(saved[0].text, "x\u{410}%");
        assert_eq!((saved[1].news_type, saved[1].time), (1, 8));
        let loaded = News::from_saved(&saved);
        assert_eq!(loaded.items()[0].text, [b'x', 0xC0, b'%']);
        assert_eq!(loaded.items()[0].show_time, 5000);
        assert_eq!(loaded.items()[1].news_type, TALK_RECORD);
        assert_eq!(loaded.queued(), 0);
        assert_eq!(loaded.saved(), saved);
    }
}
