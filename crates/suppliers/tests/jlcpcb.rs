//! Asks the server of JLCPCB. It shows when something has changed there. Run
//! with `make test-online`.

use pcbcraft_application::ports::{ImpedanceCalculator, LineQuestion, StackupCatalog};
use pcbcraft_domain::stackup::{Build, Track};
use pcbcraft_suppliers::Jlcpcb;

struct Dir(std::path::PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        Self(std::env::temp_dir().join(format!("pcbcraft-online-{name}-{}", std::process::id())))
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
#[ignore = "asks jlcpcb.com"]
fn jlcpcb_offers_its_stackups() {
    let dir = Dir::new("stackups");
    let own = Jlcpcb::new(dir.0.clone(), false);
    let build = |layers, inner_oz| Build {
        layers,
        thickness_mm: 1.6,
        outer_oz: 1.0,
        inner_oz,
    };
    let four = own.list(&build(4, 0.5)).unwrap().all;
    assert!(four.len() > 10 && four[0].is_default, "{four:#?}");
    let usual = own.find("JLC04161H-7628").unwrap().unwrap();
    assert_eq!(usual.stackup.sheets(0)[0].mm, 0.2104);
    assert_eq!(usual.has_extra_fee, Some(false));
    assert_eq!(own.list(&build(2, 0.0)).unwrap().all.len(), 1);
    assert!(own.list(&build(5, 0.5)).unwrap().all.is_empty());
    assert!(own.find("JLC04161H-0000").unwrap().is_none());
}

#[test]
#[ignore = "asks jlcpcb.com"]
fn jlcpcb_calculates_every_kind_of_line() {
    let dir = Dir::new("lines");
    let own = Jlcpcb::new(dir.0.clone(), false);
    let six = own.find("JLC06161H-3313").unwrap().unwrap().stackup;
    let mut questions = Vec::new();
    for layer in [0, 1] {
        for gap in [None, Some(0.15)] {
            for ground_gap in [None, Some(0.2)] {
                let track = Track {
                    width: 0.2,
                    gap,
                    ground_gap,
                };
                let line = six.line(layer, None, None, track).unwrap();
                questions.push(LineQuestion {
                    line: line.with_epsilon(4.3),
                    ohms: Some(if gap.is_some() { 90.0 } else { 50.0 }),
                });
            }
        }
    }
    let found = own.solve(&questions).unwrap();
    for (question, found) in questions.iter().zip(&found) {
        let found = found.as_ref().unwrap();
        println!("{:?} {found:?}", question.line.track);
        assert!((found.ohms / question.ohms.unwrap() - 1.0).abs() < 0.002);
        assert!((0.08..0.4).contains(&found.width_mm), "{found:?}");
    }
    // The width that it found, the other way round, and now from the cache.
    let back = LineQuestion {
        line: questions[0]
            .line
            .with_width(found[0].as_ref().unwrap().width_mm),
        ohms: None,
    };
    let there = own.solve(&[back]).unwrap().remove(0).unwrap();
    assert!((there.ohms - 50.0).abs() < 0.1, "{there:?}");
    let start = std::time::Instant::now();
    assert_eq!(own.solve(&[back]).unwrap().remove(0).unwrap(), there);
    assert!(start.elapsed().as_millis() < 100);
}
