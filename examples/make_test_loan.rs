//! Makes a pretend loan and the key that opens it, for trying out the KOReader plugin.
//! `cargo run --example make_test_loan -- HOME LOAN SECONDS_LEFT`

#[path = "../tests/common/mod.rs"]
mod common;

use liberations::identity::Identity;
use std::{
    env,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

fn main() {
    let args: Vec<_> = env::args().skip(1).collect();
    let [home, file, left] = args.as_slice() else {
        panic!("HOME LOAN SECONDS_LEFT")
    };
    let home = Path::new(home);
    let me = Identity::load(home).unwrap_or_else(|_| {
        let me = common::identity();
        me.save(home).unwrap();
        me
    });
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64;
    common::loan(Path::new(file), &me, now + left.parse::<i64>().unwrap());
}
