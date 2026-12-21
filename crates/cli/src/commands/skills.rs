//! Skills compiled into the binary.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use super::args::InstallSkillsArgs;
use super::output::Outcome;

mod bundle {
    include!(concat!(env!("OUT_DIR"), "/skills_bundle.rs"));
}

pub fn files() -> &'static [bundle::SkillFile] {
    bundle::SKILLS
}

pub fn install(cwd: &Path, args: &InstallSkillsArgs) -> Outcome {
    install_with_home(cwd, args, home_dir().as_deref())
}

fn install_with_home(cwd: &Path, args: &InstallSkillsArgs, home: Option<&Path>) -> Outcome {
    let folder = match args.target.as_str() {
        "cursor" => ".cursor/skills",
        "claude" => ".claude/skills",
        other => {
            return Outcome::error(2, format!("unknown skills target '{other}'\n"));
        }
    };
    if files().is_empty() {
        return Outcome::error(2, "no skills in this binary\n".to_string());
    }
    let base = if args.global {
        match home {
            Some(home) => home.to_path_buf(),
            None => return Outcome::error(2, "pcbcraft: home directory is not set\n".to_string()),
        }
    } else {
        cwd.to_path_buf()
    };
    let skills_dir = base.join(folder);
    let root = skills_dir.join("pcbcraft");
    let mut stderr = String::new();
    for file in files() {
        let dest = match skill_destination(&root, file.path) {
            Ok(dest) => dest,
            Err(message) => return Outcome::error(2, message),
        };
        if let Some(parent) = dest.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                return Outcome::error(
                    1,
                    format!("pcbcraft: cannot create {}: {err}\n", parent.display()),
                );
            }
        }
        if let Err(err) = fs::write(&dest, file.bytes) {
            return Outcome::error(
                1,
                format!("pcbcraft: cannot write {}: {err}\n", dest.display()),
            );
        }
        stderr.push_str(&format!("Wrote {}\n", dest.display()));
    }
    if let Err(message) = remove_previous_install(&skills_dir) {
        return Outcome::error(1, message);
    }
    Outcome::note(stderr)
}

/// Drop copies from before skills were grouped under `skills/pcbcraft/`.
fn remove_previous_install(skills_dir: &Path) -> Result<(), String> {
    for name in skill_names() {
        if name == "pcbcraft" {
            for file in files() {
                let Some(rest) = file.path.strip_prefix("pcbcraft/") else {
                    continue;
                };
                let old = skills_dir.join("pcbcraft").join(rest);
                if old.is_file() {
                    fs::remove_file(&old).map_err(|err| {
                        format!("pcbcraft: cannot remove {}: {err}\n", old.display())
                    })?;
                }
            }
        } else {
            let old = skills_dir.join(&name);
            if old.is_dir() && !old.is_symlink() {
                fs::remove_dir_all(&old)
                    .map_err(|err| format!("pcbcraft: cannot remove {}: {err}\n", old.display()))?;
            }
        }
    }
    Ok(())
}

fn skill_names() -> Vec<String> {
    let mut names = Vec::new();
    for file in files() {
        let Some(name) = file.path.split('/').next() else {
            continue;
        };
        if !name.is_empty() && !names.iter().any(|existing| existing == name) {
            names.push(name.to_string());
        }
    }
    names
}

fn home_dir() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

fn skill_destination(root: &Path, rel: &str) -> Result<PathBuf, String> {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\\') {
        return Err(format!("skill path '{rel}' is not allowed\n"));
    }
    let mut dest = root.to_path_buf();
    for part in rel.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(format!("skill path '{rel}' is not allowed\n"));
        }
        dest.push(part);
    }
    Ok(dest)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::output::scratch;
    use crate::commands::output::Frontend;

    #[test]
    fn the_binary_contains_the_dist_skills() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../dist/.skills");
        let bundled: Vec<_> = files().iter().map(|file| file.path).collect();
        assert!(bundled.contains(&"pcbcraft/SKILL.md"), "{bundled:?}");
        assert!(bundled.contains(&"pcbcraft/reference.md"), "{bundled:?}");
        assert!(
            bundled.contains(&"pcb-automated-tests/SKILL.md"),
            "{bundled:?}"
        );
        assert!(bundled.contains(&"lcsc/SKILL.md"), "{bundled:?}");
        assert!(bundled.contains(&"emc/SKILL.md"), "{bundled:?}");
        assert!(
            bundled.contains(&"pcbcraft-scripting/SKILL.md"),
            "{bundled:?}"
        );
        for file in files() {
            let on_disk = fs::read(root.join(file.path)).unwrap();
            assert_eq!(on_disk, file.bytes, "{}", file.path);
        }
    }

    #[test]
    fn install_writes_cursor_and_claude_without_removing_another_skill() {
        let cwd = scratch("skills-install");
        let cursor = super::install(
            &cwd,
            &InstallSkillsArgs {
                target: "cursor".into(),
                global: false,
            },
        )
        .deliver(Frontend::Cli);
        assert_eq!(cursor.code, 0, "{}", cursor.stderr);
        assert!(cursor
            .stderr
            .contains(".cursor/skills/pcbcraft/pcbcraft/SKILL.md"));
        let installed = fs::read(cwd.join(".cursor/skills/pcbcraft/pcbcraft/SKILL.md")).unwrap();
        let bundled = files()
            .iter()
            .find(|file| file.path == "pcbcraft/SKILL.md")
            .unwrap();
        assert_eq!(installed, bundled.bytes);
        assert!(cwd
            .join(".cursor/skills/pcbcraft/pcb-automated-tests/SKILL.md")
            .is_file());
        assert!(cwd.join(".cursor/skills/pcbcraft/lcsc/SKILL.md").is_file());
        assert!(cwd.join(".cursor/skills/pcbcraft/emc/SKILL.md").is_file());

        fs::create_dir_all(cwd.join(".cursor/skills/mine")).unwrap();
        fs::write(cwd.join(".cursor/skills/mine/SKILL.md"), "mine").unwrap();
        fs::create_dir_all(cwd.join(".cursor/skills/pcb-automated-tests")).unwrap();
        fs::write(
            cwd.join(".cursor/skills/pcb-automated-tests/SKILL.md"),
            "old",
        )
        .unwrap();
        fs::write(cwd.join(".cursor/skills/pcbcraft/SKILL.md"), "old").unwrap();
        fs::write(
            cwd.join(".cursor/skills/pcbcraft/pcbcraft/SKILL.md"),
            "stale",
        )
        .unwrap();
        let again = super::install(
            &cwd,
            &InstallSkillsArgs {
                target: "cursor".into(),
                global: false,
            },
        )
        .deliver(Frontend::Cli);
        assert_eq!(again.code, 0, "{}", again.stderr);
        assert_eq!(
            fs::read(cwd.join(".cursor/skills/pcbcraft/pcbcraft/SKILL.md")).unwrap(),
            bundled.bytes
        );
        assert!(!cwd.join(".cursor/skills/pcbcraft/SKILL.md").exists());
        assert!(!cwd.join(".cursor/skills/pcb-automated-tests").exists());
        assert_eq!(
            fs::read_to_string(cwd.join(".cursor/skills/mine/SKILL.md")).unwrap(),
            "mine"
        );

        let claude = super::install(
            &cwd,
            &InstallSkillsArgs {
                target: "claude".into(),
                global: false,
            },
        )
        .deliver(Frontend::Cli);
        assert_eq!(claude.code, 0, "{}", claude.stderr);
        assert!(cwd
            .join(".claude/skills/pcbcraft/pcbcraft/reference.md")
            .is_file());
        assert!(cwd
            .join(".claude/skills/pcbcraft/pcb-automated-tests/SKILL.md")
            .is_file());
        assert!(cwd.join(".claude/skills/pcbcraft/lcsc/SKILL.md").is_file());
        assert!(cwd.join(".claude/skills/pcbcraft/emc/SKILL.md").is_file());

        let unknown = super::install(
            &cwd,
            &InstallSkillsArgs {
                target: "vim".into(),
                global: false,
            },
        )
        .deliver(Frontend::Cli);
        assert_eq!(unknown.code, 2, "{}", unknown.stderr);
        assert!(unknown.stderr.contains("vim"), "{}", unknown.stderr);
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn an_omitted_global_flag_stays_off() {
        let args: InstallSkillsArgs = serde_json::from_str(r#"{"target":"cursor"}"#).unwrap();
        assert!(!args.global);
    }

    #[test]
    fn global_install_writes_under_the_home_directory() {
        let cwd = scratch("skills-project");
        let home = scratch("skills-home");
        let cursor = super::install_with_home(
            &cwd,
            &InstallSkillsArgs {
                target: "cursor".into(),
                global: true,
            },
            Some(&home),
        )
        .deliver(Frontend::Cli);
        assert_eq!(cursor.code, 0, "{}", cursor.stderr);
        assert!(home
            .join(".cursor/skills/pcbcraft/pcbcraft/SKILL.md")
            .is_file());
        assert!(home
            .join(".cursor/skills/pcbcraft/pcb-automated-tests/SKILL.md")
            .is_file());
        assert!(home.join(".cursor/skills/pcbcraft/lcsc/SKILL.md").is_file());
        assert!(home.join(".cursor/skills/pcbcraft/emc/SKILL.md").is_file());
        assert!(!cwd.join(".cursor").exists());

        let claude = super::install_with_home(
            &cwd,
            &InstallSkillsArgs {
                target: "claude".into(),
                global: true,
            },
            Some(&home),
        )
        .deliver(Frontend::Cli);
        assert_eq!(claude.code, 0, "{}", claude.stderr);
        assert!(home
            .join(".claude/skills/pcbcraft/pcbcraft/reference.md")
            .is_file());
        assert!(!cwd.join(".claude").exists());

        let missing = super::install_with_home(
            &cwd,
            &InstallSkillsArgs {
                target: "cursor".into(),
                global: true,
            },
            None,
        )
        .deliver(Frontend::Cli);
        assert_eq!(missing.code, 2, "{}", missing.stderr);
        assert!(
            missing.stderr.contains("home directory"),
            "{}",
            missing.stderr
        );
        let _ = fs::remove_dir_all(&cwd);
        let _ = fs::remove_dir_all(&home);
    }
}
