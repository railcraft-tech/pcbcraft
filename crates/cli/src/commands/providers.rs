//! Who has stackups, and who calculates impedances. This list is all there is to
//! change for a new one: it makes the schemas, the help, and the errors.

use std::time::{Duration, Instant};

use anyhow::{ensure, Result};
use clap::builder::PossibleValuesParser;
use pcbcraft_application::field::FieldCalculator;
use pcbcraft_application::ports::{ImpedanceCalculator, StackupCatalog};
use pcbcraft_domain::names::unknown;
use pcbcraft_kicad::rotation_db::cache_dir;
use pcbcraft_suppliers::{EasyedaClient, Jlcpcb};

use super::output::ScratchDir;
use super::programs;

const JLCPCB: &str = "jlcpcb";
const ELMER: &str = "elmer";

/// Those that make boards.
pub const FACTORIES: [&str; 1] = [JLCPCB];
/// Those that say how wide a track has to be.
pub const CALCULATORS: [&str; 2] = [JLCPCB, ELMER];

/// For all widths of one call.
const SOLVER_TIME: Duration = Duration::from_secs(300);

pub fn factory_names() -> PossibleValuesParser {
    PossibleValuesParser::new(FACTORIES)
}

pub fn calculator_names() -> PossibleValuesParser {
    PossibleValuesParser::new(CALCULATORS)
}

fn jlcpcb(refresh: bool) -> Jlcpcb {
    Jlcpcb::new(cache_dir(None).join(JLCPCB), refresh)
}

/// The drawings of parts. Nobody else has them, so there is no list.
pub fn easyeda() -> EasyedaClient {
    EasyedaClient::new(cache_dir(None).join("easyeda"))
}

/// The stackups of a factory. With `refresh` it is asked again, and answers of
/// the last days do not count.
pub fn catalog(name: &str, refresh: bool) -> Result<Box<dyn StackupCatalog>> {
    match name {
        JLCPCB => Ok(Box::new(jlcpcb(refresh))),
        ELMER => anyhow::bail!(
            "elmer calculates, and has no stackups. They come from: {}",
            FACTORIES.join(", ")
        ),
        _ => Err(anyhow::anyhow!(unknown("provider", name, &FACTORIES))),
    }
}

/// Hands one that calculates to `ask`, with the names of the others.
pub fn with_calculator<T>(
    name: &str,
    refresh: bool,
    ask: impl FnOnce(&dyn ImpedanceCalculator, &[&str]) -> Result<T>,
) -> Result<T> {
    let others: Vec<&str> = CALCULATORS.into_iter().filter(|own| *own != name).collect();
    match name {
        JLCPCB => ask(&jlcpcb(refresh), &others),
        ELMER => {
            let scratch = ScratchDir::new("width");
            let elmer = programs::elmer(&scratch)?;
            ensure!(
                elmer.is_installed(),
                "Elmer is not installed: install it, or set the variable ELMERSOLVER to the program ElmerSolver. Other providers that calculate: {}",
                others.join(", ")
            );
            let start = Instant::now();
            let own = FieldCalculator {
                solver: &elmer,
                left: &|| SOLVER_TIME.saturating_sub(start.elapsed()),
            };
            ask(&own, &others)
        }
        _ => Err(anyhow::anyhow!(unknown("provider", name, &CALCULATORS))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_provider_in_the_lists_exists() {
        for name in FACTORIES {
            assert!(catalog(name, false).is_ok(), "{name}");
        }
        for name in CALCULATORS {
            let others = with_calculator(name, false, |_, others| Ok(others.join(" ")));
            // Elmer may be missing here, and then says so.
            let others = others.unwrap_or_else(|err| err.to_string());
            assert!(!others.contains("no provider"), "{others}");
        }
        let wrong = |own: Result<()>| own.unwrap_err().to_string();
        let told = wrong(catalog("elmer", false).map(drop));
        assert!(told.contains("come from: jlcpcb"), "{told}");
        let told = wrong(with_calculator("jlc", false, |_, _| Ok(())));
        assert!(told.contains("jlcpcb"), "{told}");
    }
}
