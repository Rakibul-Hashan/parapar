//! Decides, for every local input event, whether it stays on this computer or
//! goes to another one. Pure state machine: no I/O and no OS calls.
use crate::geometry::{Motion, Point, Screen, Side};
use crate::layout::{Layout, NodeId};
use crate::protocol::{Button, Key, Message};
use crate::settings::{Control, Modifier, Switching};
use std::collections::HashSet;
use std::time::{Duration, Instant};

const CORNER_MARGIN: i32 = 8;

const VK_SHIFT: [u16; 3] = [0x10, 0xA0, 0xA1];
const VK_CTRL: [u16; 3] = [0x11, 0xA2, 0xA3];
const VK_ALT: [u16; 3] = [0x12, 0xA4, 0xA5];
const VK_BACK: u16 = 0x08;
const VK_LEFT: u16 = 0x25;
const VK_UP: u16 = 0x26;
const VK_RIGHT: u16 = 0x27;
const VK_DOWN: u16 = 0x28;
const VK_L: u16 = 0x4C;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Send(NodeId, Message),
    /// Hide the local pointer and hold it still while another computer is controlled.
    Park,
    /// Show the local pointer again, at this position.
    Unpark(Point),
}

/// What the input hook should do with the event it just reported.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub swallow: bool,
    pub actions: Vec<Action>,
}

impl Outcome {
    fn new(swallow: bool, actions: Vec<Action>) -> Self {
        Self { swallow, actions }
    }
}

struct Remote {
    id: NodeId,
    position: Point,
    /// Held on the other computer; leaving now would drop what is being dragged.
    buttons: HashSet<Button>,
    /// Movement below one pixel, carried over to the next event.
    rest: (f32, f32),
}

pub struct Router {
    me: NodeId,
    pub layout: Layout,
    pub switching: Switching,
    pub control: Control,
    /// Keeps the pointer on the screen it is on.
    pub locked: bool,
    online: HashSet<NodeId>,
    /// These show a picture from here, so the pointer cannot go to them.
    monitors: HashSet<NodeId>,
    remote: Option<Remote>,
    last_local: Point,
    pushing: Option<(Side, Instant)>,
    /// Keys and buttons whose press was delivered locally. Their release must
    /// be too, even if control has moved, or they would stick on this computer.
    local_keys: HashSet<(u16, bool)>,
    local_buttons: HashSet<Button>,
    modifiers: HashSet<u16>,
}

impl Router {
    pub fn new(me: NodeId, layout: Layout, switching: Switching, control: Control) -> Self {
        Self {
            me,
            layout,
            switching,
            control,
            locked: false,
            online: HashSet::new(),
            monitors: HashSet::new(),
            remote: None,
            last_local: Point { x: 0, y: 0 },
            pushing: None,
            local_keys: HashSet::new(),
            local_buttons: HashSet::new(),
            modifiers: HashSet::new(),
        }
    }

    /// The computer being controlled, if it is not this one.
    pub fn controlling(&self) -> Option<NodeId> {
        self.remote.as_ref().map(|remote| remote.id)
    }

    pub fn is_online(&self, id: NodeId) -> bool {
        id == self.me || self.online.contains(&id)
    }

    pub fn set_online(&mut self, id: NodeId, online: bool) -> Vec<Action> {
        if online {
            self.online.insert(id);
            return Vec::new();
        }
        self.online.remove(&id);
        if self.controlling() == Some(id) { self.go_home() } else { Vec::new() }
    }

    /// Marks a computer as in use as a monitor of this one.
    pub fn set_monitor(&mut self, id: NodeId, is_monitor: bool) -> Vec<Action> {
        if !is_monitor {
            self.monitors.remove(&id);
            return Vec::new();
        }
        self.monitors.insert(id);
        if self.controlling() == Some(id) { self.go_home() } else { Vec::new() }
    }

    fn is_reachable(&self, id: NodeId) -> bool {
        self.is_online(id) && !self.monitors.contains(&id)
    }

    /// Call after `layout` changed: the pointer may now be off every screen.
    pub fn layout_changed(&mut self) {
        if let Some(remote) = &mut self.remote {
            if let Some(computer) = self.layout.get(remote.id) {
                if computer.screen.monitor_at(remote.position).is_none() {
                    remote.position = computer.screen.monitors[0].center();
                }
            }
        }
    }

    fn screen(&self, id: NodeId) -> Option<&Screen> {
        self.layout.get(id).map(|computer| &computer.screen)
    }

    fn cross(&self, from: NodeId, side: Side, at: Point) -> Option<(NodeId, Point)> {
        if self.locked || !self.switching.at_edges {
            return None;
        }
        let group: Option<&[u16]> = match self.switching.modifier {
            Modifier::None => None,
            Modifier::Ctrl => Some(&VK_CTRL),
            Modifier::Alt => Some(&VK_ALT),
            Modifier::Shift => Some(&VK_SHIFT),
        };
        if group.is_some_and(|group| !group.iter().any(|vk| self.modifiers.contains(vk))) {
            return None;
        }
        if self.switching.skip_corners && self.screen(from)?.near_corner(at, CORNER_MARGIN) {
            return None;
        }
        // An additional monitor is beyond this edge, not the end of the desk.
        if self.layout.cross(from, side, at, false, |id| self.is_online(id)).is_some_and(|(id, _)| !self.is_reachable(id)) {
            return None;
        }
        self.layout.cross(from, side, at, self.switching.wrap_around, |id| self.is_reachable(id))
    }

    /// True once the pointer has pushed against `side` for long enough.
    fn pushed_through(&mut self, side: Side, now: Instant) -> bool {
        let since = match self.pushing {
            Some((pushed, since)) if pushed == side => since,
            _ => now,
        };
        self.pushing = Some((side, since));
        now.duration_since(since) >= Duration::from_millis(self.switching.edge_delay_ms.into())
    }

    /// Pointer moved on this computer to `p`. `blocked` is asked only when a
    /// switch is about to happen.
    pub fn local_move(&mut self, p: Point, now: Instant, blocked: impl FnOnce() -> bool) -> Outcome {
        self.last_local = p;
        let target = self
            .local_buttons
            .is_empty()
            .then(|| self.screen(self.me)?.edge_at(p))
            .flatten()
            .and_then(|side| self.cross(self.me, side, p).map(|target| (side, target)));
        let Some((side, (id, position))) = target else {
            self.pushing = None;
            return Outcome::default();
        };
        if !self.pushed_through(side, now) || blocked() {
            return Outcome::default();
        }
        Outcome::new(true, self.enter(id, position))
    }

    /// Pointer moved by (dx, dy) while another computer is controlled.
    pub fn remote_move(&mut self, dx: i32, dy: i32, now: Instant) -> Outcome {
        let speed = self.control.pointer_speed;
        let Some(remote) = self.remote.as_mut() else { return Outcome::default() };
        let (x, y) = (dx as f32 * speed + remote.rest.0, dy as f32 * speed + remote.rest.1);
        remote.rest = (x.fract(), y.fract());
        let id = remote.id;
        let from = remote.position;
        let target =
            Point { x: from.x.saturating_add(x as i32), y: from.y.saturating_add(y as i32) };
        let free = remote.buttons.is_empty();

        let Some(screen) = self.screen(id) else { return Outcome::new(true, self.go_home()) };
        let position = match screen.travel(from, target) {
            Motion::Inside(point) => {
                self.pushing = None;
                point
            }
            Motion::Exited { side, at } => {
                if let Some((next, position)) = free.then(|| self.cross(id, side, at)).flatten() {
                    if self.pushed_through(side, now) {
                        let actions =
                            if next == self.me { self.return_to(position) } else { self.enter(next, position) };
                        return Outcome::new(true, actions);
                    }
                }
                at
            }
        };
        if let Some(remote) = self.remote.as_mut() {
            remote.position = position;
        }
        Outcome::new(true, vec![Action::Send(id, Message::Move(position))])
    }

    pub fn button(&mut self, button: Button, down: bool) -> Outcome {
        match &mut self.remote {
            Some(remote) => {
                if !down && self.local_buttons.remove(&button) {
                    return Outcome::default();
                }
                if down {
                    remote.buttons.insert(button);
                } else {
                    remote.buttons.remove(&button);
                }
                Outcome::new(true, vec![Action::Send(remote.id, Message::Button { button, down })])
            }
            None => {
                if down {
                    self.local_buttons.insert(button);
                } else {
                    self.local_buttons.remove(&button);
                }
                Outcome::default()
            }
        }
    }

    pub fn wheel(&self, dx: i16, dy: i16) -> Outcome {
        let Some(remote) = &self.remote else { return Outcome::default() };
        let sign = if self.control.invert_scroll { -1.0 } else { 1.0 };
        let scale = |v: i16| (f32::from(v) * self.control.scroll_speed * sign).round() as i16;
        Outcome::new(true, vec![Action::Send(remote.id, Message::Wheel { dx: scale(dx), dy: scale(dy) })])
    }

    pub fn key(&mut self, key: Key, down: bool) -> Outcome {
        // Scan codes above 0xFF mark the phantom Ctrl that Windows adds to AltGr.
        let is_modifier = [VK_SHIFT, VK_CTRL, VK_ALT].iter().any(|group| group.contains(&key.vk));
        if is_modifier && key.scan <= 0xFF {
            if down {
                self.modifiers.insert(key.vk);
            } else {
                self.modifiers.remove(&key.vk);
            }
        }
        if down && self.switching.hotkeys && self.hotkey_modifiers_held() {
            if let Some(actions) = self.hotkey(key.vk) {
                return Outcome::new(true, actions);
            }
        }
        let id = (if key.scan != 0 { key.scan } else { key.vk }, key.extended);
        match &self.remote {
            Some(remote) => {
                if !down && self.local_keys.remove(&id) {
                    return Outcome::default();
                }
                Outcome::new(true, vec![Action::Send(remote.id, Message::Key { key, down })])
            }
            None => {
                if down {
                    self.local_keys.insert(id);
                } else {
                    self.local_keys.remove(&id);
                }
                Outcome::default()
            }
        }
    }

    fn hotkey_modifiers_held(&self) -> bool {
        [VK_SHIFT, VK_CTRL, VK_ALT]
            .iter()
            .all(|group| group.iter().any(|vk| self.modifiers.contains(vk)))
    }

    fn hotkey(&mut self, vk: u16) -> Option<Vec<Action>> {
        let direction = match vk {
            VK_BACK => return Some(self.go_home()),
            VK_L => {
                self.locked = !self.locked;
                return Some(Vec::new());
            }
            VK_LEFT => (-1, 0),
            VK_RIGHT => (1, 0),
            VK_UP => (0, -1),
            VK_DOWN => (0, 1),
            _ => return None,
        };
        let current = self.controlling().unwrap_or(self.me);
        Some(match self.next_in_direction(current, direction) {
            Some(id) if id == self.me => self.go_home(),
            Some(id) => self.switch_to(id),
            None => Vec::new(),
        })
    }

    /// The nearest online computer that lies mostly in this direction.
    fn next_in_direction(&self, from: NodeId, (dx, dy): (i64, i64)) -> Option<NodeId> {
        let origin = self.layout.get(from)?.bounds().center();
        self.layout
            .computers
            .iter()
            .filter(|c| c.id != from && self.is_reachable(c.id))
            .filter_map(|c| {
                let center = c.bounds().center();
                let (x, y) = (i64::from(center.x - origin.x), i64::from(center.y - origin.y));
                let (along, across) = (x * dx + y * dy, (x * dy).abs() + (y * dx).abs());
                (along > 0 && along >= across).then_some((along + across, c.id))
            })
            .min()
            .map(|(_, id)| id)
    }

    /// Takes control of a computer directly, with the pointer in its middle.
    pub fn switch_to(&mut self, id: NodeId) -> Vec<Action> {
        if id == self.me {
            return self.go_home();
        }
        match self.screen(id) {
            Some(screen) if self.is_reachable(id) => {
                let position = screen.monitors[0].center();
                self.enter(id, position)
            }
            _ => Vec::new(),
        }
    }

    fn enter(&mut self, id: NodeId, position: Point) -> Vec<Action> {
        self.pushing = None;
        let previous = self.remote.replace(Remote { id, position, buttons: HashSet::new(), rest: (0.0, 0.0) });
        let first = match previous {
            Some(previous) => Action::Send(previous.id, Message::Leave),
            None => Action::Park,
        };
        vec![first, Action::Send(id, Message::Enter(position))]
    }

    /// Returns control to where the pointer was before it left.
    pub fn go_home(&mut self) -> Vec<Action> {
        // The pointer left through an edge; step away from it.
        let position = match self.screen(self.me).and_then(|s| s.monitor_at(self.last_local).copied()) {
            Some(m) => Point {
                x: self.last_local.x.clamp(m.left + CORNER_MARGIN, m.right - 1 - CORNER_MARGIN),
                y: self.last_local.y.clamp(m.top + CORNER_MARGIN, m.bottom - 1 - CORNER_MARGIN),
            },
            None => self.last_local,
        };
        self.return_to(position)
    }

    fn return_to(&mut self, position: Point) -> Vec<Action> {
        self.pushing = None;
        let Some(remote) = self.remote.take() else { return Vec::new() };
        self.last_local = position;
        vec![Action::Send(remote.id, Message::Leave), Action::Unpark(position)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    const ME: NodeId = 1;

    fn screen(width: i32, height: i32) -> Screen {
        Screen { monitors: vec![Rect { left: 0, top: 0, right: width, bottom: height }] }
    }
    fn p(x: i32, y: i32) -> Point {
        Point { x, y }
    }
    fn key(vk: u16) -> Key {
        Key { scan: vk, extended: false, vk }
    }
    /// Three computers in a row: this one, then 2, then 3.
    fn router() -> Router {
        let mut layout = Layout::default();
        layout.upsert(ME, "desk", &screen(1920, 1080));
        layout.upsert(2, "laptop", &screen(1280, 1080));
        layout.upsert(3, "tv", &screen(1000, 1080));
        let mut router = Router::new(ME, layout, Switching::default(), Control::default());
        router.set_online(2, true);
        router.set_online(3, true);
        router
    }
    fn local(router: &mut Router, x: i32, y: i32) -> Outcome {
        router.local_move(p(x, y), Instant::now(), || false)
    }
    fn remote(router: &mut Router, dx: i32) -> Outcome {
        router.remote_move(dx, 0, Instant::now())
    }
    fn hold_hotkey_modifiers(router: &mut Router) {
        for vk in [VK_CTRL[1], VK_ALT[1], VK_SHIFT[1]] {
            router.key(key(vk), true);
        }
    }

    #[test]
    fn passes_through_a_row_of_computers_and_back() {
        let mut router = router();
        let outcome = local(&mut router, 1919, 540);
        assert_eq!(outcome.actions, vec![Action::Park, Action::Send(2, Message::Enter(p(2, 540)))]);
        let outcome = remote(&mut router, 5000);
        assert_eq!(
            outcome.actions,
            vec![Action::Send(2, Message::Leave), Action::Send(3, Message::Enter(p(2, 540)))]
        );
        remote(&mut router, -50);
        assert_eq!(router.controlling(), Some(2));
        let outcome = remote(&mut router, -5000);
        assert_eq!(outcome.actions, vec![Action::Send(2, Message::Leave), Action::Unpark(p(1917, 540))]);
        assert!(!local(&mut router, 1917, 540).swallow, "must not bounce back");
    }

    #[test]
    fn a_computer_in_use_as_a_monitor_is_not_entered() {
        let mut router = router();
        router.switching.wrap_around = true;
        router.switch_to(2);
        assert!(matches!(router.set_monitor(2, true).last(), Some(Action::Unpark(_))));
        assert!(!local(&mut router, 1919, 540).swallow, "the pointer goes to the additional monitor");
        assert!(router.switch_to(2).is_empty());
        router.set_monitor(2, false);
        assert!(local(&mut router, 1919, 540).swallow);
    }

    #[test]
    fn free_edges_corners_and_full_screen_do_not_switch() {
        let mut router = router();
        assert!(!local(&mut router, 0, 540).swallow);
        assert!(!local(&mut router, 1919, 3).swallow);
        assert!(!router.local_move(p(1919, 540), Instant::now(), || true).swallow);
        assert_eq!(router.controlling(), None);
    }

    #[test]
    fn offline_computers_are_skipped() {
        let mut router = router();
        router.set_online(2, false);
        assert!(!local(&mut router, 1919, 540).swallow);
    }

    #[test]
    fn edge_delay_needs_a_sustained_push() {
        let mut router = router();
        router.switching.edge_delay_ms = 200;
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert!(!router.local_move(p(1919, 540), at(0), || false).swallow);
        assert!(!router.local_move(p(1900, 540), at(100), || false).swallow);
        assert!(!router.local_move(p(1919, 540), at(250), || false).swallow, "timer restarted");
        assert!(router.local_move(p(1919, 541), at(460), || false).swallow);
    }

    #[test]
    fn modifier_is_required_when_configured() {
        let mut router = router();
        router.switching.modifier = Modifier::Ctrl;
        assert!(!local(&mut router, 1919, 540).swallow);
        router.key(key(VK_CTRL[1]), true);
        assert!(local(&mut router, 1919, 540).swallow);
    }

    #[test]
    fn slow_pointer_speed_keeps_small_movements() {
        let mut router = router();
        router.control.pointer_speed = 0.25;
        local(&mut router, 1919, 540);
        for _ in 0..8 {
            remote(&mut router, 1);
        }
        let outcome = remote(&mut router, 0);
        assert_eq!(outcome.actions, vec![Action::Send(2, Message::Move(p(4, 540)))]);
    }

    #[test]
    fn does_not_switch_while_dragging() {
        let mut router = router();
        router.button(Button::Left, true);
        assert!(!local(&mut router, 1919, 540).swallow);
        router.button(Button::Left, false);
        assert!(local(&mut router, 1919, 540).swallow);

        router.button(Button::Left, true);
        remote(&mut router, -500);
        assert_eq!(router.controlling(), Some(2));
        router.button(Button::Left, false);
        remote(&mut router, -500);
        assert_eq!(router.controlling(), None);
    }

    #[test]
    fn key_held_across_a_switch_is_released_where_it_was_pressed() {
        let mut router = router();
        router.key(key(0x41), true);
        local(&mut router, 1919, 540);
        assert!(!router.key(key(0x41), false).swallow, "release belongs here");
        assert!(router.key(key(0x41), true).swallow, "next press belongs to the other computer");
    }

    #[test]
    fn hotkeys_step_through_the_row_and_return() {
        let mut router = router();
        hold_hotkey_modifiers(&mut router);
        router.key(key(VK_LEFT), true);
        assert_eq!(router.controlling(), None, "nothing on the left");
        router.key(key(VK_RIGHT), true);
        assert_eq!(router.controlling(), Some(2));
        router.key(key(VK_RIGHT), true);
        assert_eq!(router.controlling(), Some(3));
        router.key(key(VK_BACK), true);
        assert_eq!(router.controlling(), None);
        router.key(key(VK_L), true);
        assert!(!local(&mut router, 1919, 540).swallow, "locked");
    }

    #[test]
    fn losing_the_active_computer_returns_control() {
        let mut router = router();
        local(&mut router, 1919, 540);
        let actions = router.set_online(2, false);
        assert!(actions.contains(&Action::Unpark(p(1911, 540))), "{actions:?}");
        assert_eq!(router.controlling(), None);
    }
}
