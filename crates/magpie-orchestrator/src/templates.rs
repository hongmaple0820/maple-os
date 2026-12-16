use crate::models::{CollabMode, ModeTemplate, StarterTaskTemplate};

/// Returns all 6 built-in multi-agent collaboration mode presets with starter task DAGs.
pub fn list_mode_templates() -> Vec<ModeTemplate> {
    vec![
        ModeTemplate {
            mode: CollabMode::ManagerWorker,
            name: "Manager / Worker".to_string(),
            description: "Coordinator scopes the objective, dispatches parallel worker slices, and verifies the integrated result.".to_string(),
            starter_tasks: vec![
                StarterTaskTemplate {
                    key: "scope".to_string(),
                    title: "Scope Objective & Split Slices".to_string(),
                    role: "coordinator".to_string(),
                    spec_md: "Decompose the objective into independent worker slices with explicit acceptance criteria.".to_string(),
                    deps: vec![],
                },
                StarterTaskTemplate {
                    key: "worker_a".to_string(),
                    title: "Implement Worker Slice A".to_string(),
                    role: "worker".to_string(),
                    spec_md: "Execute the first scoped work unit in an isolated worktree and report artifacts.".to_string(),
                    deps: vec!["scope".to_string()],
                },
                StarterTaskTemplate {
                    key: "worker_b".to_string(),
                    title: "Implement Worker Slice B".to_string(),
                    role: "worker".to_string(),
                    spec_md: "Execute the second scoped work unit in parallel without overlapping file ownership.".to_string(),
                    deps: vec!["scope".to_string()],
                },
                StarterTaskTemplate {
                    key: "verify".to_string(),
                    title: "Integrate & Verify Deliverables".to_string(),
                    role: "verifier".to_string(),
                    spec_md: "Verify both worker outputs against integration tests and summarize completion.".to_string(),
                    deps: vec!["worker_a".to_string(), "worker_b".to_string()],
                },
            ],
        },
        ModeTemplate {
            mode: CollabMode::PlannerExec,
            name: "Planner / Executor".to_string(),
            description: "Planner authors a verified execution specification before the executor applies changes and runs checks.".to_string(),
            starter_tasks: vec![
                StarterTaskTemplate {
                    key: "plan".to_string(),
                    title: "Author Execution Plan".to_string(),
                    role: "planner".to_string(),
                    spec_md: "Analyze affected modules and produce a step-by-step plan with rollback notes.".to_string(),
                    deps: vec![],
                },
                StarterTaskTemplate {
                    key: "execute".to_string(),
                    title: "Execute Approved Plan".to_string(),
                    role: "executor".to_string(),
                    spec_md: "Implement the planned changes cleanly and record modified files.".to_string(),
                    deps: vec!["plan".to_string()],
                },
                StarterTaskTemplate {
                    key: "check".to_string(),
                    title: "Verify Build & Tests".to_string(),
                    role: "verifier".to_string(),
                    spec_md: "Run the test suite and confirm zero regressions before closing the run.".to_string(),
                    deps: vec!["execute".to_string()],
                },
            ],
        },
        ModeTemplate {
            mode: CollabMode::ResearchReview,
            name: "Research / Review".to_string(),
            description: "Researcher gathers codebase and external evidence, reviewer audits assumptions, and coordinator synthesizes.".to_string(),
            starter_tasks: vec![
                StarterTaskTemplate {
                    key: "research".to_string(),
                    title: "Gather Codebase & Spec Evidence".to_string(),
                    role: "researcher".to_string(),
                    spec_md: "Collect verified facts, call sites, constraints, and open risks.".to_string(),
                    deps: vec![],
                },
                StarterTaskTemplate {
                    key: "review".to_string(),
                    title: "Audit Findings & Edge Cases".to_string(),
                    role: "reviewer".to_string(),
                    spec_md: "Challenge unsupported claims and check security, honesty, and edge-case coverage.".to_string(),
                    deps: vec!["research".to_string()],
                },
                StarterTaskTemplate {
                    key: "synthesize".to_string(),
                    title: "Synthesize Final Decision Brief".to_string(),
                    role: "coordinator".to_string(),
                    spec_md: "Combine verified findings and review feedback into an actionable brief.".to_string(),
                    deps: vec!["review".to_string()],
                },
            ],
        },
        ModeTemplate {
            mode: CollabMode::ParallelAgents,
            name: "Parallel Agents".to_string(),
            description: "Fan out independent workstreams concurrently and converge into a single verification barrier.".to_string(),
            starter_tasks: vec![
                StarterTaskTemplate {
                    key: "stream_1".to_string(),
                    title: "Parallel Workstream 1".to_string(),
                    role: "worker".to_string(),
                    spec_md: "Deliver isolated module 1 independently.".to_string(),
                    deps: vec![],
                },
                StarterTaskTemplate {
                    key: "stream_2".to_string(),
                    title: "Parallel Workstream 2".to_string(),
                    role: "worker".to_string(),
                    spec_md: "Deliver isolated module 2 independently.".to_string(),
                    deps: vec![],
                },
                StarterTaskTemplate {
                    key: "stream_3".to_string(),
                    title: "Parallel Workstream 3".to_string(),
                    role: "worker".to_string(),
                    spec_md: "Deliver isolated module 3 independently.".to_string(),
                    deps: vec![],
                },
                StarterTaskTemplate {
                    key: "converge".to_string(),
                    title: "Converge & Cross-Check".to_string(),
                    role: "integrator".to_string(),
                    spec_md: "Verify contracts across all parallel streams and finalize the run.".to_string(),
                    deps: vec![
                        "stream_1".to_string(),
                        "stream_2".to_string(),
                        "stream_3".to_string(),
                    ],
                },
            ],
        },
        ModeTemplate {
            mode: CollabMode::Pipeline,
            name: "Pipeline".to_string(),
            description: "Sequential 4-stage assembly line (Analyze -> Build -> Test -> Package) respecting depth <= 3.".to_string(),
            starter_tasks: vec![
                StarterTaskTemplate {
                    key: "analyze".to_string(),
                    title: "Stage 1: Analyze Inputs".to_string(),
                    role: "analyzer".to_string(),
                    spec_md: "Inspect requirements and lock down input/output contracts.".to_string(),
                    deps: vec![],
                },
                StarterTaskTemplate {
                    key: "build".to_string(),
                    title: "Stage 2: Build Artifacts".to_string(),
                    role: "builder".to_string(),
                    spec_md: "Implement the core artifact according to Stage 1 contracts.".to_string(),
                    deps: vec!["analyze".to_string()],
                },
                StarterTaskTemplate {
                    key: "test".to_string(),
                    title: "Stage 3: Automated Verification".to_string(),
                    role: "tester".to_string(),
                    spec_md: "Execute unit and integration tests against the Stage 2 build.".to_string(),
                    deps: vec!["build".to_string()],
                },
                StarterTaskTemplate {
                    key: "package".to_string(),
                    title: "Stage 4: Finalize Delivery".to_string(),
                    role: "releaser".to_string(),
                    spec_md: "Produce final release notes and delivery checklist.".to_string(),
                    deps: vec!["test".to_string()],
                },
            ],
        },
        ModeTemplate {
            mode: CollabMode::HumanInTheLoop,
            name: "Human In The Loop".to_string(),
            description: "Agent prepares a concrete proposal, pauses at a fenced DecisionGate for human approval, then applies changes.".to_string(),
            starter_tasks: vec![
                StarterTaskTemplate {
                    key: "propose".to_string(),
                    title: "Draft Proposal & Risk Assessment".to_string(),
                    role: "planner".to_string(),
                    spec_md: "Prepare exact diff plan and surface risk tier for human review.".to_string(),
                    deps: vec![],
                },
                StarterTaskTemplate {
                    key: "gate".to_string(),
                    title: "Human Decision Gate Sign-Off".to_string(),
                    role: "reviewer".to_string(),
                    spec_md: "Open fenced DecisionGate and await explicit human approval or rejection.".to_string(),
                    deps: vec!["propose".to_string()],
                },
                StarterTaskTemplate {
                    key: "apply".to_string(),
                    title: "Apply Approved Action".to_string(),
                    role: "executor".to_string(),
                    spec_md: "Execute the approved action and verify post-conditions.".to_string(),
                    deps: vec!["gate".to_string()],
                },
            ],
        },
    ]
}
