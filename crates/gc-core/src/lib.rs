//! Agent Control engine.
//!
//! Hook reports from Claude Code go in; a list of agents with desks and
//! states comes out. No windows, no network. The menu bar, the popout and the
//! office all draw from `Office`.

pub mod describe;
pub mod event;
pub mod office;

pub use event::{AppAction, AppEnvelope, Envelope, HookEvent, Record};
pub use office::{Agent, Ask, Choice, Closed, Counts, Note, Office, Repo, State, Ticket, TitleSource, WaitKind};
