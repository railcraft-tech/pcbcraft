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

/// How a target finds its skills.
#[derive(Clone, Copy, PartialEq)]
enum Layout {
    /// `skills/pcbcraft/<skill>/`: the editor searches folders recursively.
    Grouped,
    /// `skills/<skill>/`: the editor looks one level deep.
    Flat,
}

/// Names the skill folders pcbcraft wrote into a flat layout, one a line. It
/// tells them from a folder of the same name that someone else made.
const INSTALLED_LIST: &str = "pcbcraft/.installed-skills";

fn install_with_home(cwd: &Path, args: &InstallSkillsArgs, home: Option<&Path>) -> Outcome {
    let (folder, layout) = match args.target.as_str() {
        "cursor" => (".cursor/skills", Layout::Grouped),
        "claude" => (".claude/skills", Layout::Flat),
        "codex" => (".agents/skills", Layout::Flat),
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
    let root = match layout {
        Layout::Grouped => skills_dir.join("pcbcraft"),
        Layout::Flat => skills_dir.clone(),
    };
    if layout == Layout::Flat {
        if let Err(outcome) = claim_flat_folders(&skills_dir, args.force) {
            return outcome;
        }
    }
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
    let cleaned = match layout {
        Layout::Grouped => remove_previous_install(&skills_dir),
        Layout::Flat => {
            remove_grouped_install(&skills_dir).and_then(|()| write_installed_list(&skills_dir))
        }
    };
    if let Err(message) = cleaned {
        return Outcome::error(1, message);
    }
    Outcome::note(stderr)
}

/// Refuse to write into a skill folder that pcbcraft did not make. `force`
/// takes it over: files of the same name are replaced, others stay.
fn claim_flat_folders(skills_dir: &Path, force: bool) -> Result<(), Outcome> {
    let installed = fs::read_to_string(skills_dir.join(INSTALLED_LIST)).unwrap_or_default();
    let foreign: Vec<PathBuf> = skill_names()
        .into_iter()
        // The folder with the tool's own name holds the list and older installs.
        .filter(|name| name != "pcbcraft" && !installed.lines().any(|line| line == name))
        .filter(|name| differs_from_bundle(skills_dir, name))
        .map(|name| skills_dir.join(name))
        .collect();
    if foreign.is_empty() {
        return Ok(());
    }
    if !force {
        let list: String = foreign
            .iter()
            .map(|path| format!("  {}\n", path.display()))
            .collect();
        return Err(Outcome::error(
            1,
            format!(
                "pcbcraft: these skills exist and pcbcraft did not write them:\n{list}Move them away, or pass --force to replace them. Nothing was written.\n"
            ),
        ));
    }
    for path in foreign.iter().filter(|path| path.is_symlink()) {
        // Writing through the link would change files outside this directory.
        fs::remove_file(path).map_err(|err| {
            Outcome::error(
                1,
                format!("pcbcraft: cannot remove {}: {err}\n", path.display()),
            )
        })?;
    }
    Ok(())
}

/// True when the skill's folder holds a `SKILL.md` or a file of the bundle
/// with other content.
fn differs_from_bundle(skills_dir: &Path, name: &str) -> bool {
    files()
        .iter()
        .filter(|file| file.path.split('/').next() == Some(name))
        .any(|file| {
            let path = skills_dir.join(file.path);
            path.exists() && fs::read(&path).ok().as_deref() != Some(file.bytes)
        })
}

/// Drop `skills/pcbcraft/<skill>/`, which older versions wrote for every target.
fn remove_grouped_install(skills_dir: &Path) -> Result<(), String> {
    for name in skill_names() {
        let old = skills_dir.join("pcbcraft").join(&name);
        if old.join("SKILL.md").is_file() && !old.is_symlink() {
            fs::remove_dir_all(&old)
                .map_err(|err| format!("pcbcraft: cannot remove {}: {err}\n", old.display()))?;
        }
    }
    Ok(())
}

fn write_installed_list(skills_dir: &Path) -> Result<(), String> {
    let path = skills_dir.join(INSTALLED_LIST);
    let mut text = skill_names().join("\n");
    text.push('\n');
    fs::write(&path, text)
        .map_err(|err| format!("pcbcraft: cannot write {}: {err}\n", path.display()))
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
        assert!(bundled.contains(&"pcbcraft/reference.md"), "{bundled:?}");
        for name in dist_skills(&root) {
            let page = format!("{name}/SKILL.md");
            assert!(bundled.contains(&page.as_str()), "{page}: {bundled:?}");
        }
        for file in files() {
            let on_disk = fs::read(root.join(file.path)).unwrap();
            assert_eq!(on_disk, file.bytes, "{}", file.path);
        }
    }

    #[test]
    fn the_user_guide_names_every_skill() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let guide = fs::read_to_string(root.join("docs/user-guide/ai.md")).unwrap();
        let list = guide.split("There are ").nth(1).unwrap();
        let list = list.split("each in its own folder").next().unwrap();
        for name in dist_skills(&root.join("dist/.skills")) {
            assert!(list.contains(&format!("`{name}`")), "{name}: {list}");
        }
    }

    fn dist_skills(root: &Path) -> Vec<String> {
        let folders = fs::read_dir(root).unwrap().map(|entry| entry.unwrap());
        let names: Vec<_> = folders
            .map(|folder| folder.file_name().into_string().unwrap())
            .collect();
        assert!(names.len() > 1, "{names:?}");
        names
    }

    #[test]
    fn install_writes_cursor_and_claude_without_removing_another_skill() {
        let cwd = scratch("skills-install");
        let cursor = super::install(
            &cwd,
            &InstallSkillsArgs {
                target: "cursor".into(),
                global: false,
                force: false,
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
                force: false,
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
                force: false,
            },
        )
        .deliver(Frontend::Cli);
        assert_eq!(claude.code, 0, "{}", claude.stderr);
        assert!(cwd.join(".claude/skills/pcbcraft/reference.md").is_file());
        assert!(cwd
            .join(".claude/skills/pcb-automated-tests/SKILL.md")
            .is_file());
        assert!(cwd.join(".claude/skills/lcsc/SKILL.md").is_file());
        assert!(cwd.join(".claude/skills/emc/SKILL.md").is_file());

        let unknown = super::install(
            &cwd,
            &InstallSkillsArgs {
                target: "vim".into(),
                global: false,
                force: false,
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
        assert!(!args.force);
    }

    fn claude(cwd: &Path, force: bool) -> crate::commands::output::CommandOutput {
        super::install(
            cwd,
            &InstallSkillsArgs {
                target: "claude".into(),
                global: false,
                force,
            },
        )
        .deliver(Frontend::Cli)
    }

    #[test]
    fn claude_gets_flat_folders_and_loses_the_grouped_ones() {
        let cwd = scratch("skills-flat");
        let skills = cwd.join(".claude/skills");
        for name in skill_names() {
            fs::create_dir_all(skills.join("pcbcraft").join(&name)).unwrap();
            fs::write(skills.join("pcbcraft").join(&name).join("SKILL.md"), "old").unwrap();
        }
        fs::create_dir_all(skills.join("pcbcraft/mine")).unwrap();
        fs::write(skills.join("pcbcraft/mine/SKILL.md"), "mine").unwrap();

        let first = claude(&cwd, false);
        assert_eq!(first.code, 0, "{}", first.stderr);
        for name in skill_names() {
            assert!(skills.join(&name).join("SKILL.md").is_file(), "{name}");
            assert!(!skills.join("pcbcraft").join(&name).exists(), "{name}");
        }
        assert!(skills.join("pcbcraft/mine/SKILL.md").is_file());

        // A later version finds the older text of its own skills.
        fs::write(skills.join("emc/SKILL.md"), "an older version").unwrap();
        let update = claude(&cwd, false);
        assert_eq!(update.code, 0, "{}", update.stderr);
        assert_ne!(
            fs::read(skills.join("emc/SKILL.md")).unwrap(),
            b"an older version"
        );
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn claude_install_does_not_replace_a_foreign_skill_unasked() {
        let cwd = scratch("skills-foreign");
        let skills = cwd.join(".claude/skills");
        fs::create_dir_all(skills.join("emc")).unwrap();
        fs::write(skills.join("emc/SKILL.md"), "theirs").unwrap();
        fs::write(skills.join("emc/notes.md"), "theirs").unwrap();

        let refused = claude(&cwd, false);
        assert_eq!(refused.code, 1);
        assert!(refused.stderr.contains("--force"), "{}", refused.stderr);
        assert!(refused.stderr.contains("skills/emc"), "{}", refused.stderr);
        assert_eq!(
            fs::read_to_string(skills.join("emc/SKILL.md")).unwrap(),
            "theirs"
        );
        assert!(!skills.join("pcbcraft").exists());

        let forced = claude(&cwd, true);
        assert_eq!(forced.code, 0, "{}", forced.stderr);
        assert_ne!(fs::read(skills.join("emc/SKILL.md")).unwrap(), b"theirs");
        assert!(skills.join("emc/notes.md").is_file());
        let _ = fs::remove_dir_all(&cwd);
    }

    #[test]
    fn codex_gets_flat_folders_in_the_agents_directory() {
        let cwd = scratch("skills-codex-project");
        let home = scratch("skills-codex-home");
        let codex = |global, force| {
            super::install_with_home(
                &cwd,
                &InstallSkillsArgs {
                    target: "codex".into(),
                    global,
                    force,
                },
                Some(&home),
            )
            .deliver(Frontend::Cli)
        };
        let skills = cwd.join(".agents/skills");
        fs::create_dir_all(skills.join("emc")).unwrap();
        fs::write(skills.join("emc/SKILL.md"), "theirs").unwrap();

        let refused = codex(false, false);
        assert_eq!(refused.code, 1, "{}", refused.stderr);
        assert_eq!(
            fs::read_to_string(skills.join("emc/SKILL.md")).unwrap(),
            "theirs"
        );

        let forced = codex(false, true);
        assert_eq!(forced.code, 0, "{}", forced.stderr);
        for name in skill_names() {
            assert!(skills.join(&name).join("SKILL.md").is_file(), "{name}");
        }
        assert!(skills.join(INSTALLED_LIST).is_file());

        let global = codex(true, false);
        assert_eq!(global.code, 0, "{}", global.stderr);
        assert!(home.join(".agents/skills/emc/SKILL.md").is_file());
        assert!(!cwd.join(".codex").exists());
        assert!(!home.join(".codex").exists());
        let _ = fs::remove_dir_all(&cwd);
        let _ = fs::remove_dir_all(&home);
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
                force: false,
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
                force: false,
            },
            Some(&home),
        )
        .deliver(Frontend::Cli);
        assert_eq!(claude.code, 0, "{}", claude.stderr);
        assert!(home.join(".claude/skills/pcbcraft/reference.md").is_file());
        assert!(!cwd.join(".claude").exists());

        let missing = super::install_with_home(
            &cwd,
            &InstallSkillsArgs {
                target: "cursor".into(),
                global: true,
                force: false,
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

    fn text_of(path: &str) -> &'static str {
        let file = files()
            .iter()
            .find(|file| file.path == path)
            .unwrap_or_else(|| panic!("no skill file {path}"));
        std::str::from_utf8(file.bytes).unwrap()
    }

    fn knowledge() -> Vec<(&'static str, &'static str)> {
        files()
            .iter()
            .filter(|file| file.path.starts_with("pcbcraft/knowledge/"))
            .map(|file| (file.path, text_of(file.path)))
            .collect()
    }

    /// Targets of `](target)`, without an anchor.
    fn links(text: &str) -> Vec<&str> {
        text.split("](")
            .skip(1)
            .filter_map(|rest| rest.split(')').next())
            .filter_map(|link| link.split('#').next())
            .filter(|link| !link.is_empty())
            .collect()
    }

    fn resolve(from: &str, link: &str) -> String {
        let mut parts: Vec<&str> = from.split('/').collect();
        parts.pop();
        for part in link.split('/') {
            if part == ".." {
                assert!(parts.pop().is_some(), "{from}: {link} leaves the skills");
            } else {
                parts.push(part);
            }
        }
        parts.join("/")
    }

    #[test]
    fn the_skill_table_and_the_knowledge_files_agree() {
        let listed: Vec<String> = links(text_of("pcbcraft/SKILL.md"))
            .into_iter()
            .filter(|link| link.starts_with("knowledge/"))
            .map(|link| resolve("pcbcraft/SKILL.md", link))
            .collect();
        let existing: Vec<&str> = knowledge().iter().map(|(path, _)| *path).collect();
        assert!(!existing.is_empty());
        for path in &existing {
            let count = listed.iter().filter(|link| link == path).count();
            assert_eq!(count, 1, "{path} is {count} times in the table");
        }
        assert_eq!(listed.len(), existing.len(), "{listed:?}");
        assert!(!skill_names().contains(&"knowledge".to_string()));
    }

    #[test]
    fn links_between_skills_lead_to_a_bundled_file() {
        // Both layouts keep the skill folders side by side, so one check
        // covers them.
        for file in files().iter().filter(|file| file.path.ends_with(".md")) {
            for link in links(text_of(file.path)) {
                if link.contains("://") || !(link.ends_with(".md") || link.ends_with(".rhai")) {
                    continue;
                }
                let target = resolve(file.path, link);
                assert!(
                    files().iter().any(|other| other.path == target),
                    "{}: {link}",
                    file.path
                );
            }
        }
    }

    #[test]
    fn the_skill_lists_every_script_and_each_says_what_it_takes() {
        let listed: Vec<String> = links(text_of("pcbcraft/SKILL.md"))
            .into_iter()
            .filter(|link| link.starts_with("scripts/"))
            .map(|link| resolve("pcbcraft/SKILL.md", link))
            .collect();
        let all = files().iter().map(|file| file.path);
        let all = all.filter(|path| path.starts_with("pcbcraft/scripts/"));
        // What several of them import takes no arguments and is none itself.
        let (existing, shared): (Vec<&str>, Vec<&str>) =
            all.partition(|path| text_of(path).contains("ARGS."));
        assert!(!existing.is_empty());
        for path in shared {
            let name = path.trim_start_matches("pcbcraft/scripts/");
            let import = format!("import \"{}\"", name.trim_end_matches(".rhai"));
            let users = existing.iter().filter(|own| text_of(own).contains(&import));
            assert!(
                users.count() > 1,
                "{path} is no script, and nobody shares it"
            );
        }
        for path in &existing {
            let count = listed.iter().filter(|link| link == path).count();
            assert_eq!(count, 1, "{path} is {count} times in the table");
            // The comment at the top names every argument that the script reads.
            let text = text_of(path);
            let header: Vec<&str> = text
                .lines()
                .take_while(|line| line.starts_with("//"))
                .collect();
            for argument in text.split("ARGS.").skip(1) {
                let end = argument
                    .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap_or(argument.len());
                let name = &argument[..end];
                assert!(
                    header.iter().any(|line| line
                        .strip_prefix("//   ")
                        .is_some_and(|rest| { rest.split_whitespace().next() == Some(name) })),
                    "{path} does not document {name}"
                );
            }
        }
        assert_eq!(listed.len(), existing.len(), "{listed:?}");
    }

    #[test]
    fn knowledge_stands_alone_and_stays_short() {
        // "AN-1234", "AN1234": how makers number their application notes.
        let is_app_note = |word: &str| {
            word.trim_start_matches(|c: char| !c.is_ascii_alphanumeric())
                .strip_prefix("AN")
                .map(|rest| rest.trim_start_matches('-'))
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()))
        };
        for (path, text) in knowledge() {
            let lower = text.to_lowercase();
            for word in [
                "http",
                "www.",
                ".pdf",
                "isbn",
                "app note",
                "application note",
                "context/",
                "knowledge-sources",
            ] {
                assert!(!lower.contains(word), "{path} contains {word}");
            }
            assert!(
                !text.split_whitespace().any(is_app_note),
                "{path} names an application note"
            );
            let words = text.split_whitespace().count();
            assert!(words <= 2500, "{path} has {words} words");
            assert!(text.contains("\n**Read this when**"), "{path}");
            assert!(text.contains("\n## Check it with pcbcraft\n"), "{path}");
            assert!(text.contains("\n## Usual mistakes\n"), "{path}");
        }
    }

    #[test]
    fn knowledge_names_checks_that_exist() {
        use crate::commands::tools;
        use pcbcraft_application::validate::find_validator;
        let subtests = text_of("emc/SKILL.md");
        let dfm_checks = concat!(
            include_str!("../../../application/src/validate/jlcpcb_dfm/assembly.rs"),
            include_str!("../../../application/src/validate/jlcpcb_dfm/bodies.rs"),
            include_str!("../../../application/src/validate/jlcpcb_dfm/copper.rs"),
            include_str!("../../../application/src/validate/jlcpcb_dfm/holes.rs"),
            include_str!("../../../application/src/validate/jlcpcb_dfm/marking.rs"),
            include_str!("../../../application/src/validate/jlcpcb_dfm/mod.rs"),
        );
        for (path, text) in knowledge() {
            let section = text.split("\n## Check it with pcbcraft\n").nth(1).unwrap();
            let section = section.split("\n## ").next().unwrap();
            for name in section.split('`').skip(1).step_by(2) {
                let is_name = name.starts_with(|c: char| c.is_ascii_alphabetic())
                    && name
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || "_-".contains(c));
                // Settings and values are not names of checks.
                if !is_name
                    || ["riseTimeNs", "frequencyMHz", "expect", "U", "IC", "emc"].contains(&name)
                {
                    continue;
                }
                assert!(
                    tools().iter().any(|tool| tool.name == name)
                        || find_validator(name).is_some()
                        || subtests.contains(&format!("\n| `{name}` |"))
                        || dfm_checks.contains(&format!("\"{name}\"")),
                    "{path} names `{name}`, which is no command and no check"
                );
            }
        }
    }

    #[test]
    fn skill_descriptions_fit() {
        for name in skill_names() {
            let text = text_of(&format!("{name}/SKILL.md"));
            let header = text.split("\n---").next().unwrap();
            let description = header.split("description:").nth(1).unwrap();
            let description = description.split_whitespace().collect::<Vec<_>>().join(" ");
            let length = description.chars().count();
            assert!(length <= 1024, "{name}: {length} characters");
        }
    }
}
