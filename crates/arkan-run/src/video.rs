//! Renderização do frame do core com wgpu (Metal no macOS, Vulkan/GL no Linux, DX12 no Windows).

use crate::overlay::Canvas;
use anyhow::{Context, Result};
use arkan_libretro::Frame;
use std::sync::Arc;
use winit::window::Window;

/// Como o frame do core é esticado até a janela (ver `blit.wgsl`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    /// o texel mais próximo
    Pixel,
    /// bicúbico com realce (consoles 3D)
    Sharp,
    /// pixels iguais com a borda suavizada (2D)
    Smooth,
    /// TV de tubo
    Crt,
    /// tela LCD de portátil
    Lcd,
}

impl Filter {
    fn mode(self) -> f32 {
        match self {
            Filter::Pixel => 0.0,
            Filter::Sharp => 1.0,
            Filter::Smooth => 2.0,
            Filter::Crt => 3.0,
            Filter::Lcd => 4.0,
        }
    }
}

/// Pós-processamento na resolução do jogo (ver `post.wgsl`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Post {
    pub fxaa: bool,
    /// realce de cor; 0 desliga
    pub vibrance: f32,
}

/// Destino do pós-processamento, do tamanho do frame do core.
struct PostTarget {
    view: wgpu::TextureView,
    /// lê o frame do core (passe de pós-processamento)
    src: wgpu::BindGroup,
    /// lê o resultado (passe que estica até a tela)
    out: wgpu::BindGroup,
    width: u32,
    height: u32,
}

struct FrameTexture {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    width: u32,
    height: u32,
}

pub struct Renderer {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    pipeline: wgpu::RenderPipeline,
    overlay_pipeline: wgpu::RenderPipeline,
    post_pipeline: wgpu::RenderPipeline,
    linear_sampler: wgpu::Sampler,
    post_params: wgpu::Buffer,
    post: Option<PostTarget>,
    /// Menu e avisos por cima do jogo; `None` quando não há nada para mostrar.
    overlay: Option<FrameTexture>,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    params: wgpu::Buffer,
    tex_format: wgpu::TextureFormat,
    frame: Option<FrameTexture>,
    aspect: f32,
}

impl Renderer {
    pub async fn new(window: Arc<Window>, aspect: f32) -> Result<Self> {
        let size = window.inner_size();
        // Primeiro só as APIs principais (Vulkan, Metal, DX12). OpenGL fica de reserva
        // para GPUs antigas: carregado à toa, ele prende recursos do Wayland até o fim.
        let mut found = None;
        for backends in [wgpu::Backends::PRIMARY, wgpu::Backends::GL] {
            let instance = wgpu::Instance::new(wgpu::InstanceDescriptor { backends, ..Default::default() });
            let surface = instance.create_surface(window.clone()).context("não foi possível criar a superfície")?;
            let adapter = instance
                .request_adapter(&wgpu::RequestAdapterOptions {
                    power_preference: wgpu::PowerPreference::HighPerformance,
                    compatible_surface: Some(&surface),
                    force_fallback_adapter: false,
                })
                .await;
            if let Some(adapter) = adapter {
                found = Some((surface, adapter));
                break;
            }
        }
        let (surface, adapter) = found.context("nenhuma GPU compatível encontrada")?;
        let info = adapter.get_info();
        eprintln!("gpu: {} ({:?})", info.name, info.backend);

        let (device, queue) = adapter
            .request_device(
                &wgpu::DeviceDescriptor {
                    label: Some("arkan"),
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
                    memory_hints: wgpu::MemoryHints::Performance,
                },
                None,
            )
            .await
            .context("falha ao abrir o dispositivo de GPU")?;

        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .context("superfície incompatível com a GPU")?;
        config.present_mode = wgpu::PresentMode::AutoVsync;
        surface.configure(&device, &config);

        // O frame do core é sRGB; se a superfície também for, a textura precisa ser *Srgb
        // para a cor não ser convertida duas vezes.
        let tex_format = if config.format.is_srgb() {
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };

        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("frame"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("blit"),
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let make = |name: &str, src: &str, blend: Option<wgpu::BlendState>, format: wgpu::TextureFormat| {
            let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(name),
                source: wgpu::ShaderSource::Wgsl(src.into()),
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(name),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: "vs_main",
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: "fs_main",
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            })
        };
        let pipeline = make("blit", include_str!("blit.wgsl"), None, config.format);
        let overlay_pipeline = make("overlay", include_str!("overlay.wgsl"), Some(wgpu::BlendState::ALPHA_BLENDING), config.format);
        let post_pipeline = make("post", include_str!("post.wgsl"), None, tex_format);
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("linear"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let post_params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("post params"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("nearest"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            ..Default::default()
        });

        let params = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("params"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Ok(Self {
            surface,
            device,
            queue,
            config,
            pipeline,
            overlay_pipeline,
            post_pipeline,
            linear_sampler,
            post_params,
            post: None,
            overlay: None,
            layout,
            sampler,
            params,
            tex_format,
            frame: None,
            aspect,
        })
    }

    pub fn set_aspect(&mut self, aspect: f32) {
        self.aspect = aspect;
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Envia o frame do core para a GPU, recriando a textura se o tamanho mudou.
    pub fn upload(&mut self, f: &Frame) {
        if f.width == 0 || f.height == 0 {
            return;
        }
        let stale = self.frame.as_ref().map_or(true, |t| t.width != f.width || t.height != f.height);
        if stale {
            self.frame = Some(self.texture("frame", f.width, f.height));
        }
        let t = self.frame.as_ref().expect("textura criada acima");
        write(&self.queue, t, &f.rgba);
    }

    /// Tamanho da janela em pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Troca a camada de interface. `None` esconde.
    pub fn set_overlay(&mut self, c: Option<&Canvas>) {
        let Some(c) = c else {
            self.overlay = None;
            return;
        };
        if c.w == 0 || c.h == 0 {
            return;
        }
        if self.overlay.as_ref().map_or(true, |t| t.width != c.w || t.height != c.h) {
            self.overlay = Some(self.texture("overlay", c.w, c.h));
        }
        write(&self.queue, self.overlay.as_ref().unwrap(), &c.px);
    }

    fn texture(&self, label: &str, width: u32, height: u32) -> FrameTexture {
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some(label),
            size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.tex_format,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        let bind_group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("frame"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                wgpu::BindGroupEntry { binding: 2, resource: self.params.as_entire_binding() },
            ],
        });
        FrameTexture { texture, view, bind_group, width, height }
    }

    /// Textura intermediária do pós-processamento, refeita quando o frame muda de tamanho.
    fn ensure_post_target(&mut self) {
        let Some(f) = self.frame.as_ref() else { return };
        if self.post.as_ref().is_none_or(|p| p.width != f.width || p.height != f.height) {
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("post"),
                size: wgpu::Extent3d { width: f.width, height: f.height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.tex_format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            let group = |label: &str, src: &wgpu::TextureView, sampler: &wgpu::Sampler, params: &wgpu::Buffer| {
                self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some(label),
                    layout: &self.layout,
                    entries: &[
                        wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(src) },
                        wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(sampler) },
                        wgpu::BindGroupEntry { binding: 2, resource: params.as_entire_binding() },
                    ],
                })
            };
            let src = group("post src", &f.view, &self.linear_sampler, &self.post_params);
            let out = group("post out", &view, &self.sampler, &self.params);
            self.post = Some(PostTarget { view, src, out, width: f.width, height: f.height });
        }
    }

    /// Maior retângulo com a proporção do jogo que cabe na janela, centralizado.
    fn viewport(&self) -> (f32, f32, f32, f32) {
        let (ww, wh) = (self.config.width as f32, self.config.height as f32);
        let (mut w, mut h) = (ww, ww / self.aspect);
        if h > wh {
            h = wh;
            w = wh * self.aspect;
        }
        (((ww - w) / 2.0).floor(), ((wh - h) / 2.0).floor(), w.floor(), h.floor())
    }

    /// Desenha o último frame, pós-processado com `post` (se houver) e esticado com `filter`.
    pub fn render(&mut self, scanlines: bool, filter: Filter, post: Option<Post>) -> Result<()> {
        let output = match self.surface.get_current_texture() {
            Ok(o) => o,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                return Ok(());
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(()),
            Err(e) => return Err(e.into()),
        };
        let view = output.texture.create_view(&Default::default());

        if let Some(t) = &self.frame {
            let (_, _, w, h) = self.viewport();
            let linear = if self.config.format.is_srgb() { 1.0 } else { 0.0 };
            let p = [if scanlines { 1.0f32 } else { 0.0 }, t.height as f32, filter.mode(), 0.75, w, h, linear, 0.0];
            let bytes: Vec<u8> = p.iter().flat_map(|v| v.to_le_bytes()).collect();
            self.queue.write_buffer(&self.params, 0, &bytes);
        }

        let mut encoder = self.device.create_command_encoder(&Default::default());
        // pós-processamento: frame do core → textura intermediária, na resolução do jogo
        let mut use_post = false;
        if let Some(p) = post.filter(|p| p.fxaa || p.vibrance > 0.0) {
            let linear = if self.tex_format.is_srgb() { 1.0f32 } else { 0.0 };
            let v = [if p.fxaa { 1.0f32 } else { 0.0 }, p.vibrance, linear, 0.0];
            let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
            self.queue.write_buffer(&self.post_params, 0, &bytes);
            self.ensure_post_target();
            if let (Some(t), Some(_)) = (&self.post, &self.frame) {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("post"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &t.view,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
                pass.set_pipeline(&self.post_pipeline);
                pass.set_bind_group(0, &t.src, &[]);
                pass.draw(0..3, 0..1);
                use_post = true;
            }
        }
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("blit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let Some(t) = &self.frame {
                let (x, y, w, h) = self.viewport();
                if w >= 1.0 && h >= 1.0 {
                    pass.set_viewport(x, y, w, h, 0.0, 1.0);
                    pass.set_pipeline(&self.pipeline);
                    let group = match &self.post {
                        Some(p) if use_post => &p.out,
                        _ => &t.bind_group,
                    };
                    pass.set_bind_group(0, group, &[]);
                    pass.draw(0..3, 0..1);
                }
            }
            if let Some(o) = &self.overlay {
                pass.set_viewport(0.0, 0.0, self.config.width as f32, self.config.height as f32, 0.0, 1.0);
                pass.set_pipeline(&self.overlay_pipeline);
                pass.set_bind_group(0, &o.bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
        }
        self.queue.submit(Some(encoder.finish()));
        output.present();
        Ok(())
    }
}

fn write(queue: &wgpu::Queue, t: &FrameTexture, rgba: &[u8]) {
    queue.write_texture(
        wgpu::ImageCopyTexture { texture: &t.texture, mip_level: 0, origin: wgpu::Origin3d::ZERO, aspect: wgpu::TextureAspect::All },
        rgba,
        wgpu::ImageDataLayout { offset: 0, bytes_per_row: Some(4 * t.width), rows_per_image: Some(t.height) },
        wgpu::Extent3d { width: t.width, height: t.height, depth_or_array_layers: 1 },
    );
}
