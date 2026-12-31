mod shapes;
mod still;
mod bot;
mod remind;
mod search;
mod agenda;
mod ahead;
mod behind;
mod changes;
mod choose;
mod digest;
mod drawing;
mod local;
mod guard;
mod known;
mod live;
mod made;
mod pace;
mod proof;
#[cfg(all(test, windows))]
mod real_eye;
mod read;
mod recipes;
mod repeat;
mod reflex;
pub mod arena;
pub mod controller;
pub mod executor;
pub mod eye;
pub mod gate;
pub mod harness;
pub mod lens_flow;
pub mod prepare;
pub mod prompt;
pub mod sandbox;
pub mod task_record;
pub mod verify;

pub use arena::{run_dive_arena, ArenaReport, ArenaScenarioOutcome};
pub use executor::{ExecutedAction, ToolExecutor};
pub use harness::{AgentHarness, AgentRunOutcome, LiveStatus, SessionTurn};
pub use prompt::SYSTEM_PROMPT;
pub use sandbox::{
    run_sandbox_deterministic_tests, run_sandbox_window_process, run_test_case, SandboxHandle,
    TestCaseResult, TestMode,
};
pub use task_record::TaskRecord;

/// How many reminders are still to come.
pub fn reminders_to_come() -> usize { remind::to_come() }
