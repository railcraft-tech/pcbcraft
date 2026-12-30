use anyhow::Result;
use serde_json::{json, Value};

use super::super::scheduler::TestContext;
use super::super::validator::{ready_jobs, spec_schema, Job, ValidatorInterface};
use super::{power, unknown_nets, with_rails};

pub struct ResistorPower;

impl ValidatorInterface for ResistorPower {
    fn type_name(&self) -> &'static str {
        "ResistorPower"
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({ "project": project, "rails": {} })
    }

    fn knows_variants(&self) -> bool {
        true
    }

    fn schema(&self) -> Value {
        spec_schema(
            with_rails(json!({ "powerHeadroom": { "type": "number", "minimum": 1 } })),
            &["project", "rails"],
        )
    }

    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        unknown_nets(spec, &["rails"], ctx.graph)
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        Ok(ready_jobs(
            file_name,
            power(file_name, spec, ctx.graph, ctx.cards)?,
        ))
    }
}
