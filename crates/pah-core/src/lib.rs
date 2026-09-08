//! Platform-independent core of `pressandhold`.
//!
//! Everything in this crate is pure: no OS calls, no threads, no clock. The
//! platform backends (`pah-win`, and later the IBus/Fcitx5 engine) feed it
//! [`Event`]s and act on the [`Action`]s it returns. That is what makes the
//! behaviour testable on any machine, including CI runners that have no
//! keyboard at all.

pub mod config;
pub mod event;
pub mod machine;
pub mod table;

pub use config::{backup_dir, config_path, Config, Mode};
pub use event::{Action, Event, KeyEvent, KeySym, Mods, Response, Verdict};
pub use machine::Machine;
pub use table::{AccentTable, TableError};
