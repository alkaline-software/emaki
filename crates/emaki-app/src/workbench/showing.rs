//! Where the session showing is in the sidebar (`docs/window.md`, The sidebar): what is opened from anywhere has its folder open there and its row in view, and the folders that open by themselves for a live session shut again where nobody sees it.

use super::*;

/// For how long a row is brought into view: its folder may be opening over it.
const SHOW_FOR: Duration = Duration::from_millis(700);
/// The room a row brought into view keeps to the list's edge.
const SHOW_ROOM: Pixels = px(30.);

/// The folders a folder's sessions being live opened, and of those the ones to shut: none in sight, none with the session showing, none still live.
fn to_shut(auto: &HashSet<String>, live: &HashSet<String>, showing: Option<&str>, in_sight: bool) -> Vec<String> {
    if in_sight {
        return Vec::new();
    }
    let mut out: Vec<String> = auto.iter().filter(|p| !live.contains(*p) && Some(p.as_str()) != showing).cloned().collect();
    out.sort();
    out
}

/// In a row: it is brought into the view of the list it is in, frame by frame while it opens.
pub(super) fn show_row(scroll: &ScrollHandle) -> AnyElement {
    let scroll = scroll.clone();
    canvas(
        move |row, window, _| {
            let view = scroll.bounds();
            let room = SHOW_ROOM.min((view.size.height - row.size.height).max(px(0.)) / 2.);
            let off = if row.top() < view.top() + room { row.top() - view.top() - room } else { (row.bottom() + room - view.bottom()).max(px(0.)) };
            if off.abs() > px(0.5) {
                let at = scroll.offset();
                // A part of the way each frame, and the last of it whole.
                let by = if off.abs() < px(3.) { off } else { off * 0.24 };
                scroll.set_offset(point(at.x, (at.y - by).clamp(-scroll.max_offset().y, px(0.))));
            }
            window.request_animation_frame();
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

impl Workbench {
    fn sidebar_in_sight(&self) -> bool {
        if self.narrow { self.sidebar_peek } else { self.sidebar_open }
    }

    /// The row a session is listed under in the sidebar's card, and the section put away it is in, where it is in one (`toggle_section`).
    fn side_place_of(&self, r: &SessionRef) -> (String, Option<usize>) {
        let project = r.project();
        if self.pinned.contains(&project) && !self.hidden.contains(&project) && !r.archived {
            return (project, None);
        }
        let list: Vec<&SessionRef> = self.refs.iter().filter(|x| x.project() == project).collect();
        if self.hidden.contains(&project) {
            (project, Some(3))
        } else if is_temp_list(&list) {
            (project, Some(2))
        } else if self.is_old_list(list.iter().copied()) {
            (project, Some(1))
        } else if r.archived {
            (archived_entry(&project), Some(0))
        } else {
            (project, None)
        }
    }

    /// The session is shown where it is in the sidebar: its row in view, and with `open` its folder open, and the section it is put away in. A tab gone back to opens nothing the person shut.
    pub(super) fn side_show(&mut self, key: &str, open: bool, cx: &mut Context<Self>) {
        if crate::beside::on() {
            return;
        }
        let Some(r) = self.refs.iter().find(|r| is_key(r, key)).cloned() else {
            // Not in the lists yet: as it comes (`pending_select`).
            if open {
                self.side_open_due = Some(key.to_string());
            }
            return;
        };
        let open = self.side_open_due.take_if(|due| due == key).is_some() || open;
        // One begun and not sent to stands with the projects at the head.
        let (entry, section) = if self.is_draft(&r.session_id) { (r.project(), None) } else { self.side_place_of(&r) };
        if open {
            let shown = [self.archived_open, self.old_open, self.temp_open, self.hidden_open];
            if let Some(section) = section.filter(|s| !shown[*s]) {
                self.toggle_section(section, cx);
            }
            if !self.folder_open(&entry) {
                self.toggle_folder(&entry, cx);
            }
        }
        self.side_reveal = Some((key.to_string(), Instant::now() + SHOW_FOR));
        cx.notify();
    }

    /// The row being brought into view.
    pub(super) fn side_revealing(&self, key: &str) -> bool {
        self.side_reveal.as_ref().is_some_and(|(k, until)| k == key && Instant::now() < *until)
    }

    /// Opened from somewhere other than the sidebar: the search, a page, a notification. It is shown there too.
    pub fn open_shown(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_and_focus(key, window, cx);
        self.side_show(key, true, cx);
    }

    /// A folder with a live session is open without being asked: it opens as one of its sessions goes live, in motion as a click does it, so what is at work is seen. Nothing shuts under the person's eyes: one opened so, quiet again and not clicked since, shuts while the sidebar is out of sight, or at the next launch, so they do not pile up; the folder of the session showing never does. A click is the person's choice and stays.
    ///
    /// A launch goes on from what was live when the window last saw it, so what was open or shut then stands: a session still live is no news. Nothing is decided before the first index is in, which comes after the registry is read, so what is live is known whole.
    pub(super) fn sync_folders(&mut self, cx: &mut Context<Self>) {
        // A folder does not shut over a name being written in it.
        if self.refs.is_empty() || (self.renaming.is_some() && self.rename_at == RenameAt::Side) {
            return;
        }
        let first = !std::mem::replace(&mut self.folders_synced, true);
        let live: HashSet<String> = self.refs.iter().filter(|r| self.live_color(r, cx).is_some()).map(|r| r.project()).collect();
        let showing = self.selected_ref().map(|r| r.project());
        let shut = to_shut(&self.folders_auto, &live, showing.as_deref(), self.sidebar_in_sight() && !first);
        if live == self.folders_live && shut.is_empty() {
            return;
        }
        let open = self.folders_open.get_or_insert_with(HashSet::new);
        let mut opened = Vec::new();
        for p in live.difference(&self.folders_live) {
            if open.insert(p.clone()) {
                self.folders_auto.insert(p.clone());
                opened.push(p.clone());
            }
        }
        for p in &shut {
            open.remove(p);
            self.folders_auto.remove(p);
        }
        self.folder_moves(&opened, true);
        self.folders_live = live;
        self.save_ui(false);
    }
}

#[cfg(test)]
mod tests {
    // Not all of it: `gpui::test` would stand in for the attribute.
    use super::to_shut;
    use std::collections::HashSet;

    #[test]
    fn no_folder_shuts_under_the_persons_eyes() {
        let set = |of: &[&str]| of.iter().map(|p| p.to_string()).collect::<HashSet<_>>();
        let (auto, live) = (set(&["quiet", "showing", "live"]), set(&["live"]));
        assert!(to_shut(&auto, &live, Some("showing"), true).is_empty());
        assert_eq!(to_shut(&auto, &live, Some("showing"), false), ["quiet"]);
        assert_eq!(to_shut(&auto, &live, None, false), ["quiet", "showing"]);
    }
}
