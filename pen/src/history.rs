//! What was done, so it can be taken back.

use std::time::{Duration, Instant};

use crate::Pen;
use crate::doc::Body;

/// Blocks from `at` on that were `old` and became `new`.
pub(crate) struct Splice {
    pub at: usize,
    pub old: Vec<Body>,
    pub new: Vec<Body>,
}

/// Where the selection starts and where the cursor is.
pub(crate) type Ends = (crate::Pos, crate::Pos);

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Tag {
    Typing,
    Deleting,
    Other,
}

/// One step of undo.
pub(crate) struct Group {
    splices: Vec<Splice>,
    before: Ends,
    after: Ends,
    tag: Tag,
    when: Instant,
    /// A word just ended, so the next letter starts a new step.
    spaced: bool,
}

/// A pause this long ends a step.
const PAUSE: Duration = Duration::from_millis(1000);
const MOST_STEPS: usize = 2_000;
const MOST_WEIGHT: usize = 4_000_000;

#[derive(Default)]
pub(crate) struct History {
    done: Vec<Group>,
    undone: Vec<Group>,
    weight: usize,
}

fn weight(splices: &[Splice]) -> usize {
    splices.iter().flat_map(|s| s.old.iter().chain(&s.new)).map(Body::weight).sum()
}

impl History {
    pub fn record(&mut self, splices: Vec<Splice>, before: Ends, after: Ends, tag: Tag, spaced: bool) {
        self.undone.clear();
        let now = Instant::now();
        if let Some(last) = self.done.last_mut()
            && tag != Tag::Other
            && last.tag == tag
            && last.after == before
            && now.duration_since(last.when) < PAUSE
            && (spaced || !last.spaced)
        {
            self.weight -= weight(&last.splices);
            for splice in splices {
                push(&mut last.splices, splice);
            }
            self.weight += weight(&last.splices);
            (last.after, last.when, last.spaced) = (after, now, spaced);
        } else {
            self.weight += weight(&splices);
            self.done.push(Group { splices, before, after, tag, when: now, spaced });
        }
        while self.done.len() > 1 && (self.done.len() > MOST_STEPS || self.weight > MOST_WEIGHT) {
            let gone = self.done.remove(0);
            self.weight -= weight(&gone.splices);
        }
    }
}

/// Adds a change; typing on in one block keeps only its first and last state.
pub(crate) fn push(splices: &mut Vec<Splice>, next: Splice) {
    match splices.last_mut() {
        Some(last) if last.at == next.at && last.new.len() == 1 && next.old.len() == 1 && next.new.len() == 1 => {
            last.new = next.new;
        }
        _ => splices.push(next),
    }
}

impl Pen {
    pub fn can_undo(&self) -> bool {
        !self.history.done.is_empty()
    }

    pub fn undo(&mut self) {
        let Some(group) = self.history.done.pop() else { return };
        self.history.weight -= weight(&group.splices);
        for s in group.splices.iter().rev() {
            self.put(s.at, s.new.len(), s.old.clone());
        }
        self.settle(group.before);
        self.history.undone.push(group);
    }

    pub fn redo(&mut self) {
        let Some(group) = self.history.undone.pop() else { return };
        self.history.weight += weight(&group.splices);
        for s in &group.splices {
            self.put(s.at, s.old.len(), s.new.clone());
        }
        self.settle(group.after);
        self.history.done.push(group);
    }

    fn settle(&mut self, (anchor, head): Ends) {
        self.moved();
        (self.anchor, self.head) = (anchor, head);
    }
}
