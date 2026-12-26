//! A design brought into the deck beside its own: the master another deck's slides stand on, with its layouts, its theme and its pictures, so slides from there look as they did; and a plain one of its own.

use deckcraft_model::{LayoutId, MasterId, MediaItem};

use super::*;

/// A master put in after those the deck has, or the one like it that is there already. The layouts it had are given with what each is here.
pub(super) fn bring(deck: &mut Presentation, master: &Master, media: &[MediaItem]) -> HashMap<LayoutId, LayoutId> {
    let alike = |m: &Master| m.name == master.name && (&m.theme.name, &m.theme.colors, &m.theme.fonts.major.latin, &m.theme.fonts.minor.latin) == (&master.theme.name, &master.theme.colors, &master.theme.fonts.major.latin, &master.theme.fonts.minor.latin) && m.layouts.len() == master.layouts.len() && m.layouts.iter().zip(&master.layouts).all(|(a, b)| (&a.name, a.kind, a.shapes.len()) == (&b.name, b.kind, b.shapes.len()));
    if let Some(m) = deck.masters.iter().find(|m| alike(m)) {
        return master.layouts.iter().zip(&m.layouts).map(|(a, b)| (a.id, b.id)).collect();
    }
    let mut new = master.clone();
    new.id = MasterId(deck.alloc_id());
    let mut to = HashMap::new();
    for l in &mut new.layouts {
        let id = LayoutId(deck.alloc_id());
        to.insert(l.id, id);
        l.id = id;
    }
    let mut own: HashMap<deckcraft_model::MediaId, deckcraft_model::MediaId> = HashMap::new();
    let mut turn = |id: &mut deckcraft_model::MediaId| {
        if let Some(new) = own.get(id) {
            *id = *new;
        } else if let Some(item) = media.iter().find(|m| m.id == *id) {
            let new = deck.add_media(&item.name, &item.content_type, item.data.as_ref().clone());
            own.insert(*id, new);
            *id = new;
        }
    };
    fn painted(fill: Option<&mut Fill>, f: &mut dyn FnMut(&mut deckcraft_model::MediaId)) {
        if let Some(Fill::Picture(p)) = fill {
            f(&mut p.media);
        }
    }
    let grounds = std::iter::once(&mut new.background).chain(new.layouts.iter_mut().map(|l| &mut l.background));
    for ground in grounds {
        if let Some(Background::Fill { fill }) = ground {
            painted(Some(fill), &mut turn);
        }
    }
    new.theme.format.fills.iter_mut().chain(&mut new.theme.format.bg_fills).for_each(|fill| painted(Some(fill), &mut turn));
    each_media(&mut new.shapes, &mut turn);
    new.layouts.iter_mut().for_each(|l| each_media(&mut l.shapes, &mut turn));
    deck.masters.push(faced(deck, new));
    to
}

/// A master with the faces the others are drawn with (`faces.rs`), Korean's as it was, which a file names itself.
fn faced(deck: &Presentation, new: Master) -> Arc<Master> {
    let own = [new.theme.fonts.major.scripts.clone(), new.theme.fonts.minor.scripts.clone()];
    let mut alone = Presentation { masters: vec![Arc::new(new.clone())], ..deck.clone() };
    faces::dress(&mut alone);
    let mut out = alone.masters.pop().map_or(new, |m| (*m).clone());
    for (set, own) in [&mut out.theme.fonts.major, &mut out.theme.fonts.minor].into_iter().zip(own) {
        set.scripts.retain(|f| f.script != "Hang");
        set.scripts.extend(own.into_iter().filter(|f| f.script == "Hang"));
    }
    Arc::new(out)
}

/// The same without them, as a file has it.
pub(super) fn bare(master: &Master) -> Master {
    let mut out = master.clone();
    for set in [&mut out.theme.fonts.major, &mut out.theme.fonts.minor] {
        set.scripts.retain(|f| !["Hani", "Bopo", "Hira", "Kana"].contains(&f.script.as_str()));
    }
    out
}

/// What was copied in another deck, with the design its slides had there brought along.
pub(super) fn keeping(deck: &mut Presentation, clip: Clipboard, from: &Presentation) -> Clipboard {
    let had: Vec<LayoutId> = clip.slides.iter().map(|s| s.layout).collect();
    let mut clip = moved_in(deck, clip, &[]);
    for (slide, was) in clip.slides.iter_mut().zip(had) {
        let Some((master, _)) = from.layout(was) else { continue };
        if let Some(here) = bring(deck, master, &from.media).get(&was) {
            slide.layout = *here;
        }
    }
    clip
}

#[cfg(test)]
mod tests {
    use super::*;
    // gpui has a `test` of its own.
    use core::prelude::v1::test;

    #[test]
    fn slides_come_with_their_design_and_are_kept_with_it() {
        let mut other = Session::with_new();
        other.execute("slide.new", &json!({"layout": "titleAndContent", "title": "There", "body": "one"})).unwrap();
        other
            .edit(|d, _| {
                let picture = d.add_media("p.png", "image/png", include_bytes!("../../tests/files/picture.png").to_vec());
                let m = Arc::make_mut(&mut d.masters[0]);
                m.name = "Theirs".into();
                m.theme.name = "Theirs".into();
                m.theme.colors.colors[4] = deckcraft_color::Rgba::rgb(0x12, 0x34, 0x56);
                m.background = Some(Background::Fill { fill: Fill::Picture(deckcraft_model::style::PictureFill { media: picture, ..Default::default() }) });
                Ok(())
            })
            .unwrap();
        let from = other.doc().unwrap().doc.clone();

        let mut s = Session::with_new();
        s.execute("slide.new", &json!({"layout": "title"})).unwrap();
        let first = deckcraft_pptx::export(&s.doc().unwrap().doc).unwrap();
        let read = deckcraft_pptx::import(&first).unwrap();
        let base = keep::Base::of(Arc::new(first), &read).unwrap();
        let mut s = Session::new();
        s.add_document(DocState::new(read, None, "x".into()));
        for _ in 0..2 {
            let clip = Clipboard { slides: vec![(*from.slides[1]).clone()], media: from.media.clone(), ..Default::default() };
            let deck = Arc::make_mut(&mut s.doc_mut().unwrap().doc);
            s.clipboard = keeping(deck, clip, &from);
            s.execute("edit.paste", &json!({})).unwrap();
        }
        let deck = s.doc().unwrap().doc.clone();
        assert_eq!((deck.masters.len(), deck.slides.len()), (2, 4), "its design comes once");
        if let Some(to) = std::env::var_os("FILE_VIEW_PIECES") {
            std::fs::write(std::path::Path::new(&to).join("design.pptx"), base.write(&deck, &Default::default(), "pptx").unwrap().0).unwrap();
        }
        let (out, next) = base.write(&deck, &Default::default(), "pptx").unwrap();
        let back = deckcraft_pptx::import(&out).unwrap();
        assert_eq!(back.masters.len(), 2);
        assert_eq!(back.masters[1].theme.colors.colors[4], deckcraft_color::Rgba::rgb(0x12, 0x34, 0x56));
        assert_eq!(back.masters[1].layouts.len(), from.masters[0].layouts.len());
        assert!(matches!(&back.masters[1].background, Some(Background::Fill { fill: Fill::Picture(p) }) if back.media(p.media).is_some_and(|m| !m.data.is_empty())));
        for n in 1..3 {
            assert!(back.layout(back.slides[n].layout).is_some_and(|(m, _)| m.id == back.masters[1].id));
        }
        // And again over that, changed; then without it.
        let mut again = (*deck).clone();
        Arc::make_mut(&mut again.masters[1]).theme.colors.colors[5] = deckcraft_color::Rgba::rgb(1, 2, 3);
        let (out, next) = next.write(&again, &Default::default(), "pptx").unwrap();
        assert_eq!(deckcraft_pptx::import(&out).unwrap().masters[1].theme.colors.colors[5], deckcraft_color::Rgba::rgb(1, 2, 3));
        again.slides.truncate(1);
        again.masters.truncate(1);
        let (out, _) = next.write(&again, &Default::default(), "pptx").unwrap();
        assert_eq!(deckcraft_pptx::import(&out).unwrap().masters.len(), 1);
    }
}
