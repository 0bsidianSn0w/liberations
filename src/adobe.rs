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
/// The reader software to be treated like. Adobe's servers only lend to versions that they know.
const SOFTWARE: &str = "9.3.58046";
const SYSTEM: &str = "Windows Vista";
const VERSION: &str = "2.0.1.78765";
