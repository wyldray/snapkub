//! What a screen reader gets to know of a panel, and what it can do there. Every test opens a real
//! panel on a stage that nobody sees and looks at it through UI Automation, as Narrator does.

mod apart;
mod asking;
mod board;
mod client;
mod costs;
mod counts;
mod hearing;
mod lasting;
mod listener;
mod parts;
mod reading;
mod rig;

use std::time::Duration;

type Answer<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// How long a test waits for something that has to happen. Only a test that fails takes as long.
const PATIENCE: Duration = Duration::from_secs(30);
