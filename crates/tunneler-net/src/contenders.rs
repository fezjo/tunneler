use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use tunneler_agent::entrants::{self, Entrant};

#[derive(Serialize)]
pub struct Info {
    pub name: String,
    pub language: &'static str,
    pub available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub struct Catalog {
    dir: PathBuf,
    build: Mutex<()>,
}

impl Catalog {
    pub fn from_env() -> Catalog {
        let dir = std::env::var("TUNNELER_CONTENDERS").unwrap_or_else(|_| "proboj/bots".into());
        Catalog {
            dir: PathBuf::from(dir),
            build: Mutex::new(()),
        }
    }

    #[cfg(test)]
    pub(crate) fn at(dir: PathBuf) -> Catalog {
        Catalog {
            dir,
            build: Mutex::new(()),
        }
    }

    pub fn list(&self) -> Vec<Info> {
        let mut entrants = self.scan();
        entrants.extend(crate::AI.map(entrants::goodboy));
        entrants
            .iter()
            .map(|entrant| {
                let command = self.command(entrant);
                Info {
                    name: entrant.name.clone(),
                    language: entrant.language(),
                    available: command.is_ok(),
                    path: entrant.path().map(|path| path.display().to_string()),
                    command: command.as_ref().ok().and_then(|command| command.clone()),
                    error: command.err(),
                }
            })
            .collect()
    }

    /// The shell command for one catalog entry, or `None` for the in-process
    /// bot. Unknown names are refused.
    pub fn command_for(&self, name: &str) -> Option<String> {
        let entrants = self.scan();
        let entrant = entrants.iter().find(|entrant| entrant.name == name)?;
        self.command(entrant).ok().flatten()
    }

    /// The catalog files, with `goodboy` reserved for the in-process bot.
    fn scan(&self) -> Vec<Entrant> {
        let mut entrants = entrants::scan(&self.dir).unwrap_or_default();
        let mut used = vec!["goodboy".to_string()];
        for entrant in &mut entrants {
            if used.contains(&entrant.name) {
                for i in 2.. {
                    let candidate = format!("{}-{i}", entrant.name);
                    if !used.contains(&candidate) {
                        entrant.name = candidate;
                        break;
                    }
                }
            }
            used.push(entrant.name.clone());
        }
        entrants
    }

    fn command(&self, entrant: &Entrant) -> Result<Option<String>, String> {
        let _build = self.build.lock().unwrap_or_else(|err| err.into_inner());
        entrant.command().map_err(|err| err.to_string())
    }
}
