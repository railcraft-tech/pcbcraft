//! The folder `.pcbcraft` beside a project, and what Git shall not see of it.

use std::fs;
use std::io;
use std::path::Path;

const NAME: &str = ".pcbcraft";

/// Names what pcbcraft makes again whenever it needs it. The cards of the parts and
/// the downloaded footprints are not there: a project may want to keep them.
const IGNORED: &str = "\
# pcbcraft makes these again. Everything else here can be kept with the project.
/.gitignore
/geometry/
/kicad/
/net.json
/output/
";

/// Creates a folder. One in `.pcbcraft` comes with a `.gitignore`, so that a command
/// that only reads a board leaves nothing that Git would show. A `.gitignore` that is
/// there stays as it is.
pub fn create(folder: &Path) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let is_own = |path: &&Path| path.file_name().is_some_and(|name| name == NAME);
    let Some(own) = folder.ancestors().find(is_own) else {
        return Ok(());
    };
    let file = own.join(".gitignore");
    if !file.exists() {
        // Without it everything still works.
        let _ = fs::write(file, IGNORED);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::ScratchDir;

    #[test]
    fn git_does_not_see_what_can_be_made_again() {
        let dir = ScratchDir::new("own-folder");
        let own = dir.join(NAME);
        create(&own.join("geometry")).unwrap();
        let read = || fs::read_to_string(own.join(".gitignore")).unwrap();
        assert!(read().contains("/geometry/\n") && !read().contains("sqlite"));
        fs::write(own.join(".gitignore"), "mine\n").unwrap();
        create(&own).unwrap();
        assert_eq!(read(), "mine\n");
        create(&dir.join("production/panel")).unwrap();
        assert!(!dir.join("production/.gitignore").exists());
    }
}
