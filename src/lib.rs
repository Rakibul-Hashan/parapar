//! Parapar core. Everything except `platform::windows` is OS-independent, so
//! the switching logic and the network layer can be tested without a desktop.
pub mod config;
pub mod geometry;
pub mod host;
pub mod net;
pub mod peer;
pub mod platform;
pub mod protocol;
pub mod router;
