//! Parapar core. Everything except `platform::windows` is OS-independent, so
//! switching, networking and clipboard logic can be tested without a desktop.
pub mod clipboard;
pub mod engine;
pub mod geometry;
pub mod internet;
pub mod knock;
pub mod layout;
pub mod net;
pub mod pairing;
pub mod platform;
pub mod projector;
pub mod protocol;
pub mod remote;
pub mod router;
pub mod scan;
pub mod settings;
pub mod stage;
pub mod update;
pub mod video;
