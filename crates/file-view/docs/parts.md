# What Word, Excel and PowerPoint share

`src/parts/` has what the three have in common: icons, equations for Excel and PowerPoint, diagrams, 3D models, a picture's background taken out, a thesaurus and an accessibility check. A module there knows no kind of document. It gives its host tools for the ribbon, an entity to draw, events, and a `Piece`: XML, the parts that XML names, and a picture to show.

`cargo run --locked -p file-view --example parts` has each of them on a page with no document behind it. `examples/parts.rs` is also the shortest whole host: every step below is in it.

## What each has

| Part | Module | Tool on Insert or Review | Page of the thing in hand |
|---|---|---|---|
| Icons | `icons` | `icons::INSERT` | `icons::PAGE`, tools from `icons::tools` |
| Equation | `equation` | `equation::INSERT` | `equation::page(now)` |
| Diagram | `diagram` | `diagram::INSERT` | `diagram::page(now)` |
| 3D model | `model3d` | `model3d::INSERT` | `model3d::PAGE`, `model3d::page()` |
| Background removal | `cutout` | on the picture's page, `cutout::tools(cut)` | `cutout::page(keeps, marks)` while it is worked on |
| Thesaurus | `thesaurus` | `thesaurus::REVIEW` | |
| Accessibility | `access` | `access::REVIEW` | |
| Spelling | `spell` | `spell::REVIEW` | |
| Translation | `translate` | `translate::REVIEW`, where `translate::ready()` | |
| Screenshot | `screen` | `screen::rows()`, under the tool that inserts a picture | |

- **Icons.** 1,314 line icons, 277 of them filled too, in 26 groups, from Kubai 0.31.1 (MIT). They are the studio's own set, its license lets a person give a document with them to anyone, and all of them are 195 KB in the binary, so nothing is fetched. An icon goes in as an SVG with a PNG beside it, as Office writes one.
- **Equations.** Word's engine and Word's page of tools, in a text box: `a14:m` with OMML, and a picture for a program that has no equations.
- **Diagrams.** 88 layouts in Office's eight groups, 38 colorings, 5 styles, a text pane. Read and written as Office's data, layout, style, colors and drawing parts. One that is not changed keeps its parts byte for byte. One with a layout not drawn here is shown by the nearest and keeps its own layout part when it is changed; Office then draws it again as it opens.
- **3D models.** `.glb`, `.obj` and `.stl` on every system; `.usdz`, `.usdc`, `.usda`, `.dae`, `.ply` and `.abc` on a Mac, through Model I/O. Turned with the pointer, 14 ready views, drawn in Rust.
- **Background removal.** What stands in front is found by Vision, on a Mac; on another system the marks alone say it. The result is a PNG that keeps the whole picture under its clear parts, with the marks beside it, so it can be opened again, changed and reset.
- **Thesaurus.** The Mac's own, in English and Chinese. `thesaurus::has(language)` says whether there is one: where there is none, no tool.
- **Accessibility.** Nine rules over what the host says is in its document.

## A piece

```rust
pub struct Piece { xml: String, parts: Vec<Part>, picture: Arc<Vec<u8>>, size: (f32, f32), fallback: Option<String> }
```

A piece is made for a `Frame`:

```rust
Frame { home, id, name, alt, at, size }
```

- `home`: `Home::Slide` (elements in `p:`), `Home::Sheet` (`xdr:`) or `Home::Page` (an `a:graphic` for a `wp:inline`).
- `id`: the shape's number among the others of its slide, sheet or document.
- `at`, `size`: points. On a sheet and on a page the place is written by the engine, and `at` may be `(0., 0.)`.
- `alt`: the words for who cannot see it. An equation gives them itself (`Equation::said`).

`Theme { colors, heads, words }` has the document's twelve colors in the order of `parts::SLOTS` (`0xRRGGBB`) and its two faces. Every host makes one from its document's theme.

`parts/take.rs` puts a piece into each engine's document and reads it back. No host writes a relationship or a content type itself.

### On a sheet

1. Inside the workbook's own way of changing a sheet, so that it is one step to undo: `book.change("Icons", |wb| ...)` with `Arc::make_mut(&mut wb.sheets[ix])`.
2. Take `id`, one more than the largest of `sheet.images`, `sheet.charts` and `sheet.shapes`, and an `Anchor` with the size of the piece in the sheet's units.
3. `take::sheet(sheet, piece, anchor, id)`. The same call with an `id` that is there puts the new piece in the old one's place.
4. Draw it: the sheet's shape of that `id` is one the engine does not draw (`gridcraft_xlsx::is_stranger`). The host draws the picture there (see Drawing) and lets it be chosen, moved and sized by its `anchor`. `sheet/objects.rs` leaves strangers out today; one that `take::sheet_xml` gives something of here is let in.
5. `take::sheet_drop(sheet, id)` takes it off, with its parts.

After the file is opened again an icon and a cut-out picture are in `sheet.images`, and an equation, a diagram and a model are strangers. `take::sheet_xml(sheet, id)` has the XML of all of them.

### On a slide

1. Inside `session.edit(|deck, sel| ...)`.
2. `let xml = take::slide(&piece, &mut |name, kind, bytes| deck.add_media(name, kind, bytes).0);`
3. `let preview = deck.add_media("preview.png", "image/png", piece.picture.to_vec());`
4. Push `Shape { id: ShapeId(deck.alloc_id()), name, xfrm: Some(x), kind: ShapeKind::Opaque { xml, preview: Some(preview), label }, ..Default::default() }`. The engine draws the preview. A piece changed takes the place of the shape's `kind`, both `xml` and `preview`.

The names in that XML (`studio:<number>:<kind>`) are the ones the deck's writer already gives relationships to. A diagram's parts name one another too, which `deck/keep.rs` has to follow: `naming_part`, in the patch that came with this.

An icon and a cut-out picture may go in as a picture instead, with the engine's own command, where the deck keeps an SVG beside a picture.

A diagram is put in without the studio's layout, style and colors, their ids naming no part (`thin` in `deck/things.rs`): PowerPoint has its own of each by the id in the data, and lays the diagram out by it.

After the file is opened again the engine reads an icon as a picture, a diagram as a group of shapes and a model as its picture. What they are is in the slide's own XML, which the deck's `Base` has: `icons::svg_of`, `Source::of`, `Model::read` on the element of the shape's `id`, with the parts of the package. The deck keeps them as they were for as long as the shape is only moved or sized.

### On a page

1. In one step to undo: `session.checkpoint(label)`.
2. `let object = take::page(&mut session.doc, piece, alt)`.
3. `session.doc.insert_object(&at, object, &props)` at the caret, and the caret after it.

The object is an `InlineObject::Graphic`, drawn as its picture. `word/things.rs` (`object`) goes on from there: the object is written in a document of its own, read again and taken over, so an icon is a picture with its SVG, a diagram a graphic with its parts, one made shapes a group, and a 3D model a picture with the model beside it (`Float::other`), its run an `mc:AlternateContent` with a drawing in each branch. A diagram goes into a document without the studio's layout, style and colors: Word draws by what the file has of them and never by the drawing, and has its own of each.

After the file is opened again a diagram is a `Graphic` with a `source`: `take::page_part(doc, source, id)` gives its parts.

## Taking one in

Every part is taken in by the same steps.

1. **Make its entity** with the view: `cx.new(|cx| IconsCard::new(window, cx))`. `cx.observe` it with `cx.notify()`, and `cx.subscribe_in` to its event.
2. **Implement its trait**, where it has one, to give the entity: `equation::Writes`, `diagram::Draws`, `cutout::Cuts`, `model3d::Turns`.
3. **Put its tool** on the page of the ribbon with `call(id, X::INSERT.0, X::INSERT.1, ...)`. A card opens under its tool: `let under = self.anchors.borrow().get(id)`. The same press closes it.
4. **Give its page** in `Ribbon::sets` for the thing in hand, and its name in `Ribbon::thing` and `THINGS`.
5. **Send its commands** in `Ribbon::command`: where `equation::owns(cmd)`, to `EquationView::run`, and so with each.
6. **Draw its entity**: a card as a child of the view's root, over everything (`.child(self.icons.clone())`). What stands in the document stands in the thing's own box.
7. **Name its scrollers** in `render`, after `scrollers.begin()`: `self.icons.read(cx).name(&self.scrollers)`. Without it the wheel does nothing there.
8. **Its keys** come with `parts::key_bindings()`, once for the whole app (`host::key_bindings`).

`sets` has no window and no `cx`. What a page needs from an entity is read in `render` and kept in the view: `equation.read(cx).now()` is an `Rc<Cell<Now>>` for this, kept once.

### Icons

- Open: `icons.update(cx, |i, cx| i.open(under, window, cx))`.
- `IconsPicked { icons }` has a list of `(&Icon, Look)`, all of those chosen. For each: `icon.piece(look, &Colors::default(), &theme, &frame)`. A size of 72 by 72 points, each a little to the side of the last.
- In hand: a picture is an icon where `icons::svg_of(xml)` gives the id of its SVG. Then the page is `icons::PAGE` with `icons::tools(fill, line)`, whose two presses are the host's: open its `Picker` with `parts::palette(&theme, now, none)`, `now` from `icons::colors_of(&svg)`.
- A color chosen: `parts::painted(&key)`, then `icons::recolored(&svg, &Colors { fill, line }, &theme)`, with `None` for the one that stays, then `icons::piece_of(&svg, &frame)` in the old one's place. It works on an SVG of any program.

### Equation

- New: put a box in with `Equation { size, ..Default::default() }`, 200 by 48 points, and open it at once.
- Open: `view.open(&equation, wide, ink, window, cx)`. `wide` is the most the box may take, in points; `ink` is `0xRRGGBB`.
- While `view.is_out()`, draw the entity in the box in the place of the picture, 7.2 points from its left and 3.6 from its top, less 2 of its own, and `view.set_zoom(zoom)` before.
- `EquationEvent::Changed`: `view.measured()` is its size; the box is that and 14.4 by 7.2 more.
- `EquationEvent::Done(equation)`: `equation.piece(&frame, &theme)` with `equation.boxed(wide)` as its size, in the old one's place. Where `equation.is_empty()`, take the box away.
- A press outside: `view.close(window, cx)`, which gives `Done`. It comes after the press has chosen something else, so the host keeps which box is written in. A double press on a box opens it.
- From a file: `equation::in_shape(xml)` has the equations of a shape. Where there is one and no other words, the box is an equation. Draw it with `equation.drawn(wide, scale, ink)`: neither engine draws the `a14:m` of a file.

### Diagram

- New: `card.open(Gallery::Layouts, None, theme, under, window, cx)`. `DiagramPicked::Layout(l)` with no diagram in hand: `Diagram::new(l)`, 480 by 320 points.
- With one in hand the same event is `d.set_layout(l)`; `Colors(id)` is `d.set_colors(id)`, `Style(id)` is `d.set_style(id)`. Then `d.piece(&frame, &theme)` in the old one's place.
- The page: `diagram::page(diagram::Now::of(&d, at, out))`, `at` from `pane.here()` and `out` from `pane.is_out()`.
- Commands: `diagram::run(&mut d, pane.here(), cmd, &with)` gives the item in hand after, or `None` where nothing was done. Then `pane.show(Some(d), ...)` and `pane.choose(at, ...)`.
- `diagram.shapes` is the host's: `d.to_shapes(&frame, &theme)` is a piece with a group of shapes. A deck reads it with its engine as a group of its own.
- The text pane: `pane.show(diagram, window, cx)` whenever another thing is chosen, with `None` for what is no diagram. `TextPaneEvent::Changed(d)`: the diagram is this now. `Picture(at)`: ask for a picture, then `d.set_picture(at, Some(Picture { ext, bytes }))`. Draw it with `TextPane::placed(&pane, box, room)`: beside the diagram's box, or under it where there is no room.
- A press on the diagram: `d.item_at(point, size, &theme)`, then `pane.choose`. `d.place_of(item, size, &theme)` is where to mark it.
- From a file: `Diagram::read(Source::of(xml, &part)?)`, where `part` is `take::sheet_part`, `take::slide_part` or `take::page_part`, or `diagram::part_of(id, rel, ext, bytes, own)` on what the package has. Read it once and keep it: its parts come back as they were only from the one that was read.

### 3D model

- Insert: the system's file dialog, `model3d::is_model(name)` for the kinds. `Model::open(path)` off the main thread; its error is words to say. `model.fitted((360., 360.))`, and `model.size()` is the box.
- In hand: `view.show(&model, cx)` and draw the entity in the box. The handle in its middle turns it; the rest of the box is the host's, to move and size it.
- `ModelEvent::Turned(model)`: the model is this now and its size is another; keep the middle of the box where it was. Then `model.piece(&frame)`.
- Sized: `model.fitted(size)`.
- From a file: `Model::read(xml, &bytes)`, with `take::sheet_bytes` or `take::slide_bytes`.

### Background removal

- On a picture's page: `cutout::tools(cut)`, `cut` from `Cutout::made_here(&bytes)`.
- `cutout.open`: `view.open(Cutout::new(bytes)?, cx)`, and draw the entity in the picture's box while `view.is_out()`. The page is then `cutout::page(view.keeps(), view.has_marks())`.
- `CutoutEvent::Done(c)`: `c.bytes()` is the picture's new file. Put it in the picture's place and leave the rest of the picture (its crop, its effects) alone. `Said(words)`: a notice.
- `cutout.reset`: `let mut c = Cutout::new(bytes)?; c.reset(); c.bytes()`.
- Office's own way keeps the first picture as JPEG XR, which nothing here writes, so Office sees a picture with clear parts. A picture that Office cut out itself stays as it is.

### Thesaurus

- Open with the word at the caret or the one chosen: `card.open(word, language, under, window, cx)`; `thesaurus::language_of(word)` where the document says none.
- `ThesaurusPicked { word }`: put it in the word's place, in its look. `thesaurus::written_as(word, was)` gives it the capitals of the word it takes the place of. The card has the system's definition under the words, in any language it has a dictionary of; the arrows go down the words and Return takes one.

### Accessibility

- Implement `access::Checks` for the document: `things()` gives a `Thing` for each heading, picture, table, run of words of one look, slide, sheet and link, in reading order. `Thing::new(id, kind, said)`, `.alt(words)`, `.decorative(true)`. The `id` is the host's own way to a place (`slide/shape`, `sheet!cell`, a paragraph's number).
- A document whose engine has a check of its own (Word) gives what that found, each as a thing that does not keep its rule: `Kind::Floating`, `Blank`, `BlankCells` and `Untitled` are for it. `mends(rule)` is the icon and the words of a button at the end of a line, and `AccessMend { rule, id }` says it was pressed.
- `pane.turn(access::check(&document), window, cx)` on the tool's press, and `pane.set(...)` when the document changes while `pane.is_out()`.
- `AccessPaneEvent::Go(id)`: go there and choose it.
- Draw the pane at the right of the document.

### Spelling

- Implement `spell::Spells`: `spell_blocks` gives every block of the document in the order it is read, `spell_go` chooses the words of one and brings them into view, `spell_spot` is where they stand in the window, `spell_change` writes in the place of several as one step. The rest (what comes next, the card, what is ignored) is the trait's own. A text file's two editors are a host too (`spelling.rs`).
- Keep a `Speller` (`Speller::new(window, cx)`), draw its card, and call `spell_stand` as the view is drawn: the card stays where it is while its words are clear of it, so a button pressed again and again is under the pointer.
- `spell_turn` is the tool's press and F7, which the pane hears for every kind (`Pane::check_spelling`). A press while the card is out puts it away.
- `proof::Stays` says what a place is known by when a mark is let be once: a cell by its address, a paragraph of a long text by its words alone.

### Translation

- Implement `translate::Translates`: `to_turn` gives the words chosen, or all of them where none are, in stretches with no picture, tab or line's end in them (`translate::stretches`); `turned_put` writes the new ones as one step. `APART` has the card make a document of its own (`turned_apart`), which Word does.
- `hear::turned` is the system's translator (macOS 26, `hear.swift`): on this Mac alone, a few paragraphs a second at best, so a long text goes in lots and is seen as it comes. It answers in an app alone, whose main thread runs.
- A paragraph is written in the look most of it had. A language the Mac has not got is listed apart, says so, and has a button to the system's page for it.

### Screenshot

- `screen::asked(id)` tells one of its rows, and `screen::take(whole, put, cx)` has the system take it. A script takes none.

## Drawing

- `piece.picture` is a PNG at twice the size. `draw::image_of(&png)` is the same for a window.
- Sharper, for the zoom there is: `icons`: `draw::svg_image(&svg, wide)`; `equation.drawn(...)`, `diagram.shot(size, &theme, scale, true)`, `cutout.shown()` and `model.picture((w, h))`, each through `draw::shown`. Drawn when it changes and kept, never in `render`.
- `hinted` in `Diagram::shot` shows `[Text]` where an item has no words. It is for the window; a printed page and a picture for export take `false`.
