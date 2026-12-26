//! The actions engine (HAL-1505): `.lorx/ci.yml` read into a workflow with every problem placed
//! on its line, planned into levels for a trigger, and each step keyed by its inputs so work
//! that already passed is not done again. `bit run` uses it locally; the runners, remotely.

pub mod cache;
pub mod condition;
pub mod graph;
pub mod local;
pub mod plan;
pub mod secrets;
pub mod spec;
pub mod tools;
pub mod workflow;
pub mod workflows;
pub mod yaml;

pub use plan::{Facts, Instance, MAX_MATRIX, Plan, Skipped, Trigger, facts, plan};
pub use workflow::{Job, Parsed, Problem, Severity, Step, Workflow, parse};
