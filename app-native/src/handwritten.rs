#![forbid(unsafe_code)]

use slint::ComponentHandle;

pub fn run() -> Result<(), slint::PlatformError> {
    super::generated::MainWindow::new()?.run()
}
