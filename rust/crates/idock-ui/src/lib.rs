pub mod context_menu;
pub mod device;
pub mod dock_window;
pub mod flight;
mod fonts;
pub mod gallery;
pub mod glass_renderer;
pub mod ime;
pub mod menu_bar;
pub mod motion_fx;
pub mod panels;
pub mod runtime;
pub mod surface;
pub mod uia;
pub mod vector_art;
pub mod widgets;
mod picker_edit;
mod local_ink;
pub mod stage;

pub use idock_glass::compat::serve as serve_compat_capture;

#[test]
#[ignore = "stdio entry point for a child of the real UI test process"]
fn compat_capture_child() {
    if std::env::args().any(|a| a == "compat_capture_child") {
        let _ = serve_compat_capture();
    }
}
