use std::path::Path;

use anyhow::Result;
use pcbcraft_application::footprint;
use pcbcraft_kicad::project::resolve_in;
use pcbcraft_kicad::KiCad;

use super::args::FootprintCompareArgs;
use super::output::Outcome;

pub fn compare(cwd: &Path, args: &FootprintCompareArgs) -> Outcome {
    let result = (|| -> Result<Outcome> {
        let project = resolve_in(cwd, args.input.as_deref(), None, None)?;
        let kicad = KiCad::from_env();
        let found = footprint::compare(&kicad, &project.directory, &args.copy, &args.original)?;
        Outcome::json(found)
    })();
    Outcome::from_result(result)
}
