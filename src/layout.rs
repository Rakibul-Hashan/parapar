//! Where every computer sits on one shared plane, like monitors on a desk.
//! All computers keep the same layout; the newest edit wins.
use crate::geometry::{Point, Rect, Screen, Side};
use serde::{Deserialize, Serialize};

pub type NodeId = u64;

const MAX_COMPUTERS: usize = 16;
/// Largest space between two monitors that the pointer still jumps across.
const MAX_GAP: i32 = 40;
/// How deep the pointer lands inside a monitor. It must not touch the edge,
/// or the next movement would send it straight back.
const INSET: i32 = 2;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Placement {
    pub id: NodeId,
    pub name: String,
    /// Position of the computer's own (0, 0) on the shared plane.
    pub offset: Point,
    pub screen: Screen,
}

impl Placement {
    pub fn monitors(&self) -> impl Iterator<Item = Rect> + '_ {
        self.screen.monitors.iter().map(|m| m.offset(self.offset))
    }

    pub fn bounds(&self) -> Rect {
        self.screen.bounds().offset(self.offset)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    version: u64,
    author: NodeId,
    pub computers: Vec<Placement>,
}

impl Layout {
    pub fn is_newer_than(&self, other: &Layout) -> bool {
        (self.version, self.author) > (other.version, other.author)
    }

    /// Call after every change made on this computer.
    pub fn touch(&mut self, author: NodeId) {
        self.version += 1;
        self.author = author;
    }

    /// Checks a layout received from another computer.
    pub fn is_valid(&self) -> bool {
        let in_range = |v: i32| (-1_000_000..=1_000_000).contains(&v);
        self.version < u64::MAX / 2
            && self.computers.len() <= MAX_COMPUTERS
            && self.computers.iter().enumerate().all(|(i, c)| {
                c.screen.is_valid()
                    && in_range(c.offset.x)
                    && in_range(c.offset.y)
                    && c.name.len() <= 200
                    && !self.computers[..i].iter().any(|other| other.id == c.id)
            })
    }

    pub fn get(&self, id: NodeId) -> Option<&Placement> {
        self.computers.iter().find(|c| c.id == id)
    }

    pub fn remove(&mut self, id: NodeId) {
        self.computers.retain(|c| c.id != id);
    }

    /// Adds or updates a computer. Returns true if anything changed.
    pub fn upsert(&mut self, id: NodeId, name: &str, screen: &Screen) -> bool {
        if let Some(existing) = self.computers.iter_mut().find(|c| c.id == id) {
            if existing.name == name && existing.screen == *screen {
                return false;
            }
            existing.name = name.to_owned();
            if existing.screen != *screen {
                existing.screen = screen.clone();
                let offset = existing.offset;
                self.place(id, offset);
            }
            return true;
        }
        if self.computers.len() >= MAX_COMPUTERS {
            return false;
        }
        // New computers go to the right of everything else, aligned at the top.
        let own = screen.bounds();
        let offset = match self.bounds() {
            Some(all) => Point { x: all.right - own.left, y: all.top - own.top },
            None => Point { x: 0, y: 0 },
        };
        self.computers.push(Placement { id, name: name.to_owned(), offset, screen: screen.clone() });
        true
    }

    pub fn bounds(&self) -> Option<Rect> {
        self.computers.iter().map(Placement::bounds).reduce(|a, b| Rect {
            left: a.left.min(b.left),
            top: a.top.min(b.top),
            right: a.right.max(b.right),
            bottom: a.bottom.max(b.bottom),
        })
    }

    /// Moves a computer as close to `wanted` as possible, touching another
    /// computer and overlapping none.
    pub fn place(&mut self, id: NodeId, wanted: Point) {
        let Some(offset) = self.snap(id, wanted) else { return };
        if let Some(computer) = self.computers.iter_mut().find(|c| c.id == id) {
            computer.offset = offset;
        }
    }

    pub fn snap(&self, id: NodeId, wanted: Point) -> Option<Point> {
        let moving = self.get(id)?;
        let others: Vec<Rect> =
            self.computers.iter().filter(|c| c.id != id).flat_map(Placement::monitors).collect();
        if others.is_empty() {
            return Some(wanted);
        }
        let mut candidates = Vec::new();
        for own in &moving.screen.monitors {
            let at = own.offset(wanted);
            for other in &others {
                let dy = slide(at.top, at.bottom, other.top, other.bottom);
                for dx in [other.left - at.right, other.right - at.left] {
                    candidates.push((dx, dy));
                }
                let dx = slide(at.left, at.right, other.left, other.right);
                for dy in [other.top - at.bottom, other.bottom - at.top] {
                    candidates.push((dx, dy));
                }
            }
        }
        candidates
            .into_iter()
            .map(|(dx, dy)| Point { x: wanted.x + dx, y: wanted.y + dy })
            .filter(|&offset| {
                moving.screen.monitors.iter().all(|m| {
                    let m = m.offset(offset);
                    others.iter().all(|other| !m.overlaps(other))
                })
            })
            .min_by_key(|p| {
                let (dx, dy) = (i64::from(p.x - wanted.x), i64::from(p.y - wanted.y));
                dx * dx + dy * dy
            })
            .or(Some(moving.offset))
    }

    /// Where the pointer lands when it leaves `from` through `side` at `at`
    /// (both in that computer's own coordinates).
    pub fn cross(
        &self,
        from: NodeId,
        side: Side,
        at: Point,
        wrap: bool,
        online: impl Fn(NodeId) -> bool,
    ) -> Option<(NodeId, Point)> {
        let source = self.get(from)?;
        let at = Point { x: at.x + source.offset.x, y: at.y + source.offset.y };
        let monitors: Vec<(&Placement, Rect)> = self
            .computers
            .iter()
            .filter(|c| c.id != from && online(c.id))
            .flat_map(|c| c.monitors().map(move |m| (c, m)))
            .filter(|(_, m)| match side {
                Side::Left | Side::Right => at.y >= m.top && at.y < m.bottom,
                Side::Top | Side::Bottom => at.x >= m.left && at.x < m.right,
            })
            .collect();
        // Distance from the edge to the near side of a monitor beyond it.
        let gap = |m: &Rect| match side {
            Side::Left => at.x - m.right,
            Side::Right => m.left - at.x - 1,
            Side::Top => at.y - m.bottom,
            Side::Bottom => m.top - at.y - 1,
        };
        let adjacent = monitors
            .iter()
            .filter(|(_, m)| (-INSET..=MAX_GAP).contains(&gap(m)))
            .min_by_key(|(_, m)| gap(m).abs());
        let target = adjacent.or_else(|| {
            // Around the outside: the monitor farthest in the other direction.
            let farthest = monitors.iter().min_by_key(|(_, m)| gap(m))?;
            (wrap && gap(&farthest.1) < 0).then_some(farthest)
        });
        let (computer, m) = target?;
        let landing = m.clamp(match side {
            Side::Left => Point { x: m.right - 1 - INSET, y: at.y },
            Side::Right => Point { x: m.left + INSET, y: at.y },
            Side::Top => Point { x: at.x, y: m.bottom - 1 - INSET },
            Side::Bottom => Point { x: at.x, y: m.top + INSET },
        });
        let local = Point { x: landing.x - computer.offset.x, y: landing.y - computer.offset.y };
        Some((computer.id, local))
    }
}

/// How far to shift the range a..b so that it shares a good part of c..d,
/// lining up the ends when they are already close.
fn slide(a: i32, b: i32, c: i32, d: i32) -> i32 {
    const ALIGN: i32 = 120;
    let shared = (b - a).min(d - c) / 4;
    if (c - a).abs() <= ALIGN {
        c - a
    } else if (d - b).abs() <= ALIGN {
        d - b
    } else if b < c + shared {
        c + shared - b
    } else if a > d - shared {
        d - shared - a
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(width: i32, height: i32) -> Screen {
        Screen { monitors: vec![Rect { left: 0, top: 0, right: width, bottom: height }] }
    }
    fn p(x: i32, y: i32) -> Point {
        Point { x, y }
    }
    fn two() -> Layout {
        let mut layout = Layout::default();
        layout.upsert(1, "desk", &screen(1920, 1080));
        layout.upsert(2, "laptop", &screen(1280, 720));
        layout
    }

    #[test]
    fn new_computers_line_up_on_the_right() {
        assert_eq!(two().get(2).unwrap().offset, p(1920, 0));
    }

    #[test]
    fn crossing_works_in_both_directions() {
        let layout = two();
        assert_eq!(layout.cross(1, Side::Right, p(1919, 300), false, |_| true), Some((2, p(2, 300))));
        assert_eq!(layout.cross(2, Side::Left, p(0, 300), false, |_| true), Some((1, p(1917, 300))));
        // Below the shorter screen there is nothing to cross into.
        assert_eq!(layout.cross(1, Side::Right, p(1919, 900), false, |_| true), None);
        assert_eq!(layout.cross(1, Side::Right, p(1919, 300), false, |_| false), None);
    }

    #[test]
    fn wrapping_goes_around_the_outside() {
        let layout = two();
        assert_eq!(layout.cross(1, Side::Left, p(0, 300), false, |_| true), None);
        assert_eq!(layout.cross(1, Side::Left, p(0, 300), true, |_| true), Some((2, p(1277, 300))));
    }

    #[test]
    fn dropping_snaps_without_overlap() {
        let mut layout = two();
        for wanted in [p(-900, 100), p(300, 200), p(500, -5000), p(9000, 9000), p(700, 1000)] {
            layout.place(2, wanted);
            let (a, b) = (layout.get(1).unwrap().bounds(), layout.get(2).unwrap().bounds());
            assert!(!a.overlaps(&b), "{wanted:?} gave {b:?}");
            let crosses = [Side::Left, Side::Right, Side::Top, Side::Bottom].into_iter().any(|side| {
                let edge = |v: i32| v.clamp(0, 1079);
                (0..20).any(|i| {
                    let at = match side {
                        Side::Left => p(0, edge(i * 54)),
                        Side::Right => p(1919, edge(i * 54)),
                        Side::Top => p(i * 96, 0),
                        Side::Bottom => p(i * 96, 1079),
                    };
                    layout.cross(1, side, at, false, |_| true).is_some()
                })
            });
            assert!(crosses, "{wanted:?} left the computers unreachable");
        }
        layout.place(2, p(-1300, 20));
        assert_eq!(layout.get(2).unwrap().offset, p(-1280, 0), "nearly aligned tops line up");
    }

    #[test]
    fn newest_edit_wins_on_every_computer() {
        let (mut a, mut b) = (two(), two());
        a.touch(1);
        b.touch(2);
        assert!(b.is_newer_than(&a) && !a.is_newer_than(&b));
        a.touch(1);
        assert!(a.is_newer_than(&b));
    }
}
