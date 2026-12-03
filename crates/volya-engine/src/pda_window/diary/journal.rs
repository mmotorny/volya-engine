// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The journal's tree (docs/behavior/pda-diary.md 4.2, 4.3): groups by the
//! articles' `group` paths with the articles as leaves, the list's rows
//! (pda-controls.md 10: a group's children shown while it is open), the
//! captions with their depth and sign (pda-encyclopedia.md 3.3, the tree
//! rows both tabs use) and the read state of each row.

/// One row of the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// The caption's text, without its leading spaces and sign.
    pub text: Vec<u8>,
    /// pda-encyclopedia.md 3.3: a top-level group 1, a child its parent's
    /// + 1.
    pub depth: usize,
    pub children: Vec<usize>,
    /// A group (made by a group path) rather than a leaf.
    pub group: bool,
    pub open: bool,
    /// A leaf's state: read once clicked (4.3).
    pub read: bool,
    /// A leaf's article: its position in the loaded articles.
    pub article: Option<usize>,
}

/// The tree: its nodes, the top-level ones in list order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tree {
    pub nodes: Vec<Node>,
    pub top: Vec<usize>,
}

impl Tree {
    /// Empties it (3.2: the list emptied when the view is hidden).
    pub fn clear(&mut self) {
        self.nodes.clear();
        self.top.clear();
    }

    fn add(&mut self, text: Vec<u8>, parent: Option<usize>, group: bool) -> usize {
        let i = self.nodes.len();
        let depth = parent.map_or(1, |p| self.nodes[p].depth + 1);
        self.nodes.push(Node {
            text,
            depth,
            children: Vec::new(),
            group,
            open: false,
            read: false,
            article: None,
        });
        match parent {
            Some(p) => self.nodes[p].children.push(i),
            None => self.top.push(i),
        }
        i
    }

    /// The first row at or below `from`'s children, depth first, whose
    /// caption is `text` with its leading spaces, `+` and `-` removed (4.2
    /// step 3).
    fn find_below(&self, from: usize, text: &[u8]) -> Option<usize> {
        for &c in &self.nodes[from].children {
            let caption = self.caption(c);
            let start = (caption.iter())
                .position(|b| !matches!(b, b' ' | b'+' | b'-'))
                .unwrap_or(caption.len());
            if caption[start..] == *text {
                return Some(c);
            }
            if let Some(found) = self.find_below(c, text) {
                return Some(found);
            }
        }
        None
    }

    /// Adds article `article` with the caption `name` under the group path
    /// of `parts` (4.2, each part already through the string table).
    ///
    /// TODO(#2014): 4.2 step 2's scan of the top-level rows is disputed in
    /// review (unestablished): the first matching row is taken, which the
    /// review's reading equals whenever no two top-level rows share a
    /// caption, and this tree never makes two.
    pub fn add_article(&mut self, parts: &[Vec<u8>], name: Vec<u8>, article: usize) {
        let Some((first, rest)) = parts.split_first() else {
            // TODO(#2014): an empty group is unestablished (4.2); the
            // article is not added.
            return;
        };
        // A top-level row's caption without its first character (the sign).
        let top = (self.top.iter().copied()).find(|&t| self.caption(t).get(1..) == Some(first));
        let mut at = match top {
            Some(t) => t,
            None => self.add(first.clone(), None, true),
        };
        let mut created = top.is_none();
        for part in rest {
            let found = if created {
                None
            } else {
                self.find_below(at, part)
            };
            match found {
                Some(f) => at = f,
                None => {
                    at = self.add(part.clone(), Some(at), true);
                    created = true;
                }
            }
        }
        let leaf = self.add(name, Some(at), false);
        self.nodes[leaf].article = Some(article);
    }

    /// Whether row `i` is read (4.3): a leaf once clicked, a group when
    /// every row below it is.
    pub fn is_read(&self, i: usize) -> bool {
        let n = &self.nodes[i];
        if n.children.is_empty() {
            n.read
        } else {
            n.children.iter().all(|&c| self.is_read(c))
        }
    }

    /// Whether row `i` is a group: it has children (pda-controls.md 10).
    pub fn is_group(&self, i: usize) -> bool {
        self.nodes[i].group || !self.nodes[i].children.is_empty()
    }

    /// The caption (pda-encyclopedia.md 3.3): a group's depth − 1 spaces,
    /// then `+` closed or `-` open; a leaf's depth spaces; then the text.
    pub fn caption(&self, i: usize) -> Vec<u8> {
        let n = &self.nodes[i];
        let mut c = if self.is_group(i) {
            let mut c = vec![b' '; n.depth - 1];
            c.push(if n.open { b'-' } else { b'+' });
            c
        } else {
            vec![b' '; n.depth]
        };
        c.extend_from_slice(&n.text);
        c
    }

    /// The list's rows (pda-controls.md 10): the top-level rows, each open
    /// group's children directly after it.
    pub fn rows(&self) -> Vec<usize> {
        fn walk(t: &Tree, i: usize, out: &mut Vec<usize>) {
            out.push(i);
            if t.nodes[i].open {
                for &c in &t.nodes[i].children {
                    walk(t, c, out);
                }
            }
        }
        let mut out = Vec::new();
        for &t in &self.top {
            walk(self, t, &mut out);
        }
        out
    }

    /// A click on row `i` (pda-controls.md 10): a leaf becomes read; a
    /// closed group opens; an open group closes, with its open sub-groups.
    pub fn click(&mut self, i: usize) {
        if !self.is_group(i) {
            self.nodes[i].read = true;
        } else if self.nodes[i].open {
            self.close(i);
        } else {
            self.nodes[i].open = true;
        }
    }

    fn close(&mut self, i: usize) {
        self.nodes[i].open = false;
        for c in self.nodes[i].children.clone() {
            self.close(c);
        }
    }
}
