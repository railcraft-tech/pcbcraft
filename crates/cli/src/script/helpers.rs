//! Functions that fill the gaps the tools leave: the run itself, files, CSV,
//! outline geometry, and component values.

use std::rc::Rc;

use pcbcraft_application::geometry::outline_from_json;
use pcbcraft_domain::circuit::{read, Unit};
use pcbcraft_domain::geometry::outline_window;
use pcbcraft_domain::parts::parse_quantity;
use rhai::{Array, Blob, Dynamic, Map, FLOAT};

use crate::commands::output::{wrote, Artifact};

use super::api::Registrar;
use super::{convert, fail, Fallible, Session};

pub fn register(registrar: &mut Registrar, session: &Rc<Session>) {
    let run = Rc::clone(session);
    registrar.function("cwd", move || run.cwd().display().to_string());
    let clock = session.clock;
    registrar.function("elapsed", move || clock.elapsed().as_secs_f64());
    registrar.function("time_left", move || clock.left().as_secs_f64());
    let run = Rc::clone(session);
    registrar.function("emit", move |value: Dynamic| run.emit(value));

    let files = Rc::clone(session);
    registrar.function("read_text", move |path: &str| -> Fallible<String> {
        let path = files.path_to_read(path).map_err(fail)?;
        std::fs::read_to_string(&path).map_err(|err| fail(format!("{}: {err}", path.display())))
    });
    let files = Rc::clone(session);
    registrar.function("read_blob", move |path: &str| -> Fallible<Blob> {
        let path = files.path_to_read(path).map_err(fail)?;
        std::fs::read(&path).map_err(|err| fail(format!("{}: {err}", path.display())))
    });
    let files = Rc::clone(session);
    registrar.function(
        "write_text",
        move |path: &str, text: &str| -> Fallible<String> {
            let path = files.path_to_write(path).map_err(fail)?;
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(fail)?;
            }
            std::fs::write(&path, text)
                .map_err(|err| fail(format!("{}: {err}", path.display())))?;
            files.charge(text.len()).map_err(fail)?;
            files.note(&wrote(&path));
            Ok(path.display().to_string())
        },
    );

    registrar.function("parse_csv", |text: &str| parse_csv(text));
    registrar.function("parse_csv", |artifact: Artifact| -> Fallible<Array> {
        parse_csv(
            artifact
                .text()
                .ok_or_else(|| fail(format!("{} is not text", artifact.name)))?,
        )
    });
    registrar.function("to_csv", |rows: Array| to_csv(&rows, None));
    registrar.function("to_csv", |rows: Array, columns: Array| {
        to_csv(&rows, Some(&columns))
    });

    // Rhai has one for maps only, which writes the name of a type for each value
    // that is no plain data.
    registrar.function("to_json", |value: Map| json_of(&value.into()));
    registrar.function("to_json", |value: Array| json_of(&value.into()));

    registrar.function("bounds", |outline: Map| -> Fallible<Map> {
        let window = outline_window(&outline_of(outline)?);
        let mut map = Map::new();
        map.insert("xMin".into(), window.x_min.into());
        map.insert("xMax".into(), window.x_max.into());
        map.insert("yMin".into(), window.y_min.into());
        map.insert("yMax".into(), window.y_max.into());
        Ok(map)
    });
    registrar.function("centre", |outline: Map| -> Fallible<Array> {
        let window = outline_window(&outline_of(outline)?);
        Ok(vec![
            ((window.x_min + window.x_max) / 2.0).into(),
            ((window.y_min + window.y_max) / 2.0).into(),
        ])
    });

    registrar.function("parse_value", |text: &str| -> Fallible<FLOAT> {
        // The values of a catalog have no times and frequencies.
        let others = [Unit::Second, Unit::Hertz];
        let written = |unit: &Unit| {
            text.trim_end()
                .ends_with(['s', 'z'])
                .then(|| read(text, *unit))
        };
        match parse_quantity(text) {
            Ok(quantity) => Ok(quantity.si),
            Err(err) => {
                let mut read = others.iter().filter_map(written).filter_map(Result::ok);
                read.next().ok_or_else(|| fail(err))
            }
        }
    });
}

fn json_of(value: &Dynamic) -> Fallible<String> {
    Ok(convert::to_json(value).map_err(fail)?.to_string())
}

fn outline_of(outline: Map) -> Fallible<pcbcraft_domain::geometry::Outline> {
    let value = convert::to_json(&outline.into()).map_err(fail)?;
    outline_from_json(&value).map_err(fail)
}

fn parse_csv(text: &str) -> Fallible<Array> {
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let headers = reader.headers().map_err(fail)?.clone();
    reader
        .records()
        .map(|record| {
            let record = record.map_err(fail)?;
            Ok(headers
                .iter()
                .zip(record.iter())
                .map(|(key, value)| (key.into(), value.into()))
                .collect::<Map>()
                .into())
        })
        .collect()
}

/// CSV with `columns` in that order, or every key of the rows sorted by name.
fn to_csv(rows: &Array, columns: Option<&Array>) -> Fallible<String> {
    let maps = rows
        .iter()
        .map(|row| {
            row.read_lock::<Map>()
                .map(|map| map.clone())
                .ok_or_else(|| fail("to_csv takes an array of maps"))
        })
        .collect::<Fallible<Vec<Map>>>()?;
    let columns: Vec<String> = match columns {
        Some(columns) => columns.iter().map(|column| column.to_string()).collect(),
        None => {
            let mut keys: Vec<String> = maps
                .iter()
                .flat_map(|map| map.keys().map(|key| key.to_string()))
                .collect();
            keys.sort();
            keys.dedup();
            keys
        }
    };
    let mut writer = csv::Writer::from_writer(Vec::new());
    writer.write_record(&columns).map_err(fail)?;
    for map in &maps {
        let record = columns.iter().map(|column| match map.get(column.as_str()) {
            Some(value) if !value.is_unit() => value.to_string(),
            _ => String::new(),
        });
        writer.write_record(record).map_err(fail)?;
    }
    let bytes = writer.into_inner().map_err(fail)?;
    String::from_utf8(bytes).map_err(fail)
}
