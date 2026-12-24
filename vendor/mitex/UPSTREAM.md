# mitex

MiTeX, which writes LaTeX math as Typst's, copied from crates.io at 0.2.4 (https://github.com/mitex-rs/mitex, Apache-2.0). The root `Cargo.toml` `[patch]`es crates.io with this copy. Only this crate is here: the parser and the table of commands (`mitex-parser`, `mitex-spec`, `mitex-spec-gen`) are the registry's.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **The table given is the one the Typst is written by.** Upstream's `convert_inner` reads with the table it is given and writes with its own default one, so a command given a new name in a table of one's own came out under its old name. The product's (`spec` in `sekai-core/src/math.rs`) gives the symbols Typst renamed after MiTeX's table was written their new names; with an old one Typst sets nothing of the formula.
2. `Cargo.toml` has no bench and no dev-dependency.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the two back: `grep -rn "Studio addition" src` finds the first. If upstream writes with the table it is given, drop this copy and the `[patch]`.
