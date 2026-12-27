# gridcraft-core

What the workbook engine's other crates rest on: addresses, values, errors and dates, copied from GridCraft (https://github.com/storytold/gridcraft, `crates/core`, MIT or Apache-2.0) at `b3acae6b7782ea236d0fb87a0121fd1ba2e14c2b`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` or `(Studio change.)` where it is made.

1. **The clock is that of the place the machine is in** (`unix_now_ms` in `date.rs`), where upstream's is UTC's: `TODAY()`, `NOW()`, a rule for this week, a filter for today and the year of a date typed without one go by it. In Shanghai `TODAY()` was yesterday until eight in the morning.
2. `Cargo.toml` names its dependencies by version, where upstream's names them by its workspace, and takes `chrono`, which every product has.

## Taking a newer one

Copy the new crate's `src/` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here and in the root's `Cargo.toml`.
