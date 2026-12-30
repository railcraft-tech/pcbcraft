//! Libraries of symbols and footprints: where KiCad's tables say they are, and
//! what is in them.

mod footprints;
mod symbols;

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::names::unknown;

use crate::net::{children, head, parse_sexp};
use crate::sexp_util::{child, child_atom};

pub(crate) use footprints::EXTENSION as FOOTPRINT;
pub(crate) use symbols::renamed;

/// A table of libraries, called as its file is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Table {
    Symbols,
    Footprints,
}

impl Table {
    pub fn file(self) -> &'static str {
        match self {
            Self::Symbols => "sym-lib-table",
            Self::Footprints => "fp-lib-table",
        }
    }

    fn content(self) -> &'static str {
        match self {
            Self::Symbols => "symbol",
            Self::Footprints => "footprint",
        }
    }
}

/// The libraries that a project can use. Its own come first.
pub(crate) struct Libraries {
    table: Table,
    libraries: Vec<Library>,
    /// The table for all projects is among them, so there are no others.
    is_complete: bool,
}

struct Library {
    name: String,
    /// A file, or a folder with a file for each symbol or footprint.
    path: PathBuf,
    /// The table says that it is a part of the project, so it has to be there.
    is_of_project: bool,
}

impl Libraries {
    /// `project` is the folder of the project.
    pub fn of(project: &Path, table: Table) -> Result<Self> {
        Self::with(project, settings_folder(table).as_deref(), table)
    }

    fn with(project: &Path, settings: Option<&Path>, table: Table) -> Result<Self> {
        let places = Places {
            project,
            settings,
            variables: settings.map(user_variables).unwrap_or_default(),
        };
        let mut libraries = Vec::new();
        places.read(&project.join(table.file()), &mut libraries, 0)?;
        if let Some(settings) = settings {
            places.read(&settings.join(table.file()), &mut libraries, 0)?;
        }
        let mut seen = BTreeSet::new();
        libraries.retain(|library| seen.insert(library.name.clone()));
        Ok(Self {
            table,
            libraries,
            is_complete: settings.is_some(),
        })
    }

    /// The folder or the file of a library, and whether it is one of the project.
    pub fn place_of(&self, name: &str) -> Option<(&Path, bool)> {
        let own = self.libraries.iter().find(|own| own.name == name)?;
        Some((&own.path, own.is_of_project))
    }

    /// The library that `Library:Name` is in, if it is known, and the name.
    fn find<'a>(&self, id: &'a str) -> Result<(Option<&Library>, &'a str)> {
        let Some((library, name)) = id.split_once(':') else {
            let example = match self.table {
                Table::Symbols => "Device:R",
                Table::Footprints => "Resistor_SMD:R_0603_1608Metric",
            };
            bail!("'{id}' has no library. Write it as Library:Name, such as {example}");
        };
        let mut own = self.libraries.iter();
        Ok((own.find(|own| own.name == library), name))
    }

    /// The error for a library that is not there.
    fn unknown(&self, id: &str) -> String {
        let library = id.split_once(':').map_or(id, |(library, _)| library);
        let names: Vec<&str> = self.libraries.iter().map(|own| own.name.as_str()).collect();
        let kind = format!("{} library", self.table.content());
        unknown(&kind, library, &names)
    }

    /// What `look` finds in each library, with how far it is from what is wanted.
    /// The closest come first.
    fn search<T: Send>(
        &self,
        look: impl Fn(&Library) -> Vec<(usize, String, T)> + Sync,
    ) -> Result<Vec<(String, T)>> {
        ensure!(
            !self.libraries.is_empty(),
            "KiCad's {} libraries are not installed here, or KiCad was never started",
            self.table.content()
        );
        let next = AtomicUsize::new(0);
        let found = Mutex::new(Vec::new());
        let workers = std::thread::available_parallelism().map_or(4, |count| count.get().min(8));
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    while let Some(library) =
                        self.libraries.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let own = look(library);
                        let mut found = found.lock().unwrap_or_else(|lost| lost.into_inner());
                        found.extend(own);
                    }
                });
            }
        });
        let mut found = found.into_inner().unwrap_or_else(|lost| lost.into_inner());
        found.sort_by(|(distance, id, _), (other_distance, other, _)| {
            (distance, id.len(), id).cmp(&(other_distance, other.len(), other))
        });
        Ok(found.into_iter().map(|(_, id, own)| (id, own)).collect())
    }
}

impl Library {
    /// Its files with an extension, sorted by name.
    fn files(&self, extension: &str) -> Result<Vec<PathBuf>> {
        if !self.path.is_dir() {
            return Ok(vec![self.path.clone()]);
        }
        let files = fs::read_dir(&self.path)?.filter_map(|entry| Some(entry.ok()?.path()));
        let is_one = |path: &PathBuf| path.extension().is_some_and(|end| end == extension);
        let mut files: Vec<PathBuf> = files.filter(is_one).collect();
        files.sort();
        Ok(files)
    }
}

/// Where the tables and their variables point to.
struct Places<'a> {
    project: &'a Path,
    settings: Option<&'a Path>,
    variables: Vec<(String, String)>,
}

impl Places<'_> {
    fn read(&self, table: &Path, libraries: &mut Vec<Library>, depth: usize) -> Result<()> {
        let Ok(text) = fs::read_to_string(table) else {
            return Ok(());
        };
        let wrong = || format!("cannot read the library table {}", table.display());
        let table = parse_sexp(&text).with_context(wrong)?;
        for row in children(&table)
            .iter()
            .filter(|row| head(row) == Some("lib"))
        {
            let (Some(name), Some(uri)) = (child_atom(row, "name"), child_atom(row, "uri")) else {
                continue;
            };
            let is_off = child(row, "disabled").is_some();
            let path = PathBuf::from(self.expanded(uri));
            match child_atom(row, "type") {
                _ if is_off => {}
                Some("Table") if depth < 8 => self.read(&path, libraries, depth + 1)?,
                Some("KiCad") => libraries.push(Library {
                    name: name.to_string(),
                    path,
                    is_of_project: uri.contains("${KIPRJMOD}"),
                }),
                // Libraries of older versions and of other programs.
                _ => {}
            }
        }
        Ok(())
    }

    /// A variable in the environment, or one that the user set in KiCad.
    fn set_by_somebody(&self, is_it: impl Fn(&str) -> bool) -> Option<String> {
        let own = env::vars_os().find_map(|(name, value)| {
            let is_wanted = is_it(name.to_str()?);
            is_wanted.then_some(value.into_string().ok()?)
        });
        let mut set = self.variables.iter();
        own.or_else(|| Some(set.find(|(name, _)| is_it(name))?.1.clone()))
    }

    fn expanded(&self, uri: &str) -> String {
        let mut text = uri.to_string();
        while let Some(start) = text.find("${") {
            let Some(end) = text[start..].find('}').map(|end| start + end) else {
                break;
            };
            let Some(value) = self.variable(&text[start + 2..end]) else {
                break;
            };
            text.replace_range(start..=end, &value);
        }
        text
    }

    /// What the environment says, then the user's settings, then KiCad's own
    /// folders. `KICAD10_SYMBOL_DIR` has the version in its name.
    fn variable(&self, name: &str) -> Option<String> {
        if name == "KIPRJMOD" {
            return Some(self.project.display().to_string());
        }
        let own = self.set_by_somebody(|own| own == name);
        own.or_else(|| {
            let folder = if name.ends_with("_SYMBOL_DIR") {
                shared_folder("symbols")?
            } else if name.ends_with("_FOOTPRINT_DIR") {
                shared_folder("footprints")?
            } else if is_models(name) {
                // The models of an older KiCad are looked for where those of
                // this one are.
                let newer = self.set_by_somebody(is_models);
                newer
                    .map(PathBuf::from)
                    .or_else(|| shared_folder("3dmodels"))?
            } else if name.ends_with("_3RD_PARTY") {
                let version = self.settings?.file_name()?;
                data_folder()?.join(version).join("3rdparty")
            } else {
                return None;
            };
            Some(folder.display().to_string())
        })
    }
}

/// `KICAD10_3DMODEL_DIR`, and what it was called in KiCad 5.
fn is_models(name: &str) -> bool {
    name == "KISYS3DMOD" || name.starts_with("KICAD") && name.ends_with("_3DMODEL_DIR")
}

/// The file that the name of a 3D model means, if it is there. Without a
/// variable it is beside the project or in KiCad's own library.
pub(crate) fn model_file(project: &Path, name: &str) -> Option<PathBuf> {
    let settings = settings_folder(Table::Footprints);
    let places = Places {
        project,
        variables: settings.as_deref().map(user_variables).unwrap_or_default(),
        settings: settings.as_deref(),
    };
    let path = PathBuf::from(places.expanded(name));
    let beside = project.join(&path);
    if beside.is_file() {
        return Some(beside);
    }
    let library = PathBuf::from(places.variable("KICAD_3DMODEL_DIR")?);
    Some(library.join(path)).filter(|own| own.is_file())
}

fn folder(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn home() -> Option<PathBuf> {
    folder(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
}

/// The settings of the newest KiCad that has such a table.
pub(crate) fn settings_folder(table: Table) -> Option<PathBuf> {
    let settings = folder("KICAD_CONFIG_HOME").or_else(|| {
        let own = if cfg!(windows) {
            folder("APPDATA")
        } else if cfg!(target_os = "macos") {
            home().map(|home| home.join("Library/Preferences"))
        } else {
            folder("XDG_CONFIG_HOME").or_else(|| Some(home()?.join(".config")))
        };
        own.map(|own| own.join("kicad"))
    })?;
    let version = |path: &Path| {
        let name = path.file_name()?.to_str()?;
        let (major, minor) = name.split_once('.')?;
        Some((major.parse::<u32>().ok()?, minor.parse::<u32>().ok()?))
    };
    let versions = fs::read_dir(settings).ok()?.filter_map(|entry| {
        let path = entry.ok()?.path();
        path.join(table.file())
            .exists()
            .then_some((version(&path)?, path))
    });
    versions.max().map(|(_, path)| path)
}

/// Variables that the user set in KiCad.
fn user_variables(settings: &Path) -> Vec<(String, String)> {
    let text = fs::read_to_string(settings.join("kicad_common.json")).unwrap_or_default();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let own = json["environment"]["vars"]
        .as_object()
        .into_iter()
        .flatten();
    own.filter_map(|(name, value)| Some((name.clone(), value.as_str()?.to_string())))
        .collect()
}

/// Where packages of the plugin manager are, without the version.
fn data_folder() -> Option<PathBuf> {
    if cfg!(any(windows, target_os = "macos")) {
        Some(home()?.join("Documents/KiCad"))
    } else {
        let data = folder("XDG_DATA_HOME").or_else(|| Some(home()?.join(".local/share")));
        data.map(|data| data.join("kicad"))
    }
}

/// Where KiCad keeps the libraries that come with it: `symbols`, `footprints`.
fn shared_folder(name: &str) -> Option<PathBuf> {
    let mut folders = vec![
        PathBuf::from("/usr/share/kicad"),
        PathBuf::from("/usr/local/share/kicad"),
        PathBuf::from("/Applications/KiCad/KiCad.app/Contents/SharedSupport"),
    ];
    // Beside the program that pcbcraft is told to use.
    if let Some(program) = folder("KICAD_CLI") {
        let beside = program.parent().and_then(Path::parent);
        folders.extend(beside.map(|beside| beside.join("share/kicad")));
    }
    if let Some(programs) = folder("ProgramFiles") {
        let versions = fs::read_dir(programs.join("KiCad")).into_iter().flatten();
        let mut versions: Vec<PathBuf> = versions
            .filter_map(|entry| Some(entry.ok()?.path().join("share/kicad")))
            .collect();
        versions.sort();
        folders.extend(versions.into_iter().rev());
    }
    let own = folders.into_iter().map(|folder| folder.join(name));
    own.into_iter().find(|folder| folder.is_dir())
}
