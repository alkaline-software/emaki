//! The kernels on this machine: a folder each, with a `kernel.json` that says
//! how one is started, in the places Jupyter looks for them.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use serde_json::Value;

/// A kernel that can be started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    /// Its folder's name, which a notebook knows it by.
    pub name: String,
    /// What a person knows it by.
    pub title: String,
    pub language: String,
    /// The program, found, and what it is given.
    pub program: PathBuf,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    /// It is stopped in its work by a message, where others take the system's signal.
    pub by_message: bool,
    pub folder: PathBuf,
}

/// Where kernels are kept, the nearest to the notebook first: a virtual environment beside it or over it, `JUPYTER_PATH`, the person's, the active environment's, the system's.
fn places(note: &Path) -> Vec<PathBuf> {
    let var = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty());
    let mut out: Vec<PathBuf> = var("JUPYTER_PATH").map(|v| std::env::split_paths(&v).collect()).unwrap_or_default();
    // No further up than the home folder.
    let home = crate::paths::home();
    for dir in note.ancestors().skip(1).take_while(|d| **d != home).take(8) {
        out.extend([".venv", "venv", "env"].map(|v| dir.join(v).join("share/jupyter")).into_iter().filter(|p| p.is_dir()));
    }
    out.extend(var("JUPYTER_DATA_DIR").map(PathBuf::from));
    if cfg!(target_os = "macos") {
        out.push(home.join("Library/Jupyter"));
    } else if cfg!(windows) {
        out.extend(var("APPDATA").map(|d| PathBuf::from(d).join("jupyter")));
        out.extend(var("PROGRAMDATA").map(|d| PathBuf::from(d).join("jupyter")));
    } else {
        out.push(var("XDG_DATA_HOME").map_or_else(|| home.join(".local/share"), PathBuf::from).join("jupyter"));
    }
    out.extend(["VIRTUAL_ENV", "CONDA_PREFIX"].into_iter().filter_map(var).map(|p| PathBuf::from(p).join("share/jupyter")));
    // Where a person's Python is put, which an app opened from the Dock is not told of.
    out.extend(["miniconda3", "anaconda3", "miniforge3", "mambaforge"].map(|d| home.join(d).join("share/jupyter")));
    out.extend(["/opt/homebrew/share/jupyter", "/usr/local/share/jupyter", "/usr/share/jupyter"].map(PathBuf::from));
    out
}

/// Every kernel there is for a notebook, each name once, the nearest of it.
pub fn all(note: &Path) -> Vec<Spec> {
    in_places(&places(note))
}

fn in_places(places: &[PathBuf]) -> Vec<Spec> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for place in places {
        let Ok(list) = std::fs::read_dir(place.join("kernels")) else { continue };
        let mut here: Vec<Spec> = list.flatten().filter_map(|e| read(&e.path())).collect();
        here.sort_by(|a, b| a.title.cmp(&b.title));
        out.extend(here.into_iter().filter(|s| seen.insert(s.name.to_lowercase())));
    }
    out
}

/// The kernel of a folder. None where it says nothing that can be started, its program among it.
fn read(folder: &Path) -> Option<Spec> {
    let said = crate::paths::read_json(&folder.join("kernel.json"))?;
    let words = |name: &str| said.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
    let mut argv = said.get("argv")?.as_array()?.iter().filter_map(|a| a.as_str()).map(|a| a.replace("{resource_dir}", &folder.to_string_lossy()));
    let program = found(&argv.next()?, folder)?;
    let name = folder.file_name()?.to_string_lossy().into_owned();
    let env = said.get("env").and_then(Value::as_object).map(|e| e.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect()).unwrap_or_default();
    Some(Spec {
        title: Some(words("display_name")).filter(|t| !t.is_empty()).unwrap_or_else(|| name.clone()),
        language: words("language").to_lowercase(),
        by_message: words("interrupt_mode") == "message",
        args: argv.collect(),
        folder: folder.to_path_buf(),
        name,
        program,
        env,
    })
}

/// A kernel's program: a plain name is looked for beside the environment the kernel's folder is in (`<it>/share/jupyter/kernels/<name>`), then where the person's programs are.
fn found(program: &str, folder: &Path) -> Option<PathBuf> {
    if program.contains(['/', '\\']) {
        return Some(PathBuf::from(program)).filter(|p| p.is_file());
    }
    let own = folder.ancestors().nth(4).map(|root| root.join(if cfg!(windows) { "Scripts" } else { "bin" }));
    let names: &[&str] = if program == "python" { &["python", "python3"] } else { &[program] };
    let end = if cfg!(windows) { ".exe" } else { "" };
    let beside = own.into_iter().flat_map(|bin| names.iter().map(move |n| bin.join(format!("{n}{end}")))).find(|p| p.is_file());
    beside.or_else(|| names.iter().find_map(|n| crate::editing::find_program(n)))
}

/// The kernel a notebook is to run in: the one it names, or one of its language.
pub fn of(all: &[Spec], name: Option<&str>, language: &str) -> Option<Spec> {
    let named = name.and_then(|n| all.iter().find(|s| s.name.eq_ignore_ascii_case(n)));
    named.or_else(|| all.iter().find(|s| s.language == language.to_lowercase())).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kernels_are_found_with_their_programs() {
        let dir = tempfile::tempdir().unwrap();
        let put = |at: &str, text: &str| {
            let at = dir.path().join(at);
            std::fs::create_dir_all(at.parent().unwrap()).unwrap();
            std::fs::write(at, text).unwrap();
        };
        let bin = if cfg!(windows) { "near/Scripts/python3.exe" } else { "near/bin/python3" };
        put(bin, "");
        put("near/share/jupyter/kernels/python3/kernel.json", r#"{"argv": ["python", "-f", "{connection_file}", "{resource_dir}/x"], "display_name": "Near", "language": "Python", "env": {"A": "b"}}"#);
        put("far/share/jupyter/kernels/python3/kernel.json", r#"{"argv": ["python"], "display_name": "Far", "language": "python"}"#);
        put("far/share/jupyter/kernels/gone/kernel.json", r#"{"argv": ["/no/such/program"], "display_name": "Gone", "language": "x"}"#);
        put("far/share/jupyter/kernels/broken/kernel.json", "{");
        let all = in_places(&["near", "far"].map(|p| dir.path().join(p).join("share/jupyter")));
        assert_eq!(all.len(), 1);
        let one = &all[0];
        assert_eq!((one.name.as_str(), one.title.as_str(), one.language.as_str()), ("python3", "Near", "python"));
        assert_eq!(one.program, dir.path().join(bin));
        assert_eq!(one.args[..2], ["-f", "{connection_file}"]);
        assert!(one.args[2].ends_with("python3/x") && one.env["A"] == "b" && !one.by_message);
        assert_eq!(of(&all, Some("ir"), "python").as_ref(), Some(one));
        assert_eq!(of(&all, None, "r"), None);
    }
}
