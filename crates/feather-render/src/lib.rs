//! Direct2D 1.1 + DirectWrite 渲染层。

pub mod offscreen;
pub mod renderer;
pub mod theme;

pub use offscreen::WicCanvas;
pub use renderer::{Renderer, RichRun, TextSpan};
pub use theme::Theme;
