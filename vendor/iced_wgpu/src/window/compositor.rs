//! Connect a window with a renderer.
use crate::core::Color;
use crate::graphics::color;
use crate::graphics::compositor;
use crate::graphics::error;
use crate::graphics::{self, Shell, Viewport};
use crate::settings::{self, Settings};
use crate::{Engine, Renderer};

/// A window graphics backend for iced powered by `wgpu`.
pub struct Compositor {
    instance: wgpu::Instance,
    adapter: wgpu::Adapter,
    format: wgpu::TextureFormat,
    alpha_mode: wgpu::CompositeAlphaMode,
    engine: Engine,
    settings: Settings,
}

/// A compositor error.
#[derive(Debug, Clone, thiserror::Error)]
pub enum Error {
    /// The surface creation failed.
    #[error("the surface creation failed: {0}")]
    SurfaceCreationFailed(#[from] wgpu::CreateSurfaceError),
    /// The surface is not compatible.
    #[error("the surface is not compatible")]
    IncompatibleSurface,
    /// No adapter was found for the options requested.
    #[error("no adapter was found for the options requested: {0:?}")]
    NoAdapterFound(String),
    /// No device request succeeded.
    #[error("no device request succeeded: {0:?}")]
    RequestDeviceFailed(Vec<(wgpu::Limits, wgpu::RequestDeviceError)>),
}

impl From<Error> for graphics::Error {
    fn from(error: Error) -> Self {
        Self::GraphicsAdapterNotFound {
            backend: "wgpu",
            reason: error::Reason::RequestFailed(error.to_string()),
        }
    }
}

impl Compositor {
    /// Requests a new [`Compositor`] with the given [`Settings`].
    ///
    /// Returns `None` if no compatible graphics adapter could be found.
    pub async fn request<W: compositor::Window>(
        settings: Settings,
        compatible_window: Option<W>,
        shell: Shell,
    ) -> Result<Self, Error> {
        let instance = wgpu::util::new_instance_with_webgpu_detection(
            &wgpu::InstanceDescriptor {
                backends: settings.backends,
                flags: if cfg!(feature = "strict-assertions") {
                    wgpu::InstanceFlags::debugging()
                } else {
                    wgpu::InstanceFlags::empty()
                },
                ..Default::default()
            },
        )
        .await;

        log::info!("{settings:#?}");

        #[cfg(not(target_arch = "wasm32"))]
        if log::max_level() >= log::LevelFilter::Info {
            let available_adapters: Vec<_> = instance
                .enumerate_adapters(settings.backends)
                .iter()
                .map(wgpu::Adapter::get_info)
                .collect();
            log::info!("Available adapters: {available_adapters:#?}");
        }

        #[allow(unsafe_code)]
        let compatible_surface = compatible_window
            .and_then(|window| instance.create_surface(window).ok());

        let adapter_options = wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::from_env()
                .unwrap_or(wgpu::PowerPreference::HighPerformance),
            compatible_surface: compatible_surface.as_ref(),
            force_fallback_adapter: false,
        };

        let adapter =
            instance.request_adapter(&adapter_options).await.map_err(
                |_error| Error::NoAdapterFound(format!("{adapter_options:?}")),
            )?;

        log::info!("Selected: {:#?}", adapter.get_info());

        let (format, alpha_mode) = compatible_surface
            .as_ref()
            .and_then(|surface| {
                let capabilities = surface.get_capabilities(&adapter);

                let formats = capabilities.formats.iter().copied();

                log::info!("Available formats: {formats:#?}");

                // MiniceOS patch: see `surface_format` and `alpha_mode`.
                let format = surface_format(
                    &capabilities.formats,
                    color::GAMMA_CORRECTION,
                )
                .or_else(|| {
                    log::warn!("No format found!");

                    capabilities.formats.first().copied()
                });

                let alpha_modes = capabilities.alpha_modes;

                log::info!("Available alpha modes: {alpha_modes:#?}");

                let preferred_alpha = alpha_mode(&alpha_modes);

                format.zip(Some(preferred_alpha))
            })
            .ok_or(Error::IncompatibleSurface)?;

        log::info!(
            "Selected format: {format:?} with alpha mode: {alpha_mode:?}"
        );

        #[cfg(target_arch = "wasm32")]
        let limits = [wgpu::Limits::downlevel_webgl2_defaults()
            .using_resolution(adapter.limits())];

        #[cfg(not(target_arch = "wasm32"))]
        let limits =
            [wgpu::Limits::default(), wgpu::Limits::downlevel_defaults()];

        let limits = limits.into_iter().map(|limits| wgpu::Limits {
            max_bind_groups: 2,
            max_non_sampler_bindings: 2048,
            ..limits
        });

        let mut errors = Vec::new();

        for required_limits in limits {
            let result = adapter
                .request_device(&wgpu::DeviceDescriptor {
                    label: Some(
                        "iced_wgpu::window::compositor device descriptor",
                    ),
                    required_features: wgpu::Features::empty(),
                    required_limits: required_limits.clone(),
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                    trace: wgpu::Trace::Off,
                    experimental_features: wgpu::ExperimentalFeatures::disabled(
                    ),
                })
                .await;

            match result {
                Ok((device, queue)) => {
                    let engine = Engine::new(
                        &adapter,
                        device,
                        queue,
                        format,
                        settings.antialiasing,
                        shell,
                    );

                    return Ok(Compositor {
                        instance,
                        adapter,
                        format,
                        alpha_mode,
                        engine,
                        settings,
                    });
                }
                Err(error) => {
                    errors.push((required_limits, error));
                }
            }
        }

        Err(Error::RequestDeviceFailed(errors))
    }
}

/// Creates a [`Compositor`] with the given [`Settings`] and window.
pub async fn new<W: compositor::Window>(
    settings: Settings,
    compatible_window: W,
    shell: Shell,
) -> Result<Compositor, Error> {
    Compositor::request(settings, Some(compatible_window), shell).await
}

/// Presents the given primitives with the given [`Compositor`].
pub fn present(
    renderer: &mut Renderer,
    surface: &mut wgpu::Surface<'static>,
    viewport: &Viewport,
    background_color: Color,
    on_pre_present: impl FnOnce(),
) -> Result<(), compositor::SurfaceError> {
    match surface.get_current_texture() {
        Ok(frame) => {
            let view = &frame
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());

            let _submission = renderer.present(
                Some(background_color),
                frame.texture.format(),
                view,
                viewport,
            );

            // Present the frame
            on_pre_present();
            frame.present();

            Ok(())
        }
        Err(error) => match error {
            wgpu::SurfaceError::Timeout => {
                Err(compositor::SurfaceError::Timeout)
            }
            wgpu::SurfaceError::Outdated => {
                Err(compositor::SurfaceError::Outdated)
            }
            wgpu::SurfaceError::Lost => Err(compositor::SurfaceError::Lost),
            wgpu::SurfaceError::OutOfMemory => {
                Err(compositor::SurfaceError::OutOfMemory)
            }
            wgpu::SurfaceError::Other => Err(compositor::SurfaceError::Other),
        },
    }
}

impl graphics::Compositor for Compositor {
    type Renderer = Renderer;
    type Surface = wgpu::Surface<'static>;

    async fn with_backend(
        settings: graphics::Settings,
        _display: impl compositor::Display,
        compatible_window: impl compositor::Window,
        shell: Shell,
        backend: Option<&str>,
    ) -> Result<Self, graphics::Error> {
        match backend {
            None | Some("wgpu") => {
                let mut settings = Settings::from(settings);

                if let Some(backends) = wgpu::Backends::from_env() {
                    settings.backends = backends;
                }

                if let Some(present_mode) = settings::present_mode_from_env() {
                    settings.present_mode = present_mode;
                }

                Ok(new(settings, compatible_window, shell).await?)
            }
            Some(backend) => Err(graphics::Error::GraphicsAdapterNotFound {
                backend: "wgpu",
                reason: error::Reason::DidNotMatch {
                    preferred_backend: backend.to_owned(),
                },
            }),
        }
    }

    fn create_renderer(&self) -> Self::Renderer {
        Renderer::new(
            self.engine.clone(),
            self.settings.default_font,
            self.settings.default_text_size,
        )
    }

    fn create_surface<W: compositor::Window>(
        &mut self,
        window: W,
        width: u32,
        height: u32,
    ) -> Self::Surface {
        let mut surface = self
            .instance
            .create_surface(window)
            .expect("Create surface");

        if width > 0 && height > 0 {
            self.configure_surface(&mut surface, width, height);
        }

        surface
    }

    fn configure_surface(
        &mut self,
        surface: &mut Self::Surface,
        width: u32,
        height: u32,
    ) {
        let present_mode = pick_present_mode(
            self.settings.present_mode,
            &surface.get_capabilities(&self.adapter).present_modes,
        );
        surface.configure(
            &self.engine.device,
            &wgpu::SurfaceConfiguration {
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                format: self.format,
                present_mode,
                width,
                height,
                alpha_mode: self.alpha_mode,
                view_formats: vec![],
                desired_maximum_frame_latency: 1,
            },
        );
    }

    fn information(&self) -> compositor::Information {
        let information = self.adapter.get_info();

        compositor::Information {
            adapter: information.name,
            backend: format!("{:?}", information.backend),
        }
    }

    fn present(
        &mut self,
        renderer: &mut Self::Renderer,
        surface: &mut Self::Surface,
        viewport: &Viewport,
        background_color: Color,
        on_pre_present: impl FnOnce(),
    ) -> Result<(), compositor::SurfaceError> {
        present(
            renderer,
            surface,
            viewport,
            background_color,
            on_pre_present,
        )
    }

    fn screenshot(
        &mut self,
        renderer: &mut Self::Renderer,
        viewport: &Viewport,
        background_color: Color,
    ) -> Vec<u8> {
        renderer.screenshot(viewport, background_color)
    }
}

/// MiniceOS patch: the surface format for a translucent window. Upstream took the first format of the wanted
/// colour space; Mesa's Wayland driver lists the 10-bit formats first (`A2B10G10R10`), whose alpha has 2 bits, so a
/// window body at 72 % came out at 67 % and every translucent layer above it at the same 67 % (a washed-out, flat
/// glass). The 8-bit formats come first now, then anything but a 2-bit alpha, then whatever is left.
pub fn surface_format(
    formats: &[wgpu::TextureFormat],
    srgb: bool,
) -> Option<wgpu::TextureFormat> {
    use wgpu::TextureFormat as F;

    let usable = || {
        formats.iter().copied().filter(move |format| {
            format.required_features() == wgpu::Features::empty()
                && format.is_srgb() == srgb
        })
    };

    usable()
        .find(|format| {
            matches!(
                format,
                F::Bgra8Unorm
                    | F::Bgra8UnormSrgb
                    | F::Rgba8Unorm
                    | F::Rgba8UnormSrgb
            )
        })
        .or_else(|| {
            usable().find(|format| {
                !matches!(format, F::Rgb10a2Unorm | F::Rgb10a2Uint)
            })
        })
        .or_else(|| usable().next())
}

/// MiniceOS patch: iced's pipelines write premultiplied colour, so the surface says so. Upstream preferred
/// `PostMultiplied`, which tells a presentation engine that honours it to multiply by alpha a second time.
pub fn alpha_mode(modes: &[wgpu::CompositeAlphaMode]) -> wgpu::CompositeAlphaMode {
    use wgpu::CompositeAlphaMode as A;

    [A::PreMultiplied, A::PostMultiplied]
        .into_iter()
        .find(|mode| modes.contains(mode))
        .unwrap_or(A::Auto)
}

#[cfg(test)]
mod tests {
    use super::{alpha_mode, surface_format};
    use wgpu::CompositeAlphaMode as A;
    use wgpu::TextureFormat as F;

    // What RADV offers a Wayland surface (vulkaninfo, KWin 6.8, 2026-12-11).
    const RADV_WAYLAND: [F; 8] = [
        F::Rgb10a2Unorm,
        F::Rgb10a2Unorm,
        F::Bgra8UnormSrgb,
        F::Bgra8Unorm,
        F::Rgba8UnormSrgb,
        F::Rgba8Unorm,
        F::Rgba16Float,
        F::Rgba16Unorm,
    ];

    #[test]
    fn an_eight_bit_alpha_wins_over_the_first_listed() {
        assert_eq!(surface_format(&RADV_WAYLAND, false), Some(F::Bgra8Unorm));
        assert_eq!(
            surface_format(&RADV_WAYLAND, true),
            Some(F::Bgra8UnormSrgb)
        );
    }

    #[test]
    fn without_eight_bit_formats_a_two_bit_alpha_is_the_last_resort() {
        assert_eq!(
            surface_format(&[F::Rgb10a2Unorm, F::Rgba16Float], false),
            Some(F::Rgba16Float)
        );
        assert_eq!(
            surface_format(&[F::Rgb10a2Unorm], false),
            Some(F::Rgb10a2Unorm)
        );
        assert_eq!(surface_format(&[F::Bgra8UnormSrgb], false), None);
    }

    #[test]
    fn premultiplied_alpha_is_preferred() {
        assert_eq!(
            alpha_mode(&[A::Opaque, A::PostMultiplied, A::PreMultiplied]),
            A::PreMultiplied
        );
        assert_eq!(alpha_mode(&[A::Opaque, A::PostMultiplied]), A::PostMultiplied);
        assert_eq!(alpha_mode(&[A::Opaque]), A::Auto);
    }
}

/// MiniceOS patch: the present mode a surface gets. A plain "vsync" request (the default) becomes Mailbox when the
/// surface offers it. With FIFO, Mesa's Vulkan WSI waits on `wp_fifo_v1` barriers, and KWin 6.8 cleared those only
/// every ~38 ms on the owner's 260 Hz output (2026-12-12: Files and Monitor ran at ~26 fps there, 190 Hz next door was
/// smooth; vkcube showed the same, an EGL client got the full 260). The apps already redraw only on the compositor's
/// frame callbacks (winit), so Mailbox is paced by those and never renders unasked. Any explicit mode
/// (`ICED_PRESENT_MODE`, or a setting other than AutoVsync) is kept as asked.
pub(crate) fn pick_present_mode(
    requested: wgpu::PresentMode,
    supported: &[wgpu::PresentMode],
) -> wgpu::PresentMode {
    if requested == wgpu::PresentMode::AutoVsync && supported.contains(&wgpu::PresentMode::Mailbox) {
        wgpu::PresentMode::Mailbox
    } else {
        requested
    }
}

#[cfg(test)]
mod present_mode_tests {
    use super::pick_present_mode;
    use wgpu::PresentMode::*;

    #[test]
    fn vsync_becomes_mailbox_when_offered() {
        assert_eq!(pick_present_mode(AutoVsync, &[Fifo, Mailbox, Immediate]), Mailbox);
    }

    #[test]
    fn vsync_stays_when_mailbox_is_not_offered() {
        assert_eq!(pick_present_mode(AutoVsync, &[Fifo]), AutoVsync);
    }

    #[test]
    fn an_explicit_mode_is_kept() {
        assert_eq!(pick_present_mode(Fifo, &[Fifo, Mailbox]), Fifo);
        assert_eq!(pick_present_mode(Immediate, &[Fifo, Mailbox, Immediate]), Immediate);
    }
}
