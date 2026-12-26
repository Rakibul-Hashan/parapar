//! Decides, for every local input event, whether it stays on this computer or
//! goes to a peer. Pure state machine: no I/O and no OS calls.
use crate::geometry::{Motion, Point, Screen, Side};
use crate::protocol::{Button, Key, Message};
use std::collections::{HashMap, HashSet};

/// Pixels from the edge at which the pointer lands after crossing. It must not
/// touch the edge, or the next event would send it straight back.
const ENTRY_INSET: i32 = 2;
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

pub type PeerId = u64;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Send(PeerId, Message),
    /// Hide the local pointer and hold it still while a peer is in control.
    Park,
    /// Show the local pointer again, at this position.
    Unpark(Point),
    Notice(String),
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

struct PeerScreen {
    id: PeerId,
    name: String,
    screen: Screen,
}

struct Remote {
    id: PeerId,
    side: Side,
    position: Point,
    /// Held on the peer; leaving now would drop what is being dragged.
    buttons: HashSet<Button>,
}

pub struct Router {
    local: Screen,
    peers: HashMap<Side, PeerScreen>,
    remote: Option<Remote>,
    last_local: Point,
    locked: bool,
    /// Keys and buttons whose press was delivered locally. Their release must
    /// be too, even if control has moved, or they would stick on this computer.
    local_keys: HashSet<(u16, bool)>,
    local_buttons: HashSet<Button>,
    modifiers: HashSet<u16>,
}

impl Router {
    pub fn new(local: Screen) -> Self {
        let last_local = local.monitors[0].center();
        Self {
            local,
            peers: HashMap::new(),
            remote: None,
            last_local,
            locked: false,
            local_keys: HashSet::new(),
            local_buttons: HashSet::new(),
            modifiers: HashSet::new(),
        }
    }

    pub fn set_local_screen(&mut self, screen: Screen) {
        self.local = screen;
    }

    pub fn is_remote(&self) -> bool {
        self.remote.is_some()
    }

    /// Registers a peer. Fails if a different computer already has that side.
    pub fn add_peer(&mut self, id: PeerId, name: &str, side: Side, screen: Screen) -> Result<Vec<Action>, String> {
        let mut actions = Vec::new();
        if let Some(existing) = self.peers.get(&side) {
            if existing.name != name {
                return Err(format!("the {side:?} side is already used by {}", existing.name));
            }
            // Same computer reconnecting before the old link timed out.
            actions = self.remove_peer(existing.id);
        }
        self.peers.insert(side, PeerScreen { id, name: name.to_owned(), screen });
        Ok(actions)
    }

    pub fn remove_peer(&mut self, id: PeerId) -> Vec<Action> {
        self.peers.retain(|_, peer| peer.id != id);
        match &self.remote {
            Some(remote) if remote.id == id => self.go_home(None),
            _ => Vec::new(),
        }
    }

    pub fn update_peer_screen(&mut self, id: PeerId, screen: Screen) {
        if let Some(peer) = self.peers.values_mut().find(|peer| peer.id == id) {
            peer.screen = screen;
            if let Some(remote) = self.remote.as_mut().filter(|remote| remote.id == id) {
                if peer.screen.monitor_at(remote.position).is_none() {
                    remote.position = peer.screen.monitors[0].center();
                }
            }
        }
    }

    /// Pointer moved on this computer to `p`.
    pub fn local_move(&mut self, p: Point) -> Outcome {
        self.last_local = p;
        if self.locked || !self.local_buttons.is_empty() || self.local.near_corner(p, CORNER_MARGIN) {
            return Outcome::default();
        }
        let Some(side) = self.local.edge_at(p).filter(|side| self.peers.contains_key(side)) else {
            return Outcome::default();
        };
        let fraction = self.local.fraction_along(side, p);
        Outcome::new(true, self.enter(side, fraction))
    }

    /// Pointer moved by (dx, dy) while a peer is in control.
    pub fn remote_move(&mut self, dx: i32, dy: i32) -> Outcome {
        let Some(remote) = self.remote.as_mut() else { return Outcome::default() };
        let Some(peer) = self.peers.get(&remote.side) else { return Outcome::default() };
        let target = Point {
            x: remote.position.x.saturating_add(dx),
            y: remote.position.y.saturating_add(dy),
        };
        let position = match peer.screen.travel(remote.position, target) {
            Motion::Exited { side, at } if side == remote.side.opposite() && !self.locked && remote.buttons.is_empty() => {
                let fraction = peer.screen.fraction_along(side, at);
                return Outcome::new(true, self.go_home(Some(fraction)));
            }
            Motion::Exited { at, .. } => at,
            Motion::Inside(point) => point,
        };
        remote.position = position;
        Outcome::new(true, vec![Action::Send(remote.id, Message::Move(position))])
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
        match &self.remote {
            Some(remote) => Outcome::new(true, vec![Action::Send(remote.id, Message::Wheel { dx, dy })]),
            None => Outcome::default(),
        }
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
        if down && self.hotkey_modifiers_held() {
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
        let side = match vk {
            VK_BACK => return Some(self.go_home(None)),
            VK_L => {
                self.locked = !self.locked;
                let state = if self.locked { "locked to the current screen" } else { "unlocked" };
                return Some(vec![Action::Notice(format!("Pointer {state}"))]);
            }
            VK_LEFT => Side::Left,
            VK_RIGHT => Side::Right,
            VK_UP => Side::Top,
            VK_DOWN => Side::Bottom,
            _ => return None,
        };
        match &self.remote {
            Some(remote) if remote.side.opposite() == side => Some(self.go_home(None)),
            None if self.peers.contains_key(&side) => Some(self.enter(side, 0.5)),
            _ => Some(Vec::new()),
        }
    }

    fn enter(&mut self, side: Side, fraction: f64) -> Vec<Action> {
        let peer = &self.peers[&side];
        let position = peer.screen.entry_point(side.opposite(), fraction, ENTRY_INSET);
        let actions = vec![
            Action::Park,
            Action::Send(peer.id, Message::Move(position)),
            Action::Notice(format!("Now controlling {}", peer.name)),
        ];
        self.remote = Some(Remote { id: peer.id, side, position, buttons: HashSet::new() });
        actions
    }

    /// `fraction` is where the pointer left the peer; without one it returns
    /// to where it was before the switch.
    fn go_home(&mut self, fraction: Option<f64>) -> Vec<Action> {
        let Some(remote) = self.remote.take() else { return Vec::new() };
        let fraction =
            fraction.unwrap_or_else(|| self.local.fraction_along(remote.side, self.last_local));
        let position = self.local.entry_point(remote.side, fraction, ENTRY_INSET);
        self.last_local = position;
        vec![
            Action::Send(remote.id, Message::Leave),
            Action::Unpark(position),
            Action::Notice("Back on this computer".into()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Rect;

    fn screen(width: i32, height: i32) -> Screen {
        Screen { monitors: vec![Rect { left: 0, top: 0, right: width, bottom: height }] }
    }
    fn p(x: i32, y: i32) -> Point {
        Point { x, y }
    }
    fn key(vk: u16) -> Key {
        Key { scan: vk, extended: false, vk }
    }
    fn router() -> Router {
        let mut router = Router::new(screen(1920, 1080));
        router.add_peer(1, "laptop", Side::Right, screen(1280, 720)).unwrap();
        router
    }
    fn hold_hotkey_modifiers(router: &mut Router) {
        for vk in [VK_CTRL[1], VK_ALT[1], VK_SHIFT[1]] {
            router.key(key(vk), true);
        }
    }

    #[test]
    fn crosses_at_the_matching_height_and_returns() {
        let mut router = router();
        let outcome = router.local_move(p(1919, 540));
        assert!(outcome.swallow);
        assert_eq!(outcome.actions[0], Action::Park);
        assert_eq!(outcome.actions[1], Action::Send(1, Message::Move(p(2, 360))));

        let outcome = router.remote_move(-50, 0);
        assert_eq!(outcome.actions[0], Action::Send(1, Message::Leave));
        assert_eq!(outcome.actions[1], Action::Unpark(p(1917, 540)));
        assert!(!router.local_move(p(1917, 540)).swallow, "must not bounce back");
    }

    #[test]
    fn edges_without_a_peer_and_corners_do_not_switch() {
        let mut router = router();
        assert!(!router.local_move(p(0, 540)).swallow);
        assert!(!router.local_move(p(1919, 3)).swallow);
        assert!(!router.is_remote());
    }

    #[test]
    fn far_edge_of_the_peer_stops_the_pointer() {
        let mut router = router();
        router.local_move(p(1919, 540));
        let outcome = router.remote_move(9000, 0);
        assert_eq!(outcome.actions, vec![Action::Send(1, Message::Move(p(1279, 360)))]);
    }

    #[test]
    fn does_not_switch_while_dragging() {
        let mut router = router();
        router.button(Button::Left, true);
        assert!(!router.local_move(p(1919, 540)).swallow);
        router.button(Button::Left, false);
        assert!(router.local_move(p(1919, 540)).swallow);

        router.button(Button::Left, true);
        router.remote_move(-500, 0);
        assert!(router.is_remote());
        router.button(Button::Left, false);
        router.remote_move(-500, 0);
        assert!(!router.is_remote());
    }

    #[test]
    fn key_held_across_a_switch_is_released_where_it_was_pressed() {
        let mut router = router();
        router.key(key(0x41), true);
        router.local_move(p(1919, 540));
        assert!(!router.key(key(0x41), false).swallow, "release belongs to the host");
        assert!(router.key(key(0x41), true).swallow, "next press belongs to the peer");
    }

    #[test]
    fn hotkeys_switch_and_return() {
        let mut router = router();
        hold_hotkey_modifiers(&mut router);
        assert!(router.key(key(VK_RIGHT), true).swallow);
        assert!(router.is_remote());
        router.key(key(VK_BACK), true);
        assert!(!router.is_remote());
        router.key(key(VK_LEFT), true);
        assert!(!router.is_remote(), "no peer on the left");
    }

    #[test]
    fn lock_keeps_the_pointer_on_one_screen() {
        let mut router = router();
        hold_hotkey_modifiers(&mut router);
        router.key(key(VK_L), true);
        assert!(!router.local_move(p(1919, 540)).swallow);
        router.key(key(VK_L), true);
        assert!(router.local_move(p(1919, 540)).swallow);
    }

    #[test]
    fn losing_the_active_peer_returns_control() {
        let mut router = router();
        router.local_move(p(1919, 540));
        let actions = router.remove_peer(1);
        assert!(actions.contains(&Action::Unpark(p(1917, 540))));
        assert!(!router.local_move(p(1919, 540)).swallow);
    }

    #[test]
    fn a_side_belongs_to_one_computer() {
        let mut router = router();
        assert!(router.add_peer(2, "other", Side::Right, screen(800, 600)).is_err());
        assert!(router.add_peer(3, "laptop", Side::Right, screen(800, 600)).is_ok());
    }
}
