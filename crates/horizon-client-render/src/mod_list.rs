//! Installed mod state shared with launcher preparation.
pub use horizon_mod_package::mod_list::*;

/// Fixed native modules compiled into Android APKs, all opt-in.
pub const ANDROID_BUNDLED: [(&str, &str, &str); 4] = [
    (
        "zoom",
        "Zoom",
        "Hold Z to zoom; configurable in Options > Mods",
    ),
    (
        "minimap",
        "Minimap",
        "A configurable map in the screen corner",
    ),
    (
        "recipes",
        "Recipes",
        "Item recipes and uses beside the inventory",
    ),
    (
        "smartf3",
        "SmartF3",
        "Configurable modules for the F3 debug screen",
    ),
];
