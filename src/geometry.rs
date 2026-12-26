//! Screen rectangles and the maths for moving a pointer across them.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}

/// Half-open rectangle: `right` and `bottom` are one past the last pixel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

    pub fn opposite(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Top => Side::Bottom,
            Side::Bottom => Side::Top,
        }
    }
}

impl Rect {
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.left && p.x < self.right && p.y >= self.top && p.y < self.bottom
    }

    pub fn is_valid(&self) -> bool {
        // The bound keeps later i32 arithmetic on peer-supplied values safe.
        const LIMIT: i32 = 1_000_000;
        let in_range = |v: i32| (-LIMIT..=LIMIT).contains(&v);
        self.right > self.left
            && self.bottom > self.top
            && [self.left, self.top, self.right, self.bottom].into_iter().all(in_range)
    }

    pub fn offset(&self, by: Point) -> Rect {
        Rect {
            left: self.left + by.x,
            top: self.top + by.y,
            right: self.right + by.x,
            bottom: self.bottom + by.y,
        }
    }

    pub fn overlaps(&self, other: &Rect) -> bool {
        self.left < other.right
            && other.left < self.right
            && self.top < other.bottom
            && other.top < self.bottom
    }

    pub fn width(&self) -> i32 {
        self.right - self.left
    }

    pub fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn clamp(&self, p: Point) -> Point {
        Point {
            x: p.x.clamp(self.left, self.right - 1),
            y: p.y.clamp(self.top, self.bottom - 1),
        }
    }

    /// Position as the 0..=65535 coordinates that `SendInput` expects. Rounding
    /// up makes Windows' truncating conversion return exactly the same pixel.
    pub fn normalise(&self, p: Point) -> (i32, i32) {
        let scale = |v: i32, start: i32, end: i32| {
            let size = i64::from(end - start);
            ((i64::from(v - start) * 65536 + size - 1) / size) as i32
        };
        (scale(p.x, self.left, self.right), scale(p.y, self.top, self.bottom))
    }

    pub fn center(&self) -> Point {
        Point { x: (self.left + self.right) / 2, y: (self.top + self.bottom) / 2 }
    }

    /// The side `p` has left this rectangle through, if any.
    fn exit_side(&self, p: Point) -> Option<Side> {
        if p.x < self.left {
            Some(Side::Left)
        } else if p.x >= self.right {
            Some(Side::Right)
        } else if p.y < self.top {
            Some(Side::Top)
        } else if p.y >= self.bottom {
            Some(Side::Bottom)
        } else {
            None
        }
    }
}

/// All monitors of one computer, in that computer's own pixel coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Screen {
    pub monitors: Vec<Rect>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Inside(Point),
    /// Pushed past an outer edge. `at` is the last point still on screen.
    Exited { side: Side, at: Point },
}

impl Screen {
    pub fn is_valid(&self) -> bool {
        (1..=64).contains(&self.monitors.len()) && self.monitors.iter().all(Rect::is_valid)
    }

    pub fn monitor_at(&self, p: Point) -> Option<&Rect> {
        self.monitors.iter().find(|m| m.contains(p))
    }

    pub fn bounds(&self) -> Rect {
        let first = self.monitors[0];
        self.monitors.iter().fold(first, |b, m| Rect {
            left: b.left.min(m.left),
            top: b.top.min(m.top),
            right: b.right.max(m.right),
            bottom: b.bottom.max(m.bottom),
        })
    }

    /// Moves from `from` to `to`, stopping at edges with no monitor behind them.
    pub fn travel(&self, from: Point, to: Point) -> Motion {
        if self.monitor_at(to).is_some() {
            return Motion::Inside(to);
        }
        let monitor = self.monitor_at(from).unwrap_or(&self.monitors[0]);
        let at = monitor.clamp(to);
        match monitor.exit_side(to) {
            Some(side) if !self.has_neighbour(monitor, side, at) => Motion::Exited { side, at },
            _ => Motion::Inside(at),
        }
    }

    /// The outer edge `p` is touching, if any.
    pub fn edge_at(&self, p: Point) -> Option<Side> {
        let monitor = self.monitor_at(p)?;
        Side::ALL.into_iter().find(|&side| {
            let touching = match side {
                Side::Left => p.x == monitor.left,
                Side::Right => p.x == monitor.right - 1,
                Side::Top => p.y == monitor.top,
                Side::Bottom => p.y == monitor.bottom - 1,
            };
            touching && !self.has_neighbour(monitor, side, p)
        })
    }

    pub fn near_corner(&self, p: Point, margin: i32) -> bool {
        self.monitor_at(p).is_some_and(|m| {
            let near_x = p.x - m.left < margin || m.right - 1 - p.x < margin;
            let near_y = p.y - m.top < margin || m.bottom - 1 - p.y < margin;
            near_x && near_y
        })
    }

    fn has_neighbour(&self, monitor: &Rect, side: Side, p: Point) -> bool {
        let beyond = match side {
            Side::Left => Point { x: monitor.left - 1, y: p.y },
            Side::Right => Point { x: monitor.right, y: p.y },
            Side::Top => Point { x: p.x, y: monitor.top - 1 },
            Side::Bottom => Point { x: p.x, y: monitor.bottom },
        };
        self.monitor_at(beyond).is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect { left, top, right, bottom }
    }
    fn p(x: i32, y: i32) -> Point {
        Point { x, y }
    }

    /// A 1080p monitor with a shorter 720p one to its right.
    fn uneven() -> Screen {
        Screen { monitors: vec![rect(0, 0, 1920, 1080), rect(1920, 0, 3200, 720)] }
    }

    #[test]
    fn crosses_between_own_monitors_without_exiting() {
        assert_eq!(uneven().travel(p(1910, 100), p(1930, 100)), Motion::Inside(p(1930, 100)));
    }

    #[test]
    fn exits_where_no_monitor_continues() {
        // Below the short monitor's bottom edge, the first monitor's right side is an outer edge.
        assert_eq!(
            uneven().travel(p(1910, 900), p(1930, 900)),
            Motion::Exited { side: Side::Right, at: p(1919, 900) }
        );
        assert_eq!(uneven().edge_at(p(1919, 900)), Some(Side::Right));
        assert_eq!(uneven().edge_at(p(1919, 100)), None);
    }

    #[test]
    fn normalised_coordinates_hit_the_exact_pixel() {
        let bounds = rect(-1920, 0, 2560, 1440);
        for x in bounds.left..bounds.right {
            let (nx, _) = bounds.normalise(p(x, 0));
            assert_eq!(((i64::from(nx) * 4480) / 65536) as i32 + bounds.left, x);
        }
    }

    #[test]
    fn rejects_hostile_screens() {
        assert!(!Screen { monitors: vec![] }.is_valid());
        assert!(!Screen { monitors: vec![rect(0, 0, 0, 10)] }.is_valid());
        assert!(!Screen { monitors: vec![rect(i32::MIN, 0, i32::MAX, 10)] }.is_valid());
    }
}
