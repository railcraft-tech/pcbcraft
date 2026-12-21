//! Live stock for the availability test: one catalog request per part number
//! per run, however many tests or rows name it.

use std::collections::HashMap;
use std::sync::Mutex;

use anyhow::Result;
use pcbcraft_application::ports::PartStock;
use pcbcraft_domain::parts::{Supplier, SupplierCatalog};

use crate::{LcscCatalog, PcbwayCatalog};

/// [`PartStock`] over the LCSC and PCBWay catalogs.
#[derive(Default)]
pub struct LiveStock {
    lcsc: LcscCatalog,
    pcbway: PcbwayCatalog,
    seen: StockMemo,
}

impl PartStock for LiveStock {
    fn lookup(&self, supplier: Supplier, part_id: &str) -> Result<Option<u64>> {
        self.seen.get_or(supplier, part_id, || {
            let records = match supplier {
                Supplier::Lcsc => self.lcsc.fetch(&[part_id.to_string()])?,
                Supplier::Pcbway => self.pcbway.fetch(&[part_id.to_string()])?,
            };
            Ok(records.into_iter().next().and_then(|record| record.stock))
        })
    }
}

/// Answers by supplier and upper-case part number. A failure is kept too, so
/// a part that is not in the catalog is asked about once.
type StockAnswers = HashMap<(Supplier, String), Result<Option<u64>, String>>;

#[derive(Default)]
struct StockMemo(Mutex<StockAnswers>);

impl StockMemo {
    fn get_or(
        &self,
        supplier: Supplier,
        part_id: &str,
        lookup: impl FnOnce() -> Result<Option<u64>>,
    ) -> Result<Option<u64>> {
        let key = (supplier, part_id.trim().to_ascii_uppercase());
        if let Some(answer) = self.0.lock().expect("stock memo").get(&key) {
            return answer.clone().map_err(anyhow::Error::msg);
        }
        let answer = lookup().map_err(|err| format!("{err:#}"));
        self.0
            .lock()
            .expect("stock memo")
            .insert(key, answer.clone());
        answer.map_err(anyhow::Error::msg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn a_part_id_is_looked_up_once_per_run() {
        let memo = StockMemo::default();
        let calls = Cell::new(0);
        let lookup = || {
            calls.set(calls.get() + 1);
            Ok(Some(7))
        };
        assert_eq!(memo.get_or(Supplier::Lcsc, "C1", lookup).unwrap(), Some(7));
        assert_eq!(memo.get_or(Supplier::Lcsc, "c1", lookup).unwrap(), Some(7));
        assert_eq!(
            memo.get_or(Supplier::Pcbway, "C1", lookup).unwrap(),
            Some(7)
        );
        assert_eq!(calls.get(), 2);

        let failing = || {
            calls.set(calls.get() + 1);
            anyhow::bail!("LCSC has no part C2")
        };
        assert!(memo.get_or(Supplier::Lcsc, "C2", failing).is_err());
        let err = memo.get_or(Supplier::Lcsc, "C2", failing).unwrap_err();
        assert!(err.to_string().contains("no part C2"), "{err}");
        assert_eq!(calls.get(), 3);
    }
}
