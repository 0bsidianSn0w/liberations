//! Adobe's ADEPT protocol, which libraries lend books through.
//!
//! The Kindle is registered once, without a name or an account. Each loan then comes as a small
//! `.acsm` file, which is exchanged for the book itself, locked to this Kindle.

mod fulfil;
mod message;
mod register;

pub use fulfil::{fetch, give_back};
pub use register::register;

const SERVICE: &str = "https://adeactivate.adobe.com/adept";
/// How the app introduces itself. Adobe's servers don't mind that they haven't heard of it.
const SOFTWARE: &str = env!("CARGO_PKG_VERSION");
const SYSTEM: &str = "Linux";
const VERSION: &str = concat!("Liberations ", env!("CARGO_PKG_VERSION"));
