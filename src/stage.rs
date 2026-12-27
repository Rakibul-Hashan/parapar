//! What a computer shows while another one uses it as a monitor, and how that
//! is drawn to fit its own screen.
use crate::geometry::{Point, Rect};
use crate::protocol::PointerShape;
use crate::video::Picture;

const PIXEL: usize = 4;
/// Fractions of a pixel are counted in steps of 1/256.
const ONE: i64 = 256;

/// Whoever changes it calls `Viewer::refresh` after.
#[derive(Default)]
pub struct Stage {
    pub picture: Picture,
    /// Top left corner of the pointer's shape, in the picture.
    pub pointer: Option<Point>,
    pub shape: PointerShape,
}

impl Stage {
    /// The part of the picture that the pointer covers.
    pub fn pointer_area(&self) -> Option<Rect> {
        let Point { x, y } = self.pointer?;
        let (width, height) = (i32::from(self.shape.width), i32::from(self.shape.height));
        let area = Rect { left: x, top: y, right: x.saturating_add(width), bottom: y.saturating_add(height) };
        area.is_valid().then_some(area)
    }

    /// Where the picture goes in a window of this size: as large as possible,
    /// in its own proportions and in the middle.
    pub fn placement(&self, width: i32, height: i32) -> Option<Placement> {
        let source = (i64::from(self.picture.width), i64::from(self.picture.height));
        if source.0 == 0 || source.1 == 0 || width <= 0 || height <= 0 {
            return None;
        }
        let window = (i64::from(width), i64::from(height));
        let size = if window.0 * source.1 <= window.1 * source.0 {
            (window.0, (window.0 * source.1 / source.0).max(1))
        } else {
            ((window.1 * source.0 / source.1).max(1), window.1)
        };
        let corner = ((window.0 - size.0) / 2, (window.1 - size.1) / 2);
        let area = Rect {
            left: corner.0 as i32,
            top: corner.1 as i32,
            right: (corner.0 + size.0) as i32,
            bottom: (corner.1 + size.1) as i32,
        };
        Some(Placement { source, area })
    }

    /// Draws `area` of a window. `target` has the same format as a picture.
    pub fn draw(&self, target: &mut [u8], width: i32, height: i32, area: Rect) {
        let window = Rect { left: 0, top: 0, right: width, bottom: height };
        let Some(area) = intersect(area, window) else { return };
        let stride = width as usize * PIXEL;
        let line = |y: i32, left: i32, right: i32| {
            let start = y as usize * stride;
            start + left as usize * PIXEL..start + right as usize * PIXEL
        };
        let placement = self.placement(width, height);
        let inner = placement.as_ref().and_then(|placement| intersect(area, placement.area));
        for y in area.top..area.bottom {
            match inner {
                Some(inner) if y >= inner.top && y < inner.bottom => {
                    target[line(y, area.left, inner.left)].fill(0);
                    target[line(y, inner.right, area.right)].fill(0);
                }
                _ => target[line(y, area.left, area.right)].fill(0),
            }
        }
        let (Some(placement), Some(inner)) = (placement, inner) else { return };
        for y in inner.top..inner.bottom {
            self.draw_line(&placement, &mut target[line(y, inner.left, inner.right)], inner.left, y);
        }
        let covered = self.pointer_area().and_then(|pointer| intersect(placement.in_window(pointer), inner));
        if let Some(covered) = covered {
            for y in covered.top..covered.bottom {
                self.draw_pointer(&placement, &mut target[line(y, covered.left, covered.right)], covered.left, y);
            }
        }
    }

    fn draw_line(&self, placement: &Placement, target: &mut [u8], left: i32, y: i32) {
        let stride = self.picture.width as usize * PIXEL;
        let row = |y: usize| &self.picture.pixels[y * stride..(y + 1) * stride];
        if placement.is_exact() {
            let start = (left - placement.area.left) as usize * PIXEL;
            target.copy_from_slice(&row((y - placement.area.top) as usize)[start..start + target.len()]);
            return;
        }
        // Each pixel mixes the four nearest ones. Which ones depends only on its
        // position, so parts that are drawn separately fit together.
        let (y0, y1, down) = nearest(y - placement.area.top, placement.area.height(), placement.source.1);
        let (upper, lower) = (row(y0), row(y1));
        for (pixel, x) in target.as_chunks_mut::<PIXEL>().0.iter_mut().zip(left - placement.area.left..) {
            let (x0, x1, across) = nearest(x, placement.area.width(), placement.source.0);
            for (channel, value) in pixel.iter_mut().enumerate().take(3) {
                let mix = |row: &[u8]| {
                    let (a, b) = (u32::from(row[x0 * PIXEL + channel]), u32::from(row[x1 * PIXEL + channel]));
                    a * (256 - across) + b * across
                };
                *value = ((mix(upper) * (256 - down) + mix(lower) * down) >> 16) as u8;
            }
        }
    }

    fn draw_pointer(&self, placement: &Placement, target: &mut [u8], left: i32, y: i32) {
        let Some(Point { x: from_x, y: from_y }) = self.pointer else { return };
        let (width, height) = (i32::from(self.shape.width), i32::from(self.shape.height));
        let source_y = placement.source_y(y) - from_y;
        if !(0..height).contains(&source_y) {
            return;
        }
        for (pixel, x) in target.as_chunks_mut::<PIXEL>().0.iter_mut().zip(left..) {
            let source_x = placement.source_x(x) - from_x;
            if !(0..width).contains(&source_x) {
                continue;
            }
            let start = (source_y * width + source_x) as usize * PIXEL;
            let shape = &self.shape.pixels[start..start + PIXEL];
            let rest = 255 - u32::from(shape[3]);
            for (value, over) in pixel.iter_mut().zip(&shape[..3]) {
                *value = (u32::from(*over) + u32::from(*value) * rest / 255).min(255) as u8;
            }
        }
    }
}

/// The two source pixels around the centre of a target pixel, and how much of
/// the second one is mixed in, out of 256.
fn nearest(at: i32, size: i32, source: i64) -> (usize, usize, u32) {
    let center = (2 * i64::from(at) + 1) * source * ONE / (2 * i64::from(size)) - ONE / 2;
    let center = center.clamp(0, (source - 1) * ONE);
    let first = center / ONE;
    (first as usize, (first + 1).min(source - 1) as usize, (center % ONE) as u32)
}

/// How a picture is fitted into a window.
pub struct Placement {
    source: (i64, i64),
    area: Rect,
}

impl Placement {
    fn is_exact(&self) -> bool {
        self.source == (i64::from(self.area.width()), i64::from(self.area.height()))
    }

    fn source_x(&self, x: i32) -> i32 {
        (i64::from(x - self.area.left) * self.source.0).div_euclid(i64::from(self.area.width())) as i32
    }

    fn source_y(&self, y: i32) -> i32 {
        (i64::from(y - self.area.top) * self.source.1).div_euclid(i64::from(self.area.height())) as i32
    }

    /// The point of the picture that is shown at this point of the window. It
    /// can be outside of the picture.
    pub fn in_picture(&self, point: Point) -> Point {
        Point { x: self.source_x(point.x), y: self.source_y(point.y) }
    }

    /// The part of the window that shows this part of the picture. A changed
    /// pixel also affects its neighbours when the picture is scaled.
    pub fn in_window(&self, part: Rect) -> Rect {
        let margin = if self.is_exact() { 0 } else { 1 };
        let scale = |v: i32, size: i32, source: i64, up: bool| {
            let product = i64::from(v) * i64::from(size);
            let scaled = if up { -(-product).div_euclid(source) } else { product.div_euclid(source) };
            scaled.clamp(-1_000_000, 1_000_000) as i32
        };
        let (width, height) = (self.area.width(), self.area.height());
        Rect {
            left: self.area.left + scale(part.left - margin, width, self.source.0, false),
            top: self.area.top + scale(part.top - margin, height, self.source.1, false),
            right: self.area.left + scale(part.right + margin, width, self.source.0, true),
            bottom: self.area.top + scale(part.bottom + margin, height, self.source.1, true),
        }
    }
}

fn intersect(a: Rect, b: Rect) -> Option<Rect> {
    a.overlaps(&b).then(|| Rect {
        left: a.left.max(b.left),
        top: a.top.max(b.top),
        right: a.right.min(b.right),
        bottom: a.bottom.min(b.bottom),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(width: u32, height: u32) -> Stage {
        let mut picture = Picture::new(width, height);
        for (index, pixel) in picture.pixels.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (x, y) = (index as u32 % width, index as u32 / width);
            pixel.copy_from_slice(&[(x * 7) as u8, (y * 11) as u8, 200, 0]);
        }
        let shape = PointerShape { width: 3, height: 3, pixels: [10, 20, 30, 255].repeat(9) };
        Stage { picture, pointer: Some(Point { x: -1, y: 5 }), shape }
    }

    fn whole(width: i32, height: i32) -> Rect {
        Rect { left: 0, top: 0, right: width, bottom: height }
    }

    #[test]
    fn a_picture_of_the_same_size_is_copied_with_the_pointer_on_top() {
        let stage = stage(40, 30);
        let mut target = vec![1; 40 * 30 * 4];
        stage.draw(&mut target, 40, 30, whole(40, 30));
        let at = |x: usize, y: usize| target[(y * 40 + x) * 4..][..3].to_vec();
        assert_eq!(at(1, 5), [10, 20, 30]);
        assert_eq!(at(2, 5), [14, 55, 200]);
        assert_eq!(at(39, 29), [(39 * 7) as u8, (29 * 11u32) as u8, 200]);
    }

    #[test]
    fn other_sizes_keep_their_proportions() {
        let stage = stage(40, 30);
        let mut target = vec![1; 100 * 60 * 4];
        stage.draw(&mut target, 100, 60, whole(100, 60));
        assert_eq!(stage.placement(100, 60).unwrap().area, Rect { left: 10, top: 0, right: 90, bottom: 60 });
        assert_eq!(target[(30 * 100 + 9) * 4 + 2], 0, "black beside the picture");
        assert_eq!(target[(30 * 100 + 10) * 4 + 2], 200);
        assert!(stage.placement(0, 60).is_none() && Stage::default().placement(10, 10).is_none());
    }

    #[test]
    fn redrawing_what_changed_gives_the_same_as_redrawing_everything() {
        for (width, height) in [(40, 30), (97, 61), (23, 50)] {
            let mut stage = stage(40, 30);
            let size = (width * height * 4) as usize;
            let mut target = vec![0; size];
            stage.draw(&mut target, width, height, whole(width, height));
            let part = Rect { left: 13, top: 9, right: 21, bottom: 17 };
            for y in 9..17 {
                stage.picture.pixels[(y * 40 + 13) * 4..(y * 40 + 21) * 4].fill(77);
            }
            let before = stage.pointer_area().unwrap();
            stage.pointer = Some(Point { x: 30, y: 28 });
            let placement = stage.placement(width, height).unwrap();
            for part in [part, before, stage.pointer_area().unwrap()] {
                stage.draw(&mut target, width, height, placement.in_window(part));
            }
            let mut fresh = vec![0; size];
            stage.draw(&mut fresh, width, height, whole(width, height));
            assert!(target == fresh, "{width}x{height}");
        }
    }
}
