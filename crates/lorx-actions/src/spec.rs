//! A planned job instance as the server stores it and a runner runs it (HAL-1611, HAL-1612):
//! everything needed to run it, with no need to read the workflow again.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::{
    plan::Instance,
    workflow::{Job, Step},
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JobSpec {
    /// The instance: `test (os=linux)`.
    pub id: String,
    pub job: String,
    pub matrix: BTreeMap<String, String>,
    pub steps: Vec<SpecStep>,
    pub env: BTreeMap<String, String>,
    pub image: Option<String>,
    pub timeout_secs: Option<u64>,
    pub cache: Vec<String>,
    /// See [`Job::cache_inputs`]. Absent in specs stored before it existed.
    #[serde(default)]
    pub cache_inputs: Vec<String>,
    pub artifacts: Vec<String>,
    pub secrets: Vec<String>,
    /// The runner label it asks for, if any.
    pub runner: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpecStep {
    pub name: String,
    pub run: String,
}

impl JobSpec {
    pub fn new(job: &Job, inst: &Instance) -> JobSpec {
        JobSpec {
            id: inst.id.clone(),
            job: job.name.clone(),
            matrix: inst.matrix.clone(),
            steps: job
                .steps
                .iter()
                .map(|s: &Step| SpecStep {
                    name: s.name.clone(),
                    run: s.run.clone(),
                })
                .collect(),
            env: job.env.clone(),
            image: job.image.clone(),
            timeout_secs: job.timeout_secs,
            cache: job.cache.clone(),
            cache_inputs: job.cache_inputs.clone(),
            artifacts: job.artifacts.clone(),
            secrets: job.secrets.clone(),
            runner: job.runner.clone(),
        }
    }

    /// The labels a runner needs to take it.
    pub fn labels(&self) -> Vec<String> {
        self.runner.iter().cloned().collect()
    }

    /// The job as the local runner takes it.
    pub fn to_job(&self) -> Job {
        let mut j = Job::new(self.job.clone(), 0);
        j.steps = self
            .steps
            .iter()
            .map(|s| Step {
                name: s.name.clone(),
                run: s.run.clone(),
                line: 0,
            })
            .collect();
        j.env = self.env.clone();
        j.image = self.image.clone();
        j.timeout_secs = self.timeout_secs;
        j.cache = self.cache.clone();
        j.cache_inputs = self.cache_inputs.clone();
        j.artifacts = self.artifacts.clone();
        j.secrets = self.secrets.clone();
        j.runner = self.runner.clone();
        j
    }

    /// The instance as the local runner takes it.
    pub fn to_instance(&self) -> Instance {
        Instance {
            id: self.id.clone(),
            job: self.job.clone(),
            matrix: self.matrix.clone(),
            needs: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Trigger, parse, plan};

    #[test]
    fn a_spec_carries_the_job_there_and_back() {
        let w = parse("t:\n  matrix:\n    os: [linux]\n  image: rust:1\n  timeout: 5m\n  env:\n    A: b\n  runner: gpu\n  steps:\n    - one\n    - name: two\n      run: echo 2\n").workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        let inst = &p.levels[0][0];
        let spec = JobSpec::new(&w.jobs["t"], inst);
        let back: JobSpec = serde_json::from_str(&serde_json::to_string(&spec).unwrap()).unwrap();
        assert_eq!(back, spec);
        assert_eq!(spec.id, "t (os=linux)");
        assert_eq!(spec.labels(), ["gpu"]);
        let j = spec.to_job();
        assert_eq!(
            (j.steps.len(), j.timeout_secs, j.image.as_deref()),
            (2, Some(300), Some("rust:1"))
        );
        assert_eq!(spec.to_instance().matrix["os"], "linux");
    }
}
