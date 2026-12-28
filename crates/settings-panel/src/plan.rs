//! Which sections there are, in what order, and what stands on General.

/// A section as a product lists it: its key, its name in English, its icon.
pub type Section = (&'static str, &'static str, &'static str);

/// The sections that are the same in every product that has them, in order.
/// A product's own stand between Files and Shortcuts.
const SHARED: &[Section] = &[
    ("general", "General", "icons/settings.svg"),
    ("fonts", "Fonts", "icons/typography.svg"),
    ("writing", "Writing", "icons/pencil.svg"),
    ("files", "Files", "icons/files.svg"),
    ("shortcuts", "Shortcuts", "icons/keyboard.svg"),
    ("about", "About", "icons/info.svg"),
];
/// How many of them come before a product's own.
const FIRST: usize = 4;

/// General's groups in order, and each one's rows. A product leaves out what
/// it has not, and puts rows of its own in App after the shared ones, or in a
/// group of its own before Permissions.
pub const GENERAL: &[(&str, &[&str])] = &[
    ("You", &["Picture", "Name"]),
    ("Appearance", &["Theme", "Accent"]),
    ("App", &["Open at login", "Show in menu bar", "Swap clicks", "File browser"]),
    ("Permissions", &[]),
];

/// What is out of the plan in a product's sections: held by a test in each.
pub fn amiss(sections: &[Section]) -> Vec<String> {
    let mut out = Vec::new();
    let place = |key: &str| SHARED.iter().position(|(k, _, _)| *k == key);
    let rank = |key: &str| place(key).map_or(FIRST, |i| if i < FIRST { i } else { i + 1 });
    for (key, name, icon) in sections {
        if let Some(i) = place(key) {
            if (*name, *icon) != (SHARED[i].1, SHARED[i].2) {
                out.push(format!("{key} is {name} with {icon}, and everywhere else {} with {}", SHARED[i].1, SHARED[i].2));
            }
        } else if let Some((k, _, _)) = SHARED.iter().find(|(_, n, i)| n == name || i == icon) {
            out.push(format!("{key} has the name or the icon of {k}"));
        }
    }
    for pair in sections.windows(2) {
        if rank(pair[0].0) > rank(pair[1].0) {
            out.push(format!("{} stands before {}", pair[0].0, pair[1].0));
        }
    }
    for must in ["general", "about"] {
        if !sections.iter().any(|(k, _, _)| *k == must) {
            out.push(format!("there is no {must}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plan_is_held_to() {
        let of = |key: &str| *SHARED.iter().find(|(k, _, _)| *k == key).unwrap();
        let own = ("agents", "Agents", "icons/cpu.svg");
        assert!(amiss(&[of("general"), of("files"), own, of("shortcuts"), of("about")]).is_empty());
        assert_eq!(amiss(&[of("general"), own, of("files"), of("about")]).len(), 1, "a product's own before Files");
        assert_eq!(amiss(&[("general", "Appearance", "icons/settings.svg"), of("about")]).len(), 1, "another name");
        assert_eq!(amiss(&[of("general")]).len(), 1, "no About");
    }
}
