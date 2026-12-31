//! Update proof only. Writes a signed registry holding one sample module and prints its root
//! key, for `moss-server install-module` to install from.
#[path = "../tests/common/mod.rs"]
mod common;

fn main() {
    let folder = std::env::args_os().nth(1).expect("registry folder");
    let keys = common::Keys::new();
    keys.write(folder.as_ref(), "1.0.0", 1, vec![]);
    println!("{}", common::Keys::public(&keys.root));
}
