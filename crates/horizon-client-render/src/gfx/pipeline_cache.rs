//! The driver's pipeline cache (wgpu `PipelineCache`, Vulkan's `VkPipelineCache`), kept
//! on disk between starts. A phone's driver compiles every pipeline from SPIR-V at each
//! renderer build (the loading screen, its title artwork and the world renderer each build
//! one) and for seconds at a time, on the thread Android needs answering: with the cache,
//! the second build and every later start load the compiled pipelines instead.
//! Android only: elsewhere every pipeline gets `None`, as before.
use std::sync::RwLock;

/// The cache of the device opened last. Leaked: one per device opened, which is rare.
static CURRENT: RwLock<Option<&'static Cache>> = RwLock::new(None);

fn current() -> Option<&'static Cache> {
    *CURRENT.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}
fn set_current(cache: Option<&'static Cache>) {
    *CURRENT.write().unwrap_or_else(std::sync::PoisonError::into_inner) = cache;
}

struct Cache {
    cache: wgpu::PipelineCache,
    file: Option<std::path::PathBuf>,
}

/// The feature the device is asked for where the cache is used.
pub(crate) fn features(adapter: &wgpu::Adapter) -> wgpu::Features {
    if cfg!(target_os = "android") {
        adapter.features() & wgpu::Features::PIPELINE_CACHE
    } else {
        wgpu::Features::empty()
    }
}

/// Opens the cache for a device just created, from the file of an earlier start.
pub(crate) fn open(device: &wgpu::Device, info: &wgpu::AdapterInfo) {
    if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        set_current(None);
        return;
    }
    let file = dir().and_then(|dir| {
        wgpu::util::pipeline_cache_key(info).map(|key| dir.join(key))
    });
    let data = file.as_ref().and_then(|f| std::fs::read(f).ok());
    let cache = horizon_hdr::pipeline_cache(device, data.as_deref());
    log::info!(
        "Horizon renderer: pipeline cache {}",
        if data.is_some() { "loaded" } else { "started empty" }
    );
    let cache = Box::leak(Box::new(Cache { cache, file }));
    set_current(Some(cache));
}

/// The cache a pipeline built now goes through (`None` without one).
pub(crate) fn get() -> Option<&'static wgpu::PipelineCache> {
    current().map(|c| &c.cache)
}

/// Writes the cache for the next start (after a renderer build).
pub(crate) fn save() {
    let Some(cache) = current() else {
        return;
    };
    let (Some(file), Some(data)) = (&cache.file, cache.cache.get_data()) else {
        return;
    };
    let partial = file.with_extension("partial");
    if std::fs::write(&partial, &data)
        .and_then(|()| std::fs::rename(&partial, file))
        .is_err()
    {
        let _ = std::fs::remove_file(&partial);
    }
}

#[cfg(target_os = "android")]
fn dir() -> Option<std::path::PathBuf> {
    let dir = crate::android_runtime::cache_dir()?.join("pipelines");
    std::fs::create_dir_all(&dir).ok()?;
    Some(dir)
}
#[cfg(not(target_os = "android"))]
fn dir() -> Option<std::path::PathBuf> {
    None
}
