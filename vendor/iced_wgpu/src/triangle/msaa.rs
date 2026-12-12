use crate::core::{Size, Transformation};
use crate::graphics;

use std::sync::{Arc, RwLock};

// MiniceOS patch: meshes are antialiased per layer in a multisampled texture as upstream, but resolved only where
// the layer's meshes are (`Region`), by the blit shader itself (it averages the samples), instead of a hardware
// resolve and a blit of the whole window. Upstream cleared, resolved and blitted the full surface once per layer
// with meshes: Monitor's Overview has a dozen (charts, fan pictures), ~1 ms of GPU a frame at 1475x925.

#[derive(Debug, Clone)]
pub struct Pipeline {
    format: wgpu::TextureFormat,
    raw: wgpu::RenderPipeline,
    texture_layout: wgpu::BindGroupLayout,
    sample_count: u32,
    targets: Arc<RwLock<Option<Targets>>>,
}

/// Where a layer's meshes are, in physical pixels of the target: the part of the multisampled texture to resolve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Region {
    /// The smallest region holding both.
    pub fn union(self, b: Region) -> Region {
        let (x, y) = (self.x.min(b.x), self.y.min(b.y));
        let right = (self.x + self.width).max(b.x + b.width);
        let bottom = (self.y + self.height).max(b.y + b.height);
        Region { x, y, width: right - x, height: bottom - y }
    }

    fn overlaps(self, b: Region) -> bool {
        self.x < b.x + b.width && b.x < self.x + self.width && self.y < b.y + b.height && b.y < self.y + self.height
    }

    /// Regions that cover all of `rects` and do not overlap (overlapping ones are joined into their union, again
    /// until none overlap), so a resolve blends each pixel once. Empty rectangles are dropped.
    pub fn disjoint(rects: impl IntoIterator<Item = Region>) -> Vec<Region> {
        let mut out: Vec<Region> = Vec::new();
        for r in rects.into_iter().filter(|r| r.width > 0 && r.height > 0) {
            let mut r = r;
            while let Some(i) = out.iter().position(|o| o.overlaps(r)) {
                r = r.union(out.swap_remove(i));
            }
            out.push(r);
        }
        out
    }
}

impl Pipeline {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        antialiasing: graphics::Antialiasing,
    ) -> Pipeline {
        let texture_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("iced_wgpu::triangle::msaa texture layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float {
                            filterable: false,
                        },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: true,
                    },
                    count: None,
                }],
            });

        let layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("iced_wgpu::triangle::msaa pipeline layout"),
                push_constant_ranges: &[],
                bind_group_layouts: &[&texture_layout],
            });

        let shader =
            device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("iced_wgpu triangle blit_shader"),
                source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(
                    include_str!("../shader/blit.wgsl"),
                )),
            });

        let pipeline =
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("iced_wgpu::triangle::msaa pipeline"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: Some(
                            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
                        ),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options:
                        wgpu::PipelineCompilationOptions::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    front_face: wgpu::FrontFace::Cw,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState {
                    count: 1,
                    mask: !0,
                    alpha_to_coverage_enabled: false,
                },
                multiview: None,
                cache: None,
            });

        Self {
            format,
            raw: pipeline,
            texture_layout,
            sample_count: antialiasing.sample_count(),
            targets: Arc::new(RwLock::new(None)),
        }
    }

    fn targets(
        &self,
        device: &wgpu::Device,
        region_size: Size<u32>,
    ) -> Targets {
        let mut targets = self.targets.write().expect("Write MSAA targets");

        match targets.as_mut() {
            Some(targets)
                if region_size.width <= targets.size.width
                    && region_size.height <= targets.size.height => {}
            _ => {
                *targets = Some(Targets::new(
                    device,
                    self.format,
                    &self.texture_layout,
                    self.sample_count,
                    region_size,
                ));
            }
        }

        targets.as_ref().unwrap().clone()
    }

    pub fn render_pass<'a>(
        &self,
        encoder: &'a mut wgpu::CommandEncoder,
    ) -> wgpu::RenderPass<'a> {
        let targets = self.targets.read().expect("Read MSAA targets");
        let targets = targets.as_ref().unwrap();

        encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("iced_wgpu.triangle.render_pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &targets.attachment,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        })
    }
}

#[derive(Debug, Clone)]
struct Targets {
    attachment: wgpu::TextureView,
    bind_group: wgpu::BindGroup,
    size: Size<u32>,
}

impl Targets {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        texture_layout: &wgpu::BindGroupLayout,
        sample_count: u32,
        size: Size<u32>,
    ) -> Targets {
        let extent = wgpu::Extent3d {
            width: size.width,
            height: size.height,
            depth_or_array_layers: 1,
        };

        let attachment = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("iced_wgpu::triangle::msaa attachment"),
            size: extent,
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });

        let attachment =
            attachment.create_view(&wgpu::TextureViewDescriptor::default());

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("iced_wgpu::triangle::msaa texture bind group"),
            layout: texture_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&attachment),
            }],
        });

        Targets {
            attachment,
            bind_group,
            size,
        }
    }
}

pub struct State;

impl State {
    pub fn new(_device: &wgpu::Device, _pipeline: &Pipeline) -> Self {
        Self
    }

    /// Makes sure the multisampled texture covers the target; the projection for meshes drawn into it (its pixels
    /// are the target's pixels).
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        pipeline: &Pipeline,
        region_size: Size<u32>,
    ) -> Transformation {
        let targets = pipeline.targets(device, region_size);

        Transformation::orthographic(targets.size.width, targets.size.height)
    }

    /// Resolves `regions` (not overlapping) of the multisampled texture onto `target` (premultiplied alpha
    /// blending).
    pub fn render(
        &self,
        pipeline: &Pipeline,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        regions: &[Region],
    ) {
        let mut render_pass =
            encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("iced_wgpu::triangle::msaa render pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });

        render_pass.set_pipeline(&pipeline.raw);
        render_pass.set_bind_group(
            0,
            &pipeline
                .targets
                .read()
                .expect("Read MSAA targets")
                .as_ref()
                .unwrap()
                .bind_group,
            &[],
        );
        for region in regions {
            // the quad covers the viewport: the viewport is the region
            render_pass.set_viewport(
                region.x as f32,
                region.y as f32,
                region.width as f32,
                region.height as f32,
                0.0,
                1.0,
            );
            render_pass.set_scissor_rect(region.x, region.y, region.width, region.height);
            render_pass.draw(0..6, 0..1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Region;

    fn r(x: u32, y: u32, width: u32, height: u32) -> Region {
        Region { x, y, width, height }
    }

    #[test]
    fn resolved_regions_never_overlap_and_cover_every_mesh() {
        // two charts side by side, a fan picture overlapping the first, one touching edge to edge, an empty one
        let rects = [r(0, 0, 100, 50), r(200, 0, 100, 50), r(90, 40, 20, 20), r(300, 0, 10, 10), r(5, 5, 0, 9)];
        let out = Region::disjoint(rects);
        for (i, a) in out.iter().enumerate() {
            for b in &out[i + 1..] {
                assert!(!a.overlaps(*b), "{a:?} and {b:?} would be blended twice");
            }
        }
        for m in &rects[..4] {
            assert!(out.iter().any(|o| o.union(*m) == *o), "{m:?} is resolved");
        }
        assert_eq!(out.len(), 3, "the overlapping pair joined, the neighbours (touching, not overlapping) kept apart: {out:?}");
        assert!(out.contains(&r(0, 0, 110, 60)));
        // a chain: joining two makes a region that overlaps a third
        let out = Region::disjoint([r(0, 0, 10, 10), r(20, 0, 10, 10), r(5, 5, 20, 2)]);
        assert_eq!(out, vec![r(0, 0, 30, 10)]);
    }
}
