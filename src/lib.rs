//! Opens library loans for as long as they last.
//!
//! A `.loan` file is the book exactly as the library's server sent it, still encrypted. Unlocking
//! makes a copy in memory for the reader, and never one on the Kindle's storage.

pub mod adobe;
pub mod borrowbox;
pub mod cards;
pub mod clock;
pub mod epub;
pub mod error;
pub mod identity;
pub mod library;
pub mod net;
pub mod ram;
pub mod rights;
pub mod shelf;
pub mod unlock;

pub use error::{Error, Result};
