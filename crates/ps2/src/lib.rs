//! Klawiatura PS/2 dla smart terminala.
//!
//! Przerwanie od zegara klawiatury składa bity w bajty (`hw`) i wkłada je do
//! kolejki [`ByteQueue`]. Pętla główna wyjmuje bajty i przekazuje je do
//! [`Keyboard`], który zwraca klawisze w postaci zrozumiałej dla `term-core`.

#![no_std]

#[cfg(test)]
extern crate std;

mod keyboard;
mod queue;

#[cfg(feature = "hw")]
pub mod hw;

pub use keyboard::{KeyInput, Keyboard, Layout};
pub use queue::ByteQueue;
