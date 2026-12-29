pub mod api;
pub mod blocks;
pub mod border;
pub mod claiming;
pub mod config;
pub mod economy;
pub mod help;
pub mod model;
pub mod perms;
pub mod piston;
pub mod pvault;
pub mod storage;

#[cfg(target_arch = "wasm32")]
mod plugin;
