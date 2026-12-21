//! JSON view of one card from the local component database.

use pcbcraft_domain::parts::PartRecord;
use serde_json::{json, Value};

/// One card as an object, or several as an array.
pub fn cards_json(records: &[PartRecord]) -> Value {
    match records {
        [one] => record_json(one),
        many => list_json(many),
    }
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
        let value = cards_json(&[PartRecord {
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
        }]);
        assert_eq!(value["supplier"], "lcsc");
        assert_eq!(value["part"], "C123");
        assert_eq!(value["parameters"][0]["name"], "Resistance");
        assert_eq!(value["parameters"][0]["si"], 10_000.0);
        assert!(value["parameters"][1]["si"].is_null());
    }
}
