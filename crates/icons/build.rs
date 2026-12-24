//! An icon added to the folder is one the build does not know to look for:
//! without this it is left out until something else in the crate changes.
fn main() {
    println!("cargo:rerun-if-changed=assets");
}
