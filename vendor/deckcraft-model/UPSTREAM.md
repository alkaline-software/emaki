# deckcraft-model

What a deck is: its slides, its masters, its shapes. Copied from DeckCraft (https://github.com/storytold/deckcraft, `crates/model`, MIT or Apache-2.0) at `0ec0cc5e815caea982a7deec51bc437f3ba187ad`. The root `Cargo.toml` `[patch]`es that repository with this copy.

## Changes

Each is marked `(Studio addition.)` where it is made.

1. **A clip says whether it is a narration and whether it is silent** (`MediaClip::narration`, `mute`), as the file does: a show without narrations leaves it out.
2. **A transition's sound goes on until the next one, or stops the one before** (`Transition::sound_loop`, `sound_stop`).
3. **A picture's temperature and its artistic effect** (`PictureAdjust::temperature`, `artistic`), and the picture with all of it done to it (`PictureFill::baked`), which is what PowerPoint draws; the picture as it came is `media`.
4. **A file that asks to be opened to be read** (`ShowSettings::read_only`), which stands beside the show's settings in the file.
5. **A cell's bevel** (`Cell::bevel`): its preset and its width.
6. `Cargo.toml` names the other crates by the repository and its revision, where upstream's names them by their place in the workspace.

## Taking a newer one

Copy the new crate's `src/` and `Cargo.toml` over this and put the changes back (`grep -rn "Studio" .` finds each), with the new revision here, in this `Cargo.toml` and in the root's.
