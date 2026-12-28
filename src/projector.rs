//! Sends the picture of a monitor to another computer, and shows it there.
//!
//! Each picture has a connection of its own, so that it never holds up the
//! mouse and keyboard. The sender waits for the receiver to keep up: a slow
//! network means fewer updates, not older ones.
use crate::geometry::Rect;
use crate::net::{Outbox, Receiver};
use crate::pairing::printable;
use crate::platform::{Capture, Viewer};
use crate::protocol::{Message, PointerShape};
use crate::stage::Stage;
use crate::video::{is_valid_size, Encoder, Picture, Update};
use anyhow::{bail, ensure, Result};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Fits in one message, with room for what is around it.
const PART: usize = 60_000;
/// Updates on their way at the same time. The second one keeps the network
/// busy while the first is being drawn.
const MAX_WAITING: usize = 2;
/// How often the pointer is looked at.
const WAIT: Duration = Duration::from_millis(8);
/// More than the largest picture needs in the best quality.
const MAX_UPDATE: usize = 128 * 1024 * 1024;

/// Sends until `stop` is set or the connection ends. `input` gets the messages
/// that are not about the picture, and returns false if they are not expected.
pub fn send(
    capture: &mut dyn Capture,
    mut receiver: Receiver,
    outbox: &Outbox,
    stop: &AtomicBool,
    mut input: impl FnMut(Message) -> bool + Send,
) -> Result<()> {
    let shown = AtomicU64::new(0);
    let read = || -> Result<()> {
        let result = loop {
            match receiver.receive() {
                Ok(Message::ScreenShown(number)) => {
                    shown.fetch_max(number, Ordering::SeqCst);
                }
                Ok(Message::Pong(_)) => {}
                Ok(Message::Ping(sent)) => outbox.send(Message::Pong(sent)),
                Ok(Message::ScreenRefuse(reason)) => break Err(anyhow::anyhow!("{}", printable(&reason))),
                Ok(message) => {
                    if !input(message) {
                        break Err(anyhow::anyhow!("unexpected message"));
                    }
                }
                Err(error) => break Err(error),
            }
        };
        outbox.close();
        result
    };
    std::thread::scope(|scope| {
        let reader = scope.spawn(read);
        let result = send_updates(capture, outbox, &shown, stop);
        let was_stopped = stop.load(Ordering::SeqCst);
        outbox.close();
        let ended = reader.join().unwrap_or_else(|_| bail!("the connection failed"));
        if was_stopped { Ok(()) } else { result.and(ended) }
    })
}

fn send_updates(capture: &mut dyn Capture, outbox: &Outbox, shown: &AtomicU64, stop: &AtomicBool) -> Result<()> {
    let transfer = outbox.start_bulk();
    let mut size = (0, 0);
    let mut encoder = Encoder::new(1, 1);
    let mut image = Vec::new();
    let mut is_changed = false;
    let mut pointer = None;
    let mut sent = 0u64;
    let mut waiting: VecDeque<(u64, Instant)> = VecDeque::new();
    while !stop.load(Ordering::SeqCst) && !outbox.is_closed() {
        is_changed |= capture.next(WAIT, &mut image)?;
        if let Some(message) = capture.pointer_shape().and_then(|shape| shape.to_message()) {
            outbox.send(message);
        }
        let position = capture.pointer();
        if position != pointer {
            pointer = position;
            outbox.send(Message::ScreenPointer(position));
        }
        while let Some(&(_, at)) = waiting.front().filter(|(number, _)| *number <= shown.load(Ordering::SeqCst)) {
            encoder.delivered_in(at.elapsed());
            waiting.pop_front();
        }
        if waiting.len() >= MAX_WAITING || image.is_empty() || !(is_changed || encoder.is_settling()) {
            continue;
        }
        if capture.size() != size {
            size = capture.size();
            ensure!(is_valid_size(size.0, size.1), "this monitor is too large");
            encoder = Encoder::new(size.0, size.1);
            // In line with the updates, so that each one meets the right size.
            outbox.send_bulk(transfer, Message::ScreenSize { width: size.0, height: size.1 });
        }
        let now = Instant::now();
        let Some(update) = encoder.encode(is_changed.then_some(&image), now) else {
            is_changed = false;
            continue;
        };
        is_changed = false;
        let mut parts = update.chunks(PART).peekable();
        while let Some(part) = parts.next() {
            let message = Message::ScreenPart { data: part.to_vec(), last: parts.peek().is_none() };
            if !outbox.send_bulk(transfer, message) {
                return Ok(());
            }
        }
        sent += 1;
        waiting.push_back((sent, now));
    }
    Ok(())
}

/// Shows what arrives until the connection ends. `other` gets the messages that
/// are not about the picture, and returns false if they are not expected.
pub fn show(
    receiver: &mut Receiver,
    outbox: &Outbox,
    stage: &Mutex<Stage>,
    viewer: &dyn Viewer,
    mut other: impl FnMut(Message) -> bool,
) -> Result<()> {
    let mut data = Vec::new();
    let mut shown = 0u64;
    let mut size = (0, 0);
    loop {
        match receiver.receive()? {
            Message::ScreenSize { width, height } => {
                ensure!(is_valid_size(width, height), "invalid size");
                size = (width, height);
                data.clear();
                stage.lock().unwrap().picture = Picture::new(width, height);
                viewer.refresh(&[]);
            }
            Message::ScreenPart { data: part, last } => {
                ensure!(data.len() + part.len() <= MAX_UPDATE, "update too large");
                data.extend_from_slice(&part);
                if last {
                    // Decoded before the lock, so that drawing goes on meanwhile.
                    let update = Update::decode(&data, size.0, size.1)?;
                    data.clear();
                    let areas = stage.lock().unwrap().picture.apply(update);
                    viewer.refresh(&areas);
                    shown += 1;
                    outbox.send(Message::ScreenShown(shown));
                }
            }
            Message::ScreenPointer(position) => change_pointer(stage, viewer, |stage| stage.pointer = position),
            Message::ScreenPointerShape { width, height, data } => {
                let shape = PointerShape::from_message(width, height, &data)?;
                change_pointer(stage, viewer, |stage| stage.shape = shape);
            }
            Message::Ping(sent) => outbox.send(Message::Pong(sent)),
            Message::ScreenRefuse(reason) => bail!("{}", printable(&reason)),
            message => ensure!(other(message), "unexpected message"),
        }
    }
}

fn change_pointer(stage: &Mutex<Stage>, viewer: &dyn Viewer, change: impl FnOnce(&mut Stage)) {
    let mut stage = stage.lock().unwrap();
    let before = stage.pointer_area();
    change(&mut stage);
    let areas: Vec<Rect> = before.into_iter().chain(stage.pointer_area()).collect();
    drop(stage);
    // An empty list would mean the whole picture.
    if !areas.is_empty() {
        viewer.refresh(&areas);
    }
}
