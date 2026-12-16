use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use std::time::SystemTime;

use tunneler_core::bot::Factory;

#[derive(Clone, Debug)]
pub enum Kind {
    Python(PathBuf),
    Cpp(PathBuf),
    Goodboy(Factory),
}

#[derive(Clone, Debug)]
pub struct Entrant {
    pub id: String,
    pub name: String,
    pub kind: Kind,
}

#[derive(serde::Deserialize)]
struct RosterEntry {
    id: String,
    name: String,
    file: String,
}

pub fn goodboy(brain: Factory) -> Entrant {
    Entrant {
        id: "goodboy".to_string(),
        name: "goodboy".to_string(),
        kind: Kind::Goodboy(brain),
    }
}

pub fn scan(dir: &Path) -> io::Result<Vec<Entrant>> {
    let roster = dir.join("roster.json");
    if roster.is_file() {
        return scan_roster(dir, &roster);
    }
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .map_err(|err| io::Error::new(err.kind(), format!("cannot read {}: {err}", dir.display())))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    let mut entrants: Vec<Entrant> = paths
        .into_iter()
        .filter_map(|path| {
            let kind = match path.extension().and_then(|ext| ext.to_str()) {
                Some("py") => Kind::Python(path.clone()),
                Some("cpp") => Kind::Cpp(path.clone()),
                _ => return None,
            };
            let stem = path.file_stem()?.to_string_lossy().to_string();
            let name = stem.replace(|c: char| c.is_whitespace(), "_");
            if !valid_name(&name) {
                return None;
            }
            Some(Entrant {
                id: name.clone(),
                name,
                kind,
            })
        })
        .collect();
    let mut used = Vec::new();
    for entrant in &mut entrants {
        entrant.name = unique_name(&entrant.name, &mut used);
        entrant.id = entrant.name.clone();
    }
    Ok(entrants)
}

fn scan_roster(dir: &Path, roster: &Path) -> io::Result<Vec<Entrant>> {
    let text = fs::read_to_string(roster).map_err(|err| {
        io::Error::new(
            err.kind(),
            format!("cannot read {}: {err}", roster.display()),
        )
    })?;
    let rows: Vec<RosterEntry> = serde_json::from_str(&text)
        .map_err(|err| io::Error::other(format!("bad {}: {err}", roster.display())))?;
    let mut ids = HashSet::new();
    let mut names = HashSet::new();
    let mut entrants = Vec::new();
    for row in rows {
        if row.id.len() != 6
            || !row.id.chars().all(|c| c.is_ascii_lowercase())
            || matches!(row.id.as_str(), "goodboy" | "random")
        {
            return Err(io::Error::other(format!("bad bot id {:?}", row.id)));
        }
        if !valid_name(&row.name) {
            return Err(io::Error::other(format!("bad bot name {:?}", row.name)));
        }
        if !ids.insert(row.id.clone()) || !names.insert(row.name.clone()) {
            return Err(io::Error::other(format!("duplicate bot {:?}", row.name)));
        }
        let path = dir.join(&row.file);
        let kind = match path.extension().and_then(|ext| ext.to_str()) {
            Some("py") if path.is_file() => Kind::Python(path),
            Some("cpp") if path.is_file() => Kind::Cpp(path),
            _ => {
                return Err(io::Error::other(format!(
                    "missing bot file {}",
                    path.display()
                )))
            }
        };
        entrants.push(Entrant {
            id: row.id,
            name: row.name,
            kind,
        });
    }
    Ok(entrants)
}

fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && !name.chars().any(|c| c.is_whitespace() || "|,#".contains(c))
        && !matches!(name, "goodboy" | "random")
}

fn unique_name(name: &str, used: &mut Vec<String>) -> String {
    if !used.contains(&name.to_string()) {
        used.push(name.to_string());
        return name.to_string();
    }
    for i in 2.. {
        let candidate = format!("{name}-{i}");
        if !used.contains(&candidate) {
            used.push(candidate.clone());
            return candidate;
        }
    }
    unreachable!()
}

impl Entrant {
    pub fn language(&self) -> &'static str {
        match self.kind {
            Kind::Python(_) => "python",
            Kind::Cpp(_) => "c++",
            Kind::Goodboy(_) => "rust",
        }
    }

    pub fn path(&self) -> Option<&Path> {
        match &self.kind {
            Kind::Python(path) | Kind::Cpp(path) => Some(path),
            Kind::Goodboy(_) => None,
        }
    }

    /// The command that starts the process, or `None` for the in-process bot.
    pub fn command(&self) -> io::Result<Option<String>> {
        match &self.kind {
            Kind::Goodboy(_) => Ok(None),
            Kind::Python(path) => {
                let python = if cfg!(windows) { "python" } else { "python3" };
                Ok(Some(format!("{python} {}", shell(&absolute(path)?))))
            }
            Kind::Cpp(path) => {
                let out = built_path(&self.id);
                if !is_fresh(&out, path) {
                    compile(path, &out)?;
                }
                Ok(Some(shell(&absolute(&out)?)))
            }
        }
    }
}

fn built_path(id: &str) -> PathBuf {
    let name = if cfg!(windows) {
        format!("{id}.exe")
    } else {
        id.to_string()
    };
    Path::new("proboj").join(".build").join(name)
}

fn modified(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn is_fresh(out: &Path, source: &Path) -> bool {
    let Some(built) = modified(out) else {
        return false;
    };
    let headers = source.parent().map(|dir| dir.join("lib").join("cpp"));
    let inputs = headers
        .and_then(|dir| fs::read_dir(dir).ok())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .chain([source.to_path_buf()]);
    inputs
        .filter_map(|path| modified(&path))
        .all(|time| time <= built)
}

pub fn compile(source: &Path, out: &Path) -> io::Result<()> {
    if let Some(dir) = out.parent() {
        fs::create_dir_all(dir)?;
    }
    let pid = std::process::id().to_string();
    let partial = match out.extension() {
        Some(ext) => out.with_extension(format!("{pid}.{}", ext.to_string_lossy())),
        None => out.with_extension(pid),
    };
    let status = Command::new("g++")
        .args(["-std=c++17", "-O2", "-o"])
        .arg(&partial)
        .arg(source)
        .status()
        .map_err(|err| io::Error::new(err.kind(), format!("could not run g++: {err}")))?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "failed to compile {}",
            source.display()
        )));
    }
    fs::rename(partial, out)
}

pub fn shell(path: &Path) -> String {
    if cfg!(windows) {
        format!("\"{}\"", path.display())
    } else {
        format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
    }
}

pub fn absolute(path: &Path) -> io::Result<PathBuf> {
    std::path::absolute(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn a_binary_is_stale_once_its_source_or_headers_change() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("tunneler-fresh-{stamp}"));
        fs::create_dir_all(dir.join("lib/cpp")).unwrap();
        let source = dir.join("bot.cpp");
        let header = dir.join("lib/cpp/botlib.hpp");
        let out = dir.join("bot");
        for path in [&source, &header, &out] {
            fs::write(path, "").unwrap();
        }
        let set = |path: &Path, secs: u64| {
            let time = UNIX_EPOCH + std::time::Duration::from_secs(secs);
            fs::File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(time)
                .unwrap();
        };
        set(&source, 100);
        set(&header, 100);
        set(&out, 200);
        assert!(is_fresh(&out, &source));
        set(&header, 300);
        assert!(!is_fresh(&out, &source));
        set(&header, 100);
        set(&source, 300);
        assert!(!is_fresh(&out, &source));
        assert!(!is_fresh(&dir.join("missing"), &source));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_roster_sets_the_order_and_names() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("tunneler-roster-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.py"), "").unwrap();
        fs::write(dir.join("b.cpp"), "").unwrap();
        fs::write(dir.join("c.py"), "").unwrap();
        fs::write(
            dir.join("roster.json"),
            r#"[{"id":"abcdef","name":"second","file":"b.cpp"},{"id":"ghijkl","name":"first","file":"a.py"}]"#,
        )
        .unwrap();

        let entrants = scan(&dir).unwrap();
        assert_eq!(entrants.len(), 2);
        assert_eq!(entrants[0].name, "second");
        assert!(matches!(entrants[0].kind, Kind::Cpp(_)));
        assert_eq!(entrants[1].name, "first");
        assert!(matches!(entrants[1].kind, Kind::Python(_)));

        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_directory_scan_skips_reserved_names() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("tunneler-scan-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.py"), "").unwrap();
        fs::write(dir.join("a b.cpp"), "").unwrap();
        fs::write(dir.join("a_b.cpp"), "").unwrap();
        fs::write(dir.join("goodboy.py"), "").unwrap();
        fs::write(dir.join("bad,name.py"), "").unwrap();

        let entrants = scan(&dir).unwrap();
        let names: Vec<&str> = entrants
            .iter()
            .map(|entrant| entrant.name.as_str())
            .collect();
        let ids: Vec<&str> = entrants.iter().map(|entrant| entrant.id.as_str()).collect();
        assert_eq!(names, ["a_b", "a", "a_b-2"]);
        assert_eq!(ids, names);

        fs::remove_dir_all(dir).unwrap();
    }
}
