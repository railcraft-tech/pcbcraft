//! SQLite cache. A matching set of source hashes skips parsing.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::net::{copper_net, Component, NetGraph, Pin};
use rusqlite::{params, Connection as Sql, OptionalExtension};

const PARSER_VERSION: &str = "7";

const COLUMNS: &str = "reference, symbol, value, footprint, description, lcsc, lcsc_fallback, \
    pcbway, dnp, in_bom, in_pos_files";

pub struct NetCache {
    sql: Sql,
}

impl NetCache {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("cannot create {}", parent.display()))?;
        }
        let sql = Sql::open(path).with_context(|| format!("database {}", path.display()))?;
        sql.execute_batch(
            "CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);",
        )?;
        if version_of(&sql)?.as_deref() != Some(PARSER_VERSION) {
            make_anew(&sql)?;
        }
        Ok(Self { sql })
    }

    pub fn load_if_fresh(&self, hashes: &BTreeMap<String, String>) -> Result<Option<NetGraph>> {
        if version_of(&self.sql)?.as_deref() != Some(PARSER_VERSION) {
            return Ok(None);
        }
        let mut stmt = self.sql.prepare("SELECT path, hash FROM source_files")?;
        let stored: BTreeMap<String, String> = stmt
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_, _>>()?;
        if stored != *hashes || hashes.is_empty() {
            return Ok(None);
        }
        Ok(Some(self.read_graph()?))
    }

    pub fn store(&mut self, hashes: &BTreeMap<String, String>, graph: &NetGraph) -> Result<()> {
        let tx = self.sql.transaction()?;
        tx.execute("DELETE FROM source_files", [])?;
        tx.execute("DELETE FROM components", [])?;
        tx.execute("DELETE FROM variants", [])?;
        tx.execute("DELETE FROM copper_nets", [])?;
        tx.execute("DELETE FROM net_pins", [])?;
        for (path, hash) in hashes {
            tx.execute(
                "INSERT INTO source_files (path, hash) VALUES (?1, ?2)",
                params![path, hash],
            )?;
        }
        insert_components(&tx, None, &graph.components)?;
        for (name, components) in &graph.variants {
            tx.execute("INSERT INTO variants (name) VALUES (?1)", params![name])?;
            insert_components(&tx, Some(name), components)?;
        }
        {
            let mut insert_net =
                tx.prepare("INSERT INTO copper_nets (name, widths) VALUES (?1, ?2)")?;
            let mut insert_pin = tx.prepare(
                "INSERT INTO net_pins (net_id, reference, number, name) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for net in &graph.nets {
                insert_net.execute(params![net.name, encode_widths(&net.track_widths_mm)])?;
                let net_id = tx.last_insert_rowid();
                for pin in &net.pins {
                    insert_pin.execute(params![net_id, pin.reference, pin.number, pin.name])?;
                }
            }
        }
        tx.commit()?;
        Ok(())
    }

    fn read_graph(&self) -> Result<NetGraph> {
        let components = components_of(&self.sql, None)?;
        let mut names = self.sql.prepare("SELECT name FROM variants")?;
        let names = names.query_map([], |row| row.get(0))?;
        let mut variants: BTreeMap<String, Vec<Component>> = BTreeMap::new();
        for name in names {
            let name: String = name?;
            let own = components_of(&self.sql, Some(&name))?;
            variants.insert(name, own);
        }
        let mut nets = Vec::new();
        let mut pin_stmt = self
            .sql
            .prepare("SELECT reference, number, name FROM net_pins WHERE net_id = ?1")?;
        let mut net_stmt = self
            .sql
            .prepare("SELECT id, name, widths FROM copper_nets ORDER BY id")?;
        let net_rows = net_stmt.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        for row in net_rows {
            let (id, name, widths) = row?;
            let pins = pin_stmt
                .query_map([id], |row| {
                    Ok(Pin {
                        reference: row.get(0)?,
                        number: row.get(1)?,
                        name: row.get(2)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            nets.push(copper_net(&name, pins, decode_widths(&widths)));
        }
        Ok(NetGraph {
            components,
            nets,
            variants,
        })
    }
}

fn version_of(sql: &Sql) -> Result<Option<String>> {
    let query = "SELECT value FROM meta WHERE key = 'parser_version'";
    Ok(sql.query_row(query, [], |row| row.get(0)).optional()?)
}

/// Nothing in the file is worth to be carried over to another version.
fn make_anew(sql: &Sql) -> Result<()> {
    sql.execute_batch(
        "
        DROP TABLE IF EXISTS source_files;
        DROP TABLE IF EXISTS components;
        DROP TABLE IF EXISTS variants;
        DROP TABLE IF EXISTS copper_nets;
        DROP TABLE IF EXISTS net_pins;
        DROP TABLE IF EXISTS connections;
        CREATE TABLE source_files (path TEXT PRIMARY KEY, hash TEXT NOT NULL);
        CREATE TABLE variants (name TEXT PRIMARY KEY);
        CREATE TABLE components (
            variant TEXT,
            reference TEXT NOT NULL,
            symbol TEXT NOT NULL,
            value TEXT NOT NULL,
            footprint TEXT NOT NULL,
            description TEXT NOT NULL,
            lcsc TEXT,
            lcsc_fallback TEXT,
            pcbway TEXT,
            dnp INTEGER NOT NULL,
            in_bom INTEGER NOT NULL,
            in_pos_files INTEGER NOT NULL
        );
        CREATE TABLE copper_nets (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            widths TEXT NOT NULL
        );
        CREATE TABLE net_pins (
            net_id INTEGER NOT NULL,
            reference TEXT NOT NULL,
            number TEXT NOT NULL,
            name TEXT NOT NULL
        );
        ",
    )?;
    sql.execute(
        "INSERT OR REPLACE INTO meta (key, value) VALUES ('parser_version', ?1)",
        params![PARSER_VERSION],
    )?;
    Ok(())
}

/// Without a variant they are the usual parts.
fn insert_components(sql: &Sql, variant: Option<&str>, components: &[Component]) -> Result<()> {
    let mut insert = sql.prepare(&format!(
        "INSERT INTO components ({COLUMNS}, variant)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
    ))?;
    for own in components {
        insert.execute(params![
            own.reference,
            own.symbol,
            own.value,
            own.footprint,
            own.description,
            own.lcsc,
            own.lcsc_fallback,
            own.pcbway,
            own.dnp,
            own.in_bom,
            own.in_pos_files,
            variant,
        ])?;
    }
    Ok(())
}

fn components_of(sql: &Sql, variant: Option<&str>) -> Result<Vec<Component>> {
    let mut query = sql.prepare(&format!(
        "SELECT {COLUMNS} FROM components WHERE variant IS ?1 ORDER BY reference"
    ))?;
    let rows = query.query_map([variant], |row| {
        Ok(Component {
            reference: row.get(0)?,
            symbol: row.get(1)?,
            value: row.get(2)?,
            footprint: row.get(3)?,
            description: row.get(4)?,
            lcsc: row.get(5)?,
            lcsc_fallback: row.get(6)?,
            pcbway: row.get(7)?,
            dnp: row.get(8)?,
            in_bom: row.get(9)?,
            in_pos_files: row.get(10)?,
        })
    })?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn encode_widths(widths: &[f64]) -> String {
    widths
        .iter()
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(",")
}

fn decode_widths(text: &str) -> Vec<f64> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split(',')
        .filter_map(|item| item.parse().ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::net::copper_net;

    #[test]
    fn the_second_open_reads_sqlite() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-net-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("net.sqlite");
        let hashes = BTreeMap::from([("board.kicad_pcb".into(), "abc".into())]);
        let graph = NetGraph {
            components: vec![Component {
                reference: "R1".into(),
                symbol: "Device:R".into(),
                value: "10k".into(),
                footprint: String::new(),
                description: String::new(),
                lcsc: Some("C1".into()),
                lcsc_fallback: Some("C2".into()),
                pcbway: None,
                dnp: false,
                in_bom: false,
                in_pos_files: true,
            }],
            nets: vec![copper_net(
                "GND",
                vec![
                    pcbcraft_domain::net::Pin {
                        reference: "R1".into(),
                        number: "1".into(),
                        name: String::new(),
                    },
                    pcbcraft_domain::net::Pin {
                        reference: "C1".into(),
                        number: "2".into(),
                        name: String::new(),
                    },
                ],
                vec![0.25],
            )],
            variants: BTreeMap::from([
                ("Full".into(), Vec::new()),
                (
                    "Lite".into(),
                    vec![Component {
                        reference: "R1".into(),
                        value: "22k".into(),
                        dnp: true,
                        ..Component::default()
                    }],
                ),
            ]),
        };
        let mut cache = NetCache::open(&path).unwrap();
        assert!(cache.load_if_fresh(&hashes).unwrap().is_none());
        cache.store(&hashes, &graph).unwrap();
        let loaded = cache.load_if_fresh(&hashes).unwrap().unwrap();
        assert_eq!(loaded, graph);
        cache
            .sql
            .execute(
                "UPDATE meta SET value = '1' WHERE key = 'parser_version'",
                [],
            )
            .unwrap();
        assert!(cache.load_if_fresh(&hashes).unwrap().is_none());
        // Opened again, the file of another version is made anew.
        let mut cache = NetCache::open(&path).unwrap();
        cache.store(&hashes, &graph).unwrap();
        assert_eq!(cache.load_if_fresh(&hashes).unwrap(), Some(graph));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn every_net_reads_back_only_its_own_connections() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-net-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("net.sqlite");
        let hashes = BTreeMap::from([("board.kicad_pcb".into(), "abc".into())]);
        let pin = |reference: &str, number: &str| Pin {
            reference: reference.into(),
            number: number.into(),
            name: String::new(),
        };
        let graph = NetGraph {
            components: Vec::new(),
            nets: vec![
                copper_net("GND", vec![pin("R1", "1"), pin("C1", "2")], vec![0.25]),
                copper_net("VCC", vec![pin("R1", "2"), pin("C2", "1")], vec![0.5]),
                copper_net("NC", Vec::new(), Vec::new()),
                copper_net("unconnected-(U1-Pad5)", vec![pin("U1", "5")], Vec::new()),
            ],
            ..NetGraph::default()
        };
        let mut cache = NetCache::open(&path).unwrap();
        cache.store(&hashes, &graph).unwrap();
        let loaded = cache.load_if_fresh(&hashes).unwrap().unwrap();
        assert_eq!(loaded.nets.len(), 4);
        assert_eq!(loaded.nets[3].pins, vec![pin("U1", "5")]);
        for (stored, read) in graph.nets.iter().zip(&loaded.nets) {
            assert_eq!(read.name, stored.name);
            assert_eq!(read.connections, stored.connections, "{}", stored.name);
            assert_eq!(read.pins, stored.pins, "{}", stored.name);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
