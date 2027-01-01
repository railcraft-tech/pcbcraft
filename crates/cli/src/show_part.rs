//! JSON view of a card, from the catalog or from the local component database.

use pcbcraft_application::ports::StoredCard;
use pcbcraft_domain::parts::PartRecord;
use serde_json::{json, Value};

/// One card of the database as an object, or several as an array. Each says when it
/// was fetched, because its stock and its price are of that day.
pub fn cards_json(stored: &[StoredCard]) -> Value {
    let mut cards: Vec<Value> = stored.iter().map(stored_json).collect();
    match cards.len() {
        1 => cards.remove(0),
        _ => Value::Array(cards),
    }
}

fn stored_json(stored: &StoredCard) -> Value {
    let mut card = record_json(&stored.card);
    card["fetchedAt"] = json!(stored.fetched_at);
    card
}

/// Search results are always an array, including when one part matched.
pub fn list_json(records: &[PartRecord]) -> Value {
    Value::Array(records.iter().map(record_json).collect())
}

fn record_json(record: &PartRecord) -> Value {
    json!({
        "supplier": record.supplier.as_str(),
        "part": record.part_id,
        "mpn": record.mpn,
        "manufacturer": record.manufacturer,
        "package": record.package,
        "category": record.category,
        "description": record.description,
        "stock": record.stock,
        "price": record.price,
        "priceQuantity": record.price_quantity,
        "library": record.library,
        "parameters": record.parameters.iter().map(|param| json!({
            "name": param.name,
            "value": param.value,
            "si": param.si,
        })).collect::<Vec<_>>()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::parts::{ElecParam, Supplier};

    #[test]
    fn one_card_is_a_json_object_with_every_parameter() {
        let card = PartRecord {
            supplier: Supplier::Lcsc,
            part_id: "C123".into(),
            mpn: "RC0603".into(),
            manufacturer: "Yageo".into(),
            package: "0603".into(),
            category: "Resistors".into(),
            description: "10k".into(),
            stock: Some(20),
            price: Some(0.01),
            price_quantity: Some(1),
            library: Some("basic".into()),
            parameters: vec![
                ElecParam {
                    name: "Resistance".into(),
                    value: "10 kΩ".into(),
                    si: Some(10_000.0),
                },
                ElecParam {
                    name: "Dielectric".into(),
                    value: "-".into(),
                    si: None,
                },
            ],
        };
        assert!(list_json(std::slice::from_ref(&card))[0]
            .get("fetchedAt")
            .is_none());
        let fetched_at = "2026-12-24T10:11:12Z".to_string();
        let value = cards_json(&[StoredCard { card, fetched_at }]);
        assert_eq!(value["fetchedAt"], "2026-12-24T10:11:12Z");
        assert_eq!(value["supplier"], "lcsc");
        assert_eq!(value["part"], "C123");
        assert_eq!(value["parameters"][0]["name"], "Resistance");
        assert_eq!(value["parameters"][0]["si"], 10_000.0);
        assert!(value["parameters"][1]["si"].is_null());
    }
}
