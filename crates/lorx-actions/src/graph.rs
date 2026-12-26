//! A plan drawn as a graph (HAL-1621): job instances as nodes, `needs` as edges, levels as
//! ranks, with jobs left out and scheduled ones beside it. Mermaid (renders in Markdown, on
//! Lorx and elsewhere) or Graphviz dot.

use std::fmt::Write;

use crate::plan::Plan;

/// How each node looks: what the cache would do with its steps, if known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeState {
    /// Would run.
    Runs,
    /// Every step's key has passed before: would be skipped.
    Cached,
    /// Some steps cached.
    PartlyCached,
}

/// A stable, safe identifier for a node: `n0`, `n1`... in plan order.
fn ids(plan: &Plan) -> Vec<(String, String)> {
    plan.instances()
        .enumerate()
        .map(|(i, inst)| (inst.id.clone(), format!("n{i}")))
        .collect()
}

fn escape(s: &str) -> String {
    s.replace('"', "'")
}

/// The plan in Mermaid: `flowchart LR`, a subgraph per level.
pub fn mermaid(plan: &Plan, state: impl Fn(&str) -> NodeState) -> String {
    let ids = ids(plan);
    let id_of = |key: &str| {
        ids.iter()
            .find(|(k, _)| k == key)
            .map(|(_, id)| id.as_str())
    };
    let mut out = String::from("flowchart LR\n");
    for (n, level) in plan.levels.iter().enumerate() {
        let _ = writeln!(out, "  subgraph L{} [\"Level {}\"]", n + 1, n + 1);
        for inst in level {
            let id = id_of(&inst.id).expect("every instance has an id");
            let _ = writeln!(out, "    {id}[\"{}\"]", escape(&inst.id));
        }
        out.push_str("  end\n");
    }
    for inst in plan.instances() {
        let to = id_of(&inst.id).expect("known");
        for need in &inst.needs {
            if let Some(from) = id_of(need) {
                let _ = writeln!(out, "  {from} --> {to}");
            }
        }
    }
    if !plan.skipped.is_empty() || !plan.scheduled.is_empty() {
        out.push_str("  subgraph out [\"Not in this run\"]\n");
        for (i, s) in plan.skipped.iter().enumerate() {
            let _ = writeln!(
                out,
                "    s{i}[\"{}: {}\"]",
                escape(&s.job),
                escape(&s.reason)
            );
        }
        for (i, (job, cron)) in plan.scheduled.iter().enumerate() {
            let _ = writeln!(
                out,
                "    c{i}[\"{} (scheduled {})\"]",
                escape(job),
                escape(cron)
            );
        }
        out.push_str("  end\n");
    }
    out.push_str("  classDef cached fill:#d9f2e3,stroke:#1f8a4c;\n  classDef partly fill:#eef7f1,stroke:#1f8a4c,stroke-dasharray:4 3;\n  classDef out fill:#f3f3f3,stroke:#999,color:#666;\n");
    for (key, id) in &ids {
        match state(key) {
            NodeState::Cached => {
                let _ = writeln!(out, "  class {id} cached");
            }
            NodeState::PartlyCached => {
                let _ = writeln!(out, "  class {id} partly");
            }
            NodeState::Runs => {}
        }
    }
    if !plan.skipped.is_empty() || !plan.scheduled.is_empty() {
        out.push_str("  class out out\n");
    }
    out
}

/// The plan in Graphviz dot: left to right, a rank per level.
pub fn dot(plan: &Plan, state: impl Fn(&str) -> NodeState) -> String {
    let ids = ids(plan);
    let id_of = |key: &str| {
        ids.iter()
            .find(|(k, _)| k == key)
            .map(|(_, id)| id.as_str())
    };
    let mut out = String::from(
        "digraph plan {\n  rankdir=LR;\n  node [shape=box, style=rounded, fontname=\"Helvetica\"];\n",
    );
    for (n, level) in plan.levels.iter().enumerate() {
        let _ = writeln!(
            out,
            "  subgraph cluster_{} {{\n    label=\"Level {}\";",
            n + 1,
            n + 1
        );
        for inst in level {
            let id = id_of(&inst.id).expect("known");
            let style = match state(&inst.id) {
                NodeState::Cached => ", style=\"rounded,filled\", fillcolor=\"#d9f2e3\"",
                NodeState::PartlyCached => ", style=\"rounded,dashed\"",
                NodeState::Runs => "",
            };
            let _ = writeln!(out, "    {id} [label=\"{}\"{style}];", escape(&inst.id));
        }
        out.push_str("  }\n");
    }
    for inst in plan.instances() {
        let to = id_of(&inst.id).expect("known");
        for need in &inst.needs {
            if let Some(from) = id_of(need) {
                let _ = writeln!(out, "  {from} -> {to};");
            }
        }
    }
    for (i, s) in plan.skipped.iter().enumerate() {
        let _ = writeln!(
            out,
            "  s{i} [label=\"{}\\n{}\", color=gray, fontcolor=gray];",
            escape(&s.job),
            escape(&s.reason)
        );
    }
    for (i, (job, cron)) in plan.scheduled.iter().enumerate() {
        let _ = writeln!(
            out,
            "  c{i} [label=\"{}\\nscheduled {}\", color=gray, fontcolor=gray];",
            escape(job),
            escape(cron)
        );
    }
    out.push_str("}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Trigger, parse, plan};

    #[test]
    fn the_sample_draws_as_levels_and_edges() {
        let w = parse(include_str!("../tests/fixtures/design-sample.yml")).workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: Some(vec!["README.md".into()]),
            },
        );
        let m = mermaid(&p, |k| {
            if k == "fmt" {
                NodeState::Cached
            } else {
                NodeState::Runs
            }
        });
        assert!(m.starts_with("flowchart LR\n"));
        assert!(m.contains("subgraph L1 [\"Level 1\"]"));
        assert!(m.contains("n0[\"fmt\"]"));
        assert!(m.contains("n2[\"test (os=linux)\"]"));
        assert!(m.contains("n0 --> n2"), "{m}");
        assert!(m.contains("class n0 cached"));
        assert!(
            m.contains("build-bit: nothing changed under"),
            "skipped jobs are shown: {m}"
        );
        assert!(m.contains("nightly (scheduled 0 3 * * *)"));
        let d = dot(&p, |_| NodeState::Runs);
        assert!(d.starts_with("digraph plan {"));
        assert!(d.contains("n0 -> n2;"));
        assert!(d.contains("label=\"Level 2\""));
    }

    #[test]
    fn quotes_in_ids_are_escaped_and_partly_cached_is_marked() {
        let w = parse("t:\n  matrix:\n    os: [linux]\n  run: echo\n").workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: None,
            },
        );
        let m = mermaid(&p, |_| NodeState::PartlyCached);
        assert!(m.contains("class n0 partly"), "{m}");
        let d = dot(&p, |_| NodeState::Cached);
        assert!(d.contains("fillcolor=\"#d9f2e3\""), "{d}");
        assert!(d.contains("style=\"rounded,filled\""), "{d}");
    }

    #[test]
    fn an_empty_plan_still_draws_a_graph() {
        let p = Plan {
            levels: vec![],
            skipped: vec![],
            scheduled: vec![],
            problems: vec![],
        };
        let m = mermaid(&p, |_| NodeState::Runs);
        assert!(m.starts_with("flowchart LR\n"));
        assert!(!m.contains("subgraph"));
        let d = dot(&p, |_| NodeState::Runs);
        assert!(d.starts_with("digraph plan {"));
        assert!(d.ends_with("}\n"));
    }

    #[test]
    fn skipped_and_scheduled_appear_without_running_jobs() {
        let w = parse(
            "docs:\n  paths: [docs/**]\n  run: echo\n\
             nightly:\n  on: schedule 0 3 * * *\n  run: echo\n",
        )
        .workflow;
        let p = plan(
            &w,
            &Trigger::Push {
                branch: "main".into(),
                changed: Some(vec!["README.md".into()]),
            },
        );
        let m = mermaid(&p, |_| NodeState::Runs);
        assert!(m.contains("Not in this run"), "{m}");
        assert!(m.contains("docs:"), "{m}");
        assert!(m.contains("nightly (scheduled"), "{m}");
        let d = dot(&p, |_| NodeState::Runs);
        assert!(d.contains("scheduled 0 3 * * *"), "{d}");
    }
}
