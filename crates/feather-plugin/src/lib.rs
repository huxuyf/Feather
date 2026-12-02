//! 油猴式 JS 插件宿主：每插件独立 QuickJS Runtime + Context。

pub mod host;
pub mod manifest;

pub use host::{
    EventOutcome, HostEvent, PluginHost, PluginInfo, PluginOp, PluginSnapshot, SelectionInfo, UiKind,
};
pub use manifest::{
    api_supported, matches_file, parse_manifest, MenuPlacement, PluginManifest, API_VERSION,
};
pub use crossbeam_channel::{Receiver, Sender};
