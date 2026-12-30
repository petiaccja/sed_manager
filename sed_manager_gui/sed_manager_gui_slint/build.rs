//L-----------------------------------------------------------------------------
//L Copyright (C) Péter Kardos
//L Please refer to the full license distributed with this software.
//L-----------------------------------------------------------------------------

fn main() {
    // Slint debug info is needed by `i-slint-backend-testing`'s `ElementHandle` API.
    // It would be better to add this only in test builds, but it's needed for both
    // debug and release.
    let config = slint_build::CompilerConfiguration::new().with_debug_info(true);
    slint_build::compile_with_config("ui/app", config).expect("Slint build failed");
}
