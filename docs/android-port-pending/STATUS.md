# Android port onto current upstream Horizon: status

Base: `upstream/main` (d1e0845e1f, 2026-12-06). Check with:

    cargo check -p horizon-android --target aarch64-linux-android

NDK r27c is needed (`CC_aarch64_linux_android=aarch64-linux-android28-clang`).

## Compiles
The engine crates (core, world, protocol, shaders, render, input, client-lib, port-pack) build for
Android with the Android layer on top: launcher UI (`android/`), touch HUD (`touch_ui.rs`,
`horizon-client-render/src/touch*`), SAF/documents, updater, `android_runtime`, clipboard hooks.

## Remaining errors in `horizon-android` (about 33)
- `game.rs`: `android_game`, `android_reset_bundled_mods` and the ~2300 added lines of Android input
  handling (touch, virtual mouse, keypad menu, hardware keys). Upstream moved the window handler to
  `crates/horizon-client/src/game/runtime/window_handler.rs`; re-apply from
  `crates_horizon-client_src_game.rs.patch` there.
- Renderer glue: `loading_renderer`, `loading_frame`, `set_loading_ui`, `suspend_surface`,
  `ResourceSource`, `UiResources` fields (see `launcher.rs`, `launcher_pages.rs`).
- Bundled mods (Zoom, Minimap, Recipes, SmartF3): `code/android_bundled*` is parked outside the build.
  Upstream replaced the native-hook system; port to the new mod API.
- Shader packs: `horizon_shader_api::builtin_shader_pack` / `all_horizon_shader_packs`
  (`crates_horizon-shader-api_src_package.rs.patch`).
- Launcher browser (`launcher/src/browser/horizon.rs`): `Capabilities::iter`, `Version::api_level`.
- `horizon_port_pack::net::socks`, `discord_presence`, `keypad`, `horizon_mods::api_level`.
- Diagnostics: `spans::record_timings` / `drain_timings` are stubs.

## Android patches not applied
`*.patch` here are the Android fork's changes (relative to the merge base) for files where
upstream also changed. Notably `gfx.rs`, `pack_post.rs`, `mesher/sides.rs`: GLES fallback, dynamic
resolution, upload budget. The new files `gfx/frame_scale.rs`, `upload_budget.rs`,
`opaque_output.rs`, `terrain_gles.wgsl.inc` exist but are not declared in `gfx.rs` yet.
