//! iCloud Drive, as the Finder shows it: the person's own files in it, and
//! beside them a folder an app that keeps one there. On the disk those are
//! apart, each app's under a name of its own making
//! (`iCloud~com~company~app/Documents`), and which of them are for the
//! person to see, and what each is called, the system says. Nothing
//! anywhere but on a Mac.

const DRIVE: &str = "com~apple~CloudDocs";

/// Where the person's own files in it are, on a Mac that has it.
pub fn drive() -> Option<String> {
    if !cfg!(target_os = "macos") {
        return None;
    }
    let at = root().join(DRIVE);
    at.is_dir().then(|| at.to_string_lossy().to_string())
}

fn root() -> std::path::PathBuf {
    crate::disk::home().join("Library/Mobile Documents")
}

/// Whether this folder is iCloud Drive itself. Asked of every row at
/// every frame, so its name first, and where the home is only for one
/// of that name.
pub fn is_drive(path: &str) -> bool {
    cfg!(target_os = "macos") && path.trim_end_matches('/').ends_with(DRIVE) && std::path::Path::new(path) == root().join(DRIVE)
}

/// The folder iCloud keeps for an app, when `path` is what an app has
/// in iCloud Drive.
fn app_of(path: &str) -> Option<std::path::PathBuf> {
    if !cfg!(target_os = "macos") || !path.trim_end_matches('/').ends_with("/Documents") {
        return None;
    }
    let app = std::path::Path::new(path).parent()?;
    (app.parent() == Some(root().as_path())).then(|| app.to_path_buf())
}

pub fn is_app(path: &str) -> bool {
    app_of(path).is_some()
}

/// The app's name for what it has there. Kept, since the panel asks
/// for every row at every frame.
pub fn app_title(path: &str) -> Option<String> {
    static TITLES: std::sync::Mutex<std::collections::BTreeMap<String, Option<String>>> = std::sync::Mutex::new(std::collections::BTreeMap::new());
    let app = app_of(path)?;
    TITLES.lock().unwrap_or_else(|e| e.into_inner()).entry(path.to_string()).or_insert_with(|| seen(&app).map(|(name, _)| name)).clone()
}

/// What the apps have there that the Finder shows. Asks the disk.
pub fn apps() -> Vec<String> {
    let Some(all) = drive().and_then(|_| std::fs::read_dir(root()).ok()) else { return Vec::new() };
    all.flatten()
        .map(|e| e.path().join("Documents"))
        .filter(|at| at.is_dir() && at.parent().and_then(seen).is_some_and(|(_, hidden)| !hidden))
        .map(|at| at.to_string_lossy().to_string())
        .collect()
}

/// What the system calls an app's folder, and whether it hides it.
#[cfg(target_os = "macos")]
fn seen(app: &std::path::Path) -> Option<(String, bool)> {
    use objc2_foundation::{NSArray, NSNumber, NSString, NSURL, NSURLIsHiddenKey, NSURLLocalizedNameKey};
    let url = NSURL::fileURLWithPath(&NSString::from_str(&app.to_string_lossy()));
    // SAFETY: two of Foundation's own constants.
    let (name, hidden) = unsafe { (NSURLLocalizedNameKey, NSURLIsHiddenKey) };
    let said = url.resourceValuesForKeys_error(&NSArray::from_slice(&[name, hidden])).ok()?;
    let title = said.objectForKey(name)?.downcast::<NSString>().ok()?.to_string();
    Some((title, said.objectForKey(hidden).and_then(|v| v.downcast::<NSNumber>().ok()).is_none_or(|n| n.as_bool())))
}
#[cfg(not(target_os = "macos"))]
fn seen(_: &std::path::Path) -> Option<(String, bool)> {
    None
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    #[test]
    fn an_apps_folder_is_told_by_where_it_is() {
        let at = |p: &str| super::root().join(p).to_string_lossy().to_string();
        assert!(super::is_app(&at("iCloud~com~x~y/Documents")));
        assert!(!super::is_app(&at("iCloud~com~x~y/Documents/Notes")));
        assert!(!super::is_app(&at("com~apple~CloudDocs")));
        assert!(super::is_drive(&at("com~apple~CloudDocs")));
        assert!(!super::is_app("/Users/me/Documents"));
    }
}
