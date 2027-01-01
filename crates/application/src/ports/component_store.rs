use pcbcraft_domain::parts::{PartRecord, Supplier};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Usage {
    pub reference: String,
    pub supplier: Supplier,
    pub part_id: String,
}

/// A card as it was on the day when it was fetched.
#[derive(Debug, Clone, PartialEq)]
pub struct StoredCard {
    pub card: PartRecord,
    /// `2026-12-24T10:11:12Z`.
    pub fetched_at: String,
}

pub trait ComponentStore {
    fn part_ids(&self) -> anyhow::Result<Vec<(Supplier, String)>>;
    fn card(&self, supplier: Supplier, part_id: &str) -> anyhow::Result<Option<PartRecord>>;
    /// Every card with this catalog number. Suppliers are not part of the number.
    fn find(&self, part_id: &str) -> anyhow::Result<Vec<StoredCard>>;
    fn replace(
        &self,
        usage: &[Usage],
        fetched: &[PartRecord],
        drop_missing: bool,
    ) -> anyhow::Result<()>;
}
