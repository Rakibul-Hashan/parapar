//! Turns a moving screen into small updates, and back into a picture.
//!
//! Only the parts that changed are sent, as JPEG images. While something moves
//! the quality follows the speed of the network; as soon as a part stands still
//! it is sent once more, nearly free of loss, so that text is always crisp.
//!
//! Pictures are rows of blue, green, red, unused bytes, from the top.
use crate::geometry::Rect;
use anyhow::{ensure, Context, Result};
use jpeg_encoder::{ColorType, SamplingFactor};
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

const PIXEL: usize = 4;
/// Changes are looked for in squares of this size.
const TILE: usize = 64;
/// Tiles next to each other share one image, up to this many.
const MAX_RUN: usize = 8;
/// Time without a change after which a tile is sent in high quality.
const SETTLE: Duration = Duration::from_millis(250);
/// High-quality tiles per update, so that they never hold up movement.
const MAX_SETTLED: usize = 96;
const FINE: u8 = 96;
const BEST: u8 = 88;
const WORST: u8 = 40;
/// Colours lose resolution below this quality, which hardly shows in motion.
const FULL_COLOR: u8 = 75;
/// An update that takes longer than this to arrive lowers the quality.
const SLOW: Duration = Duration::from_millis(90);
const FAST: Duration = Duration::from_millis(40);
pub const MAX_SIDE: u32 = 8192;

/// Part of a picture. Positions count from the top left.
#[derive(Serialize, Deserialize)]
struct Block {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
    jpeg: Vec<u8>,
}

pub fn is_valid_size(width: u32, height: u32) -> bool {
    (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height)
}

fn bytes(width: usize, height: usize) -> usize {
    width * height * PIXEL
}

/// How many threads to use for work on pictures.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from).clamp(1, 6)
}

/// Runs `work` for every item on a few threads and keeps the order.
fn in_parallel<T: Sync, R: Send>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = threads().min(items.len());
    if threads <= 1 {
        return items.iter().map(work).collect();
    }
    let share = items.len().div_ceil(threads);
    let work = &work;
    std::thread::scope(|scope| {
        let workers: Vec<_> = items
            .chunks(share)
            .map(|items| scope.spawn(move || items.iter().map(work).collect::<Vec<R>>()))
            .collect();
        workers.into_iter().flat_map(|worker| worker.join().expect("a worker does not panic")).collect()
    })
}

#[derive(Clone, Copy)]
enum Tile {
    /// Not sent yet.
    Unknown,
    /// Sent in reduced quality; last changed at this time.
    Rough(Instant),
    Fine,
}

pub struct Encoder {
    width: usize,
    height: usize,
    columns: usize,
    /// What the other side shows, apart from losses.
    sent: Vec<u8>,
    tiles: Vec<Tile>,
    quality: u8,
}

impl Encoder {
    pub fn new(width: u32, height: u32) -> Self {
        let (width, height) = (width as usize, height as usize);
        let columns = width.div_ceil(TILE);
        Self {
            width,
            height,
            columns,
            sent: vec![0; bytes(width, height)],
            tiles: vec![Tile::Unknown; columns * height.div_ceil(TILE)],
            quality: BEST,
        }
    }

    /// Adapts the quality to how long an update took to arrive.
    pub fn delivered_in(&mut self, time: Duration) {
        if time > SLOW {
            self.quality = self.quality.saturating_sub(8).max(WORST);
        } else if time < FAST {
            self.quality = (self.quality + 1).min(BEST);
        }
    }

    /// True if parts are waiting to be sent in high quality.
    pub fn is_settling(&self) -> bool {
        self.tiles.iter().any(|tile| matches!(tile, Tile::Rough(_)))
    }

    /// The update that brings the other side to `image`, or None if there is
    /// nothing to send. Pass None for `image` if it has not changed.
    pub fn encode(&mut self, image: Option<&[u8]>, now: Instant) -> Option<Vec<u8>> {
        let mut quality = vec![0u8; self.tiles.len()];
        if let Some(image) = image {
            assert_eq!(image.len(), self.sent.len(), "the picture has another size");
            for index in 0..self.tiles.len() {
                if matches!(self.tiles[index], Tile::Unknown) || self.differs(image, index) {
                    self.copy_tile(image, index);
                    self.tiles[index] = Tile::Rough(now);
                    quality[index] = self.quality;
                }
            }
        }
        let settled = self
            .tiles
            .iter_mut()
            .enumerate()
            .filter(|(_, tile)| matches!(tile, Tile::Rough(changed) if now.duration_since(*changed) >= SETTLE));
        for (index, tile) in settled.take(MAX_SETTLED) {
            *tile = Tile::Fine;
            quality[index] = FINE;
        }

        let blocks = in_parallel(&self.runs(&quality), |&(area, quality)| self.compress(area, quality));
        (!blocks.is_empty()).then(|| postcard::to_stdvec(&blocks).expect("blocks always serialise"))
    }

    fn tile_area(&self, index: usize) -> (usize, usize, usize, usize) {
        let (x, y) = (index % self.columns * TILE, index / self.columns * TILE);
        (x, y, TILE.min(self.width - x), TILE.min(self.height - y))
    }

    fn rows(&self, (x, y, width, height): (usize, usize, usize, usize)) -> impl Iterator<Item = std::ops::Range<usize>> {
        let stride = self.width * PIXEL;
        (y..y + height).map(move |row| {
            let start = row * stride + x * PIXEL;
            start..start + width * PIXEL
        })
    }

    fn differs(&self, image: &[u8], index: usize) -> bool {
        self.rows(self.tile_area(index)).any(|row| image[row.clone()] != self.sent[row])
    }

    fn copy_tile(&mut self, image: &[u8], index: usize) {
        for row in self.rows(self.tile_area(index)) {
            self.sent[row.clone()].copy_from_slice(&image[row]);
        }
    }

    /// Joins neighbouring tiles of the same quality.
    fn runs(&self, quality: &[u8]) -> Vec<(Rect, u8)> {
        let mut runs = Vec::new();
        for (line, tiles) in quality.chunks(self.columns).enumerate() {
            let mut column = 0;
            for run in tiles.chunk_by(|a, b| a == b) {
                for (number, part) in run.chunks(MAX_RUN).enumerate().filter(|(_, part)| part[0] != 0) {
                    let offset = column + number * MAX_RUN;
                    let area = Rect {
                        left: (offset * TILE) as i32,
                        top: (line * TILE) as i32,
                        right: ((offset + part.len()) * TILE).min(self.width) as i32,
                        bottom: ((line + 1) * TILE).min(self.height) as i32,
                    };
                    runs.push((area, part[0]));
                }
                column += run.len();
            }
        }
        runs
    }

    fn compress(&self, area: Rect, quality: u8) -> Block {
        let (x, y) = (area.left as usize, area.top as usize);
        let (width, height) = (area.width() as usize, area.height() as usize);
        let mut pixels = Vec::with_capacity(bytes(width, height));
        for row in self.rows((x, y, width, height)) {
            pixels.extend_from_slice(&self.sent[row]);
        }
        let (width, height) = (width as u16, height as u16);
        let mut jpeg = Vec::with_capacity(16 * 1024);
        let mut encoder = jpeg_encoder::Encoder::new(&mut jpeg, quality);
        encoder.set_sampling_factor(if quality >= FULL_COLOR { SamplingFactor::F_1_1 } else { SamplingFactor::F_2_2 });
        encoder.encode(&pixels, width, height, ColorType::Bgra).expect("the buffer has the right size");
        Block { x: x as u16, y: y as u16, width, height, jpeg }
    }
}

/// The picture on the receiving side.
#[derive(Default)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// A decoded update, ready to be put into the picture.
pub struct Update(Vec<(Rect, Vec<u8>)>);

impl Update {
    /// Checks and decodes an update for a picture of this size.
    pub fn decode(data: &[u8], width: u32, height: u32) -> Result<Self> {
        let blocks: Vec<Block> = postcard::from_bytes(data).context("damaged picture")?;
        for block in &blocks {
            let fits = |start: u16, length: u16, all: u32| length > 0 && u32::from(start) + u32::from(length) <= all;
            ensure!(fits(block.x, block.width, width) && fits(block.y, block.height, height), "damaged picture");
        }
        // Blocks may not overlap, so together they are never larger than the
        // picture. This keeps a broken sender from filling the memory.
        let total: u64 = blocks.iter().map(|b| u64::from(b.width) * u64::from(b.height)).sum();
        ensure!(total <= u64::from(width) * u64::from(height), "damaged picture");
        in_parallel(&blocks, decompress).into_iter().collect::<Result<_>>().map(Self)
    }
}

fn decompress(block: &Block) -> Result<(Rect, Vec<u8>)> {
    let (width, height) = (usize::from(block.width), usize::from(block.height));
    let options = DecoderOptions::default()
        .jpeg_set_out_colorspace(ColorSpace::BGRA)
        .set_max_width(width)
        .set_max_height(height);
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(&block.jpeg), options);
    let pixels = decoder.decode().map_err(|error| anyhow::anyhow!("damaged picture: {error:?}"))?;
    ensure!(pixels.len() == bytes(width, height), "damaged picture");
    let (left, top) = (i32::from(block.x), i32::from(block.y));
    Ok((Rect { left, top, right: left + width as i32, bottom: top + height as i32 }, pixels))
}

impl Picture {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, pixels: vec![0; bytes(width as usize, height as usize)] }
    }

    /// Returns the areas that changed. The update must be for this size.
    pub fn apply(&mut self, update: Update) -> Vec<Rect> {
        let stride = self.width as usize * PIXEL;
        for (area, pixels) in &update.0 {
            let row_size = area.width() as usize * PIXEL;
            for (row, line) in pixels.chunks_exact(row_size).enumerate() {
                let start = (area.top as usize + row) * stride + area.left as usize * PIXEL;
                self.pixels[start..start + row_size].copy_from_slice(line);
            }
        }
        update.0.into_iter().map(|(area, _)| area).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: u32 = 700;
    const HEIGHT: u32 = 200;

    fn gradient() -> Vec<u8> {
        (0..HEIGHT).flat_map(|y| (0..WIDTH).flat_map(move |x| [(x / 3) as u8, y as u8, 90, 0])).collect()
    }

    fn worst_error(a: &[u8], b: &[u8]) -> u8 {
        a.chunks(4).zip(b.chunks(4)).flat_map(|(a, b)| (0..3).map(move |i| a[i].abs_diff(b[i]))).max().unwrap()
    }

    fn show(picture: &mut Picture, update: &[u8]) -> Vec<Rect> {
        picture.apply(Update::decode(update, picture.width, picture.height).unwrap())
    }

    #[test]
    fn the_picture_arrives_and_is_refined_once() {
        let (mut encoder, mut picture) = (Encoder::new(WIDTH, HEIGHT), Picture::new(WIDTH, HEIGHT));
        let (image, start) = (gradient(), Instant::now());
        show(&mut picture, &encoder.encode(Some(&image), start).unwrap());
        assert!(worst_error(&image, &picture.pixels) < 24);
        assert!(encoder.is_settling() && encoder.encode(None, start).is_none());

        show(&mut picture, &encoder.encode(None, start + SETTLE).unwrap());
        assert!(worst_error(&image, &picture.pixels) <= 8);
        assert!(!encoder.is_settling());
        assert!(encoder.encode(Some(&image), start + SETTLE * 9).is_none());
    }

    #[test]
    fn only_changed_tiles_are_sent() {
        let (mut encoder, mut picture) = (Encoder::new(WIDTH, HEIGHT), Picture::new(WIDTH, HEIGHT));
        let (mut image, now) = (gradient(), Instant::now());
        show(&mut picture, &encoder.encode(Some(&image), now).unwrap());
        // The last pixel is in the narrow tile at the corner.
        let last = image.len() - 4;
        image[last..].copy_from_slice(&[255, 255, 255, 0]);
        let areas = show(&mut picture, &encoder.encode(Some(&image), now).unwrap());
        assert_eq!(areas, [Rect { left: 640, top: 192, right: 700, bottom: 200 }]);
    }

    #[test]
    fn slow_delivery_lowers_the_quality_and_fast_delivery_restores_it() {
        let image: Vec<u8> = (0..WIDTH * HEIGHT * 4).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let mut encoder = Encoder::new(WIDTH, HEIGHT);
        let good = encoder.encode(Some(&image), Instant::now()).unwrap().len();
        (0..10).for_each(|_| encoder.delivered_in(SLOW * 2));
        encoder.tiles.fill(Tile::Unknown);
        let poor = encoder.encode(Some(&image), Instant::now()).unwrap().len();
        assert!(poor * 2 < good, "{poor} of {good} bytes");
        (0..60).for_each(|_| encoder.delivered_in(FAST / 2));
        assert_eq!(encoder.quality, BEST);
    }

    #[test]
    fn damaged_updates_are_refused() {
        let mut encoder = Encoder::new(WIDTH, HEIGHT);
        let update = encoder.encode(Some(&gradient()), Instant::now()).unwrap();
        assert!(Update::decode(&update[..update.len() / 2], WIDTH, HEIGHT).is_err());
        assert!(Update::decode(&update, WIDTH - 1, HEIGHT).is_err());
        let block = |x, jpeg| Block { x, y: 0, width: 64, height: 64, jpeg };
        let update = postcard::to_stdvec(&vec![block(0, vec![1, 2, 3])]).unwrap();
        assert!(Update::decode(&update, WIDTH, HEIGHT).is_err());
        let update = postcard::to_stdvec(&vec![block(690, Vec::new())]).unwrap();
        assert!(Update::decode(&update, WIDTH, HEIGHT).is_err());
    }

    /// Run with `cargo test --release -- --ignored --nocapture speed`.
    #[test]
    #[ignore]
    fn speed() {
        let (width, height) = (1920, 1080);
        let frame = |step: u32| -> Vec<u8> {
            (0..height)
                .flat_map(|y: u32| (0..width).flat_map(move |x: u32| {
                    let v = (((x + step * 7) / 5) ^ (y / 3)) as u8;
                    [v, v.wrapping_mul(3), (x / 8) as u8, 0]
                }))
                .collect()
        };
        let (mut encoder, mut picture) = (Encoder::new(width, height), Picture::new(width, height));
        for step in 0..5 {
            let image = frame(step);
            let start = Instant::now();
            let update = encoder.encode(Some(&image), start).unwrap();
            let encoded = start.elapsed();
            show(&mut picture, &update);
            println!("{} KB, encode {encoded:?}, decode {:?}", update.len() / 1024, start.elapsed() - encoded);
        }
    }
}
