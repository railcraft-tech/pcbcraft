//! The net graph of a project as it was read last, in one file. It is always
//! replaced as a whole, so calls that run at the same time never see half of it.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pcbcraft_domain::net::{copper_net, Component, NetGraph, Pin};
use serde::{Deserialize, Serialize};

use crate::record;

/// Bump when the same files are read in another way, or stored in another form.
const VERSION: u32 = 9;

pub(super) struct NetCache {
    file: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Stored<'a> {
    version: u32,
    /// The hash of each file that the graph was read from.
    sources: Cow<'a, BTreeMap<String, String>>,
    components: Cow<'a, [Component]>,
    variants: Cow<'a, BTreeMap<String, Vec<Component>>>,
    nets: Vec<StoredNet<'a>>,
}

/// The connections follow from the pins.
#[derive(Serialize, Deserialize)]
struct StoredNet<'a> {
    name: Cow<'a, str>,
    pins: Cow<'a, [Pin]>,
    widths: Cow<'a, [f64]>,
}

impl NetCache {
    pub fn at(file: PathBuf) -> Self {
        Self { file }
    }

    /// The graph of these files. One that cannot be read is as good as none.
    pub fn load(&self, sources: &BTreeMap<String, String>) -> Option<NetGraph> {
        let stored: Stored = record::load(&self.file).ok()??;
        if stored.version != VERSION || *stored.sources != *sources {
            return None;
        }
        let nets = stored.nets.into_iter().map(|net| {
            let (pins, widths) = (net.pins.into_owned(), net.widths.into_owned());
            copper_net(&net.name, pins, widths)
        });
        Some(NetGraph {
            components: stored.components.into_owned(),
            nets: nets.collect(),
            variants: stored.variants.into_owned(),
        })
    }

    /// The cache only saves time, so a full disk or a folder that nobody may
    /// write to is no error.
    pub fn store(&self, sources: &BTreeMap<String, String>, graph: &NetGraph) {
        let nets = graph.nets.iter().map(|net| StoredNet {
            name: Cow::from(&net.name),
            pins: Cow::from(&net.pins),
            widths: Cow::from(&net.track_widths_mm),
        });
        let stored = Stored {
            version: VERSION,
            sources: Cow::Borrowed(sources),
            components: Cow::from(&graph.components),
            variants: Cow::Borrowed(&graph.variants),
            nets: nets.collect(),
        };
        if record::store(&self.file, &stored).is_ok() {
            remove_older(&self.file);
        }
    }
}

/// Older versions kept a database.
fn remove_older(file: &Path) {
    let _ = std::fs::remove_file(file.with_extension("sqlite"));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::ScratchDir;

    fn graph() -> NetGraph {
        let pin = |reference: &str, number: &str| Pin {
            reference: reference.into(),
            number: number.into(),
            name: String::new(),
        };
        let usual = Component {
            reference: "R1".into(),
            symbol: "Device:R".into(),
            value: "10k".into(),
            lcsc: Some("C1".into()),
            lcsc_fallback: Some("C2".into()),
            in_pos_files: true,
            ..Component::default()
        };
        let varied = Component {
            value: "22k".into(),
            dnp: true,
            ..usual.clone()
        };
        NetGraph {
            components: vec![usual],
            nets: vec![
                copper_net("GND", vec![pin("R1", "1"), pin("C1", "2")], vec![0.25]),
                copper_net("VCC", vec![pin("R1", "2"), pin("C2", "1")], vec![0.5]),
                copper_net("NC", Vec::new(), Vec::new()),
                copper_net("unconnected-(U1-Pad5)", vec![pin("U1", "5")], Vec::new()),
            ],
            variants: BTreeMap::from([("Full".into(), Vec::new()), ("Lite".into(), vec![varied])]),
        }
    }

    fn sources(hash: &str) -> BTreeMap<String, String> {
        BTreeMap::from([("board.kicad_pcb".into(), hash.into())])
    }

    #[test]
    fn a_graph_reads_back_as_it_was_until_a_file_changes() {
        let folder = ScratchDir::new("net-cache");
        let cache = NetCache::at(folder.join("net.json"));
        assert!(cache.load(&sources("abc")).is_none());
        std::fs::write(folder.join("net.sqlite"), "of an older version").unwrap();
        cache.store(&sources("abc"), &graph());
        assert_eq!(cache.load(&sources("abc")), Some(graph()));
        assert!(cache.load(&sources("abd")).is_none());
        assert!(!folder.join("net.sqlite").exists());
    }

    #[test]
    fn a_broken_or_older_cache_is_made_anew() {
        let folder = ScratchDir::new("net-cache-broken");
        let cache = NetCache::at(folder.join("net.json"));
        cache.store(&sources("abc"), &graph());
        let text = std::fs::read_to_string(folder.join("net.json")).unwrap();
        let older = text.replace(&format!(r#""version":{VERSION}"#), r#""version":1"#);
        assert_ne!(older, text);
        for text in [&older, &text[..text.len() / 2], ""] {
            std::fs::write(folder.join("net.json"), text).unwrap();
            assert!(cache.load(&sources("abc")).is_none());
            cache.store(&sources("abc"), &graph());
            assert_eq!(cache.load(&sources("abc")), Some(graph()));
        }
    }

    #[test]
    fn calls_at_the_same_time_see_a_whole_graph_or_none() {
        let folder = ScratchDir::new("net-cache-parallel");
        let file = folder.join("net.json");
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let cache = NetCache::at(file.clone());
                    for _ in 0..50 {
                        if let Some(found) = cache.load(&sources("abc")) {
                            assert_eq!(found, graph());
                        }
                        cache.store(&sources("abc"), &graph());
                        assert_eq!(cache.load(&sources("abc")), Some(graph()));
                    }
                });
            }
        });
    }
}
