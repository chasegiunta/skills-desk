//! Skills: a desktop manager for agent skills installed with `npx skills`.

pub mod app;
pub mod cli;
pub mod config;
mod skill_list;
pub mod updater;

gpui_kit::actions!(skills_desk, [Refresh, Quit, CheckForUpdates]);
