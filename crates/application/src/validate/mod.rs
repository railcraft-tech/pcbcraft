mod attributes;
mod availability;
mod baseline;
mod board_stack;
mod copper;
mod cpl_rotation;
mod drc;
mod electrical;
mod emc;
mod enumeration;
mod erc;
mod footprint_sync;
mod frequency_response;
mod init;
mod jlcpcb_dfm;
mod limits;
mod logic;
mod metal_clearance;
mod models;
mod net_names;
mod over_time;
mod pad_mask;
mod port_immunity;
mod radio_integration;
mod report;
mod routing_angles;
mod scheduler;
mod simulation;
mod skip;
mod spatial;
mod spectrum_limits;
mod thermal_vias;
mod validator;

pub use availability::PartAvailability;
pub use baseline::{Baseline, BaselineCounts, Comparison};
pub use drc::DrcValidator;
pub use erc::ErcValidator;
pub use init::{relative_path, write_one, write_scaffold};
pub(crate) use jlcpcb_dfm::body_shapes;
pub use jlcpcb_dfm::{smallest, Smallest, JLCPCBDFM};
pub use report::{FindingSeverity, FoundIn, RunReport, TestName, TestResult};
pub use scheduler::{
    known_types, order, run_tests, run_tests_skipping, schema_problems, LoadedTest, RunTotals,
    TestContext,
};
pub use validator::{find as find_validator, ValidatorInterface};
