//! Choix du GPU, commun au viewer et à l'export.

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error("cannot create the GPU surface: {0}")]
    Surface(#[from] wgpu::CreateSurfaceError),
    #[error("no compatible GPU adapter: {0}")]
    Adapter(#[from] wgpu::RequestAdapterError),
    #[error("cannot create the GPU device: {0}")]
    Device(#[from] wgpu::RequestDeviceError),
    #[error("the surface is not supported by the adapter")]
    UnsupportedSurface,
    #[error("the GPU surface was lost")]
    SurfaceLost,
    #[error("reading the rendered image back from the GPU failed: {0}")]
    Readback(String),
}

/// Instance wgpu et options de choix de l'adaptateur.
pub(crate) fn instance() -> (
    wgpu::Instance,
    wgpu::RequestAdapterOptions<'static, 'static>,
) {
    let mut descriptor = wgpu::InstanceDescriptor::new_without_display_handle();
    // Sous Windows, DX12 (natif) plutôt que Vulkan : même RAM, et pas d'injection de
    // couches Vulkan tierces (OBS, Overwolf…). Décision du 2026-11-17.
    // `cfg!(...)` vaut true ou false à la compilation selon l'OS ciblé.
    if cfg!(windows) {
        descriptor.backends = wgpu::Backends::DX12;
    }
    // La variable d'environnement WGPU_BACKEND garde le dernier mot (diagnostic).
    let instance = wgpu::Instance::new(descriptor.with_env());
    let options = wgpu::RequestAdapterOptions {
        power_preference: wgpu::PowerPreference::HighPerformance,
        force_fallback_adapter: false,
        compatible_surface: None,
        // Option anti-fingerprinting destinée aux navigateurs : inutile pour une app native.
        apply_limit_buckets: false,
    };
    (instance, options)
}

pub(crate) struct Gpu {
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    /// Textures 16 bits normalisées (P010 à l'affichage, export 10 bits).
    pub supports_16bit: bool,
    pub adapter_info: String,
}

pub(crate) fn request_gpu(
    instance: &wgpu::Instance,
    options: wgpu::RequestAdapterOptions<'_, '_>,
    label: &str,
) -> Result<Gpu, RenderError> {
    // `pollster::block_on` exécute une fonction asynchrone jusqu'au bout, de façon bloquante.
    let adapter = pollster::block_on(instance.request_adapter(&options))?;
    let info = adapter.get_info();
    let adapter_info = format!("{} ({:?})", info.name, info.backend);
    tracing::info!(adapter = %adapter_info, label, "GPU sélectionné");

    // Textures 16 bits (pour garder les vidéos 10 bits) : demandées seulement si le GPU
    // les gère, sinon le décodeur convertira en 8 bits.
    let supports_16bit = adapter
        .features()
        .contains(wgpu::Features::TEXTURE_FORMAT_16BIT_NORM);
    // Sans `TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES`, wgpu 30 refuse `Rgba16Unorm` comme cible de
    // rendu même quand le GPU le sait (Metal) : l'export 10 bits sortait une image entièrement
    // vide (erreurs de validation journalisées seulement, trouvé en 0.3 avec le rendu 16 bits).
    let required_features = if supports_16bit {
        (wgpu::Features::TEXTURE_FORMAT_16BIT_NORM
            | wgpu::Features::TEXTURE_ADAPTER_SPECIFIC_FORMAT_FEATURES)
            & adapter.features()
    } else {
        wgpu::Features::empty()
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some(label),
        required_features,
        ..Default::default()
    }))?;
    // Par défaut, wgpu panique sur une erreur de validation (texture trop grande…) ; avec
    // `panic = "abort"` l'app entière se fermerait. On la journalise à la place.
    device.on_uncaptured_error(std::sync::Arc::new(|error: wgpu::Error| {
        tracing::error!(%error, "erreur GPU ignorée");
    }));
    Ok(Gpu {
        adapter,
        device,
        queue,
        supports_16bit,
        adapter_info,
    })
}
