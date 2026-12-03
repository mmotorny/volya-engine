// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The encyclopedia tab's index (docs/behavior/pda-encyclopedia.md 3; the
//! tree rows of pda-controls.md 10): group rows and article rows built from
//! the articles' group paths (3.2), their captions and depths (3.3), their
//! read states (3.4), and opening and closing groups.

/// A row's id: its place in [`Index`]'s row store, kept while the index
/// lives (nothing removes rows, 3.1).
pub type RowId = usize;

/// A row of the index (3).
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The caption, its leading run of spaces, `+` and `-` included (3.3).
    pub caption: String,
    /// The depth the program keeps with the row (3.3).
    pub depth: usize,
    /// A group row (has children), else an article row.
    pub group: bool,
    /// An open group: its children are rows of the list.
    pub open: bool,
    pub read: bool,
    /// The article index: the tab's article list position for an article
    /// row, 0 for a group row (4).
    pub article: usize,
    pub parent: Option<RowId>,
    pub children: Vec<RowId>,
}

/// The index's tree of rows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Index {
    rows: Vec<Row>,
    /// The top-level rows, in list order.
    top: Vec<RowId>,
}

/// Whether `c` is in a caption's leading run (3.2, 3.3).
fn leading(c: char) -> bool {
    matches!(c, ' ' | '+' | '-')
}

/// A caption with its leading run of spaces, `+` and `-` removed (3.2).
pub fn stripped(caption: &str) -> &str {
    caption.trim_start_matches(leading)
}

impl Index {
    pub fn row(&self, id: RowId) -> &Row {
        &self.rows[id]
    }

    /// The top-level rows, in list order.
    pub fn top(&self) -> &[RowId] {
        &self.top
    }

    /// The rows of the list, in order: each top-level row, and after each
    /// open group its children's rows (pda-controls.md 10).
    pub fn rows(&self) -> Vec<RowId> {
        let mut out = Vec::new();
        for &t in &self.top {
            self.push_shown(t, &mut out);
        }
        out
    }

    fn push_shown(&self, id: RowId, out: &mut Vec<RowId>) {
        out.push(id);
        if self.rows[id].open {
            for &c in &self.rows[id].children {
                self.push_shown(c, out);
            }
        }
    }

    /// A new row with `text` as its caption, set at depth 0 (3.3).
    fn new_row(&mut self, text: &str, article: usize) -> RowId {
        self.rows.push(Row {
            caption: String::new(),
            depth: 0,
            group: false,
            open: false,
            read: false,
            article,
            parent: None,
            children: Vec::new(),
        });
        let id = self.rows.len() - 1;
        self.set_caption(id, text);
        id
    }

    /// Sets a row's caption (3.3): its leading run of spaces, `+` and `-`
    /// made exactly *depth* characters long, spaces added at the front or
    /// characters removed from the front.
    fn set_caption(&mut self, id: RowId, text: &str) {
        let depth = self.rows[id].depth;
        let run = text.len() - stripped(text).len();
        let caption = if run < depth {
            format!("{}{text}", " ".repeat(depth - run))
        } else {
            text[run - depth..].to_owned()
        };
        self.rows[id].caption = caption;
    }

    /// Adds `child` as the last child of `parent` (3.3): its depth grows by
    /// the parent's depth + 1 and its caption is set again.
    fn add_child(&mut self, parent: RowId, child: RowId) {
        let depth = self.rows[child].depth + self.rows[parent].depth + 1;
        self.rows[child].depth = depth;
        let caption = self.rows[child].caption.clone();
        self.set_caption(child, &caption);
        self.rows[child].parent = Some(parent);
        self.rows[parent].children.push(child);
    }

    /// Makes a row a group (3.3): a caption not beginning with a space gets
    /// one in front and the depth grows by 1; then the character just before
    /// the first non-space becomes `+`.
    fn make_group(&mut self, id: RowId) {
        let row = &mut self.rows[id];
        if !row.caption.starts_with(' ') {
            row.depth += 1;
            row.caption.insert(0, ' ');
        }
        let first = row.caption.find(|c| c != ' ').unwrap_or(row.caption.len());
        row.caption.replace_range(first - 1..first, "+");
        row.group = true;
    }

    /// Turns the first `+` or `-` of a group's caption into `sign`
    /// (pda-controls.md 10).
    fn sign(&mut self, id: RowId, sign: &str) {
        let caption = &mut self.rows[id].caption;
        if let Some(i) = caption.find(['+', '-']) {
            caption.replace_range(i..i + 1, sign);
        }
    }

    /// Opens a closed group (pda-controls.md 10).
    pub fn open(&mut self, id: RowId) {
        if self.rows[id].group && !self.rows[id].open {
            self.rows[id].open = true;
            self.sign(id, "-");
        }
    }

    /// Closes an open group, its open sub-groups first (pda-controls.md
    /// 10).
    pub fn close(&mut self, id: RowId) {
        if !self.rows[id].open {
            return;
        }
        for c in self.rows[id].children.clone() {
            self.close(c);
        }
        self.rows[id].open = false;
        self.sign(id, "+");
    }

    /// A click on a row (pda-controls.md 10): a group opens if closed,
    /// closes if open; an article row becomes read.
    pub fn click(&mut self, id: RowId) {
        if self.rows[id].group {
            if self.rows[id].open {
                self.close(id);
            } else {
                self.open(id);
            }
        } else {
            self.set_read(id, true);
        }
    }

    /// Sets a row's read state, then re-evaluates every group above it,
    /// upwards: read when none of its children is unread (3.4).
    pub fn set_read(&mut self, id: RowId, read: bool) {
        self.rows[id].read = read;
        let mut up = self.rows[id].parent;
        while let Some(p) = up {
            let read = (self.rows[p].children.iter()).all(|&c| self.rows[c].read);
            self.rows[p].read = read;
            up = self.rows[p].parent;
        }
    }

    /// `text` among the rows below `id`, depth first: each child compared
    /// by its stripped caption, a group searched through before the next
    /// child (3.2 step 2).
    fn find_below(&self, id: RowId, text: &str) -> Option<RowId> {
        for &c in &self.rows[id].children {
            if stripped(&self.rows[c].caption) == text {
                return Some(c);
            }
            if self.rows[c].group
                && let Some(found) = self.find_below(c, text)
            {
                return Some(found);
            }
        }
        None
    }

    /// Group rows for `levels`, each the child of the one before, the first
    /// the child of `parent` or, without one, appended at the end of the
    /// top-level rows (3.2 steps 2, 3): the deepest.
    fn add_groups(&mut self, mut parent: Option<RowId>, levels: &[String]) -> Option<RowId> {
        for level in levels {
            let id = self.new_row(level, 0);
            match parent {
                Some(p) => {
                    self.add_child(p, id);
                    self.make_group(id);
                }
                None => {
                    self.make_group(id);
                    self.top.push(id);
                }
            }
            parent = Some(id);
        }
        parent
    }

    /// Adds the article row of article index `article` with caption `name`
    /// under the group path `levels` (each level's text, 3.2), with read
    /// state `read` (3.4): its row.
    pub fn add_article(
        &mut self,
        levels: &[String],
        name: &str,
        article: usize,
        read: bool,
    ) -> RowId {
        let mut deepest = None;
        if let Some((first, further)) = levels.split_first() {
            // Steps 1 and 2: every top-level row examined is closed first.
            for t in self.top.clone() {
                self.close(t);
                if deepest.is_some() {
                    continue;
                }
                let caption = &self.rows[t].caption;
                let sign = caption.chars().next().map_or(0, char::len_utf8);
                if caption[sign..] != **first {
                    continue;
                }
                let mut at = t;
                let mut missing = None;
                for (k, level) in further.iter().enumerate() {
                    match self.find_below(at, level) {
                        Some(c) => at = c,
                        None => {
                            missing = Some(k);
                            break;
                        }
                    }
                }
                match missing {
                    None => deepest = Some(at),
                    // A missing level: its groups are created and the
                    // examination stops.
                    Some(k) => {
                        deepest = self.add_groups(Some(at), &further[k..]);
                        break;
                    }
                }
            }
            // Step 3: no match.
            if deepest.is_none() {
                deepest = self.add_groups(None, levels);
            }
        }
        // Step 4.
        let id = self.new_row(name, article);
        match deepest {
            Some(g) => self.add_child(g, id),
            None => self.top.push(id),
        }
        self.set_read(id, read);
        id
    }
}
