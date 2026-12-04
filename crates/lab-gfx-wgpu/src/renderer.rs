use bytemuck::{Pod, Zeroable};
use lab_gfxscene::{COLS, MODES, ROWS, Scene};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms {
    res: [f32; 2],
    cell: [f32; 2],
    color: [f32; 3],
    pulse: f32,
    dir: [f32; 2],
    glow: f32,
    time: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Instance {
    cell: [u32; 2],
    glyph: u32,
    dots: u32,
    levels: [f32; 2],
}

fn find_font() -> Vec<u8> {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut cands = vec![];
    if let Ok(p) = std::env::var("OQO_FONT") {
        cands.push(p);
    }
    cands.push(format!("{home}/Library/Fonts/PragmataPro_Mono_R_0903.ttf"));
    cands.push("/System/Library/Fonts/Supplemental/Andale Mono.ttf".into());
    cands.push("/System/Library/Fonts/SFNSMono.ttf".into());
    for c in cands {
        if let Ok(d) = std::fs::read(&c) {
            return d;
        }
    }
    panic!("no monospace font found; set OQO_FONT");
}

/// Rasterise ASCII 32..127 into a 16x8 atlas of cells (R8).
fn build_atlas(cw: u32, ch: u32) -> Vec<u8> {
    let font = fontdue::Font::from_bytes(find_font(), fontdue::FontSettings::default()).unwrap();
    let adv = font.metrics('M', 100.0).advance_width / 100.0;
    let mut px = cw as f32 / adv;
    let lm = font.horizontal_line_metrics(px).unwrap();
    if lm.ascent - lm.descent > ch as f32 * 0.95 {
        px *= ch as f32 * 0.95 / (lm.ascent - lm.descent);
    }
    let lm = font.horizontal_line_metrics(px).unwrap();
    let baseline = (ch as f32 - (lm.ascent - lm.descent)) / 2.0 + lm.ascent;
    let (aw, _ah) = (16 * cw, 8 * ch);
    let mut atlas = vec![0u8; (16 * cw * 8 * ch) as usize];
    for code in 32u32..128 {
        let (m, bmp) = font.rasterize(code as u8 as char, px);
        let (gx, gy) = ((code % 16) * cw, (code / 16) * ch);
        for y in 0..m.height as i32 {
            for x in 0..m.width as i32 {
                let dx = x + m.xmin;
                let dy = baseline as i32 - m.ymin - m.height as i32 + y;
                if dx < 0 || dy < 0 || dx >= cw as i32 || dy >= ch as i32 {
                    continue;
                }
                atlas[((gy + dy as u32) * aw + gx + dx as u32) as usize] =
                    bmp[(y as usize) * m.width + x as usize];
            }
        }
    }
    atlas
}

pub struct Renderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    size: (u32, u32),
    cell: (u32, u32),
    scene_pipe: wgpu::RenderPipeline,
    blur_pipe: wgpu::RenderPipeline,
    comp_pipe: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    shader: wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    atlas_view: wgpu::TextureView,
    inst: wgpu::Buffer,
    // targets
    scene_tex: wgpu::TextureView,
    blur_a: wgpu::TextureView,
    blur_b: wgpu::TextureView,
    ubufs: [wgpu::Buffer; 4],
}

const HDR: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

impl Renderer {
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        format: wgpu::TextureFormat,
        w: u32,
        h: u32,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let tex_entry = |b| wgpu::BindGroupLayoutEntry {
            binding: b,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: true },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[&layout],
            push_constant_ranges: &[],
        });
        let mk = |vs: &str, fs: &str, fmt, bufs: &[wgpu::VertexBufferLayout]| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&pl),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    compilation_options: Default::default(),
                    buffers: bufs,
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(fmt)],
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let inst_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Instance>() as u64,
            step_mode: wgpu::VertexStepMode::Instance,
            attributes: &wgpu::vertex_attr_array![0 => Uint32x2, 1 => Uint32, 2 => Uint32, 3 => Float32x2],
        };
        let scene_pipe = mk("vs_cell", "fs_cell", HDR.into(), &[inst_layout]);
        let blur_pipe = mk("vs_fs", "fs_blur", HDR.into(), &[]);
        let comp_pipe = mk("vs_fs", "fs_comp", format.into(), &[]);
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let ubuf = || {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let inst = device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (COLS * ROWS * std::mem::size_of::<Instance>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let dummy = device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
            .create_view(&Default::default());
        let ubufs = [ubuf(), ubuf(), ubuf(), ubuf()];
        let mut r = Self {
            device,
            queue,
            size: (0, 0),
            cell: (0, 0),
            scene_pipe,
            blur_pipe,
            comp_pipe,
            layout,
            sampler,
            shader,
            format,
            atlas_view: dummy.clone(),
            inst,
            scene_tex: dummy.clone(),
            blur_a: dummy.clone(),
            blur_b: dummy,
            ubufs,
        };
        r.resize(w, h);
        r
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.device
    }

    pub fn resize(&mut self, w: u32, h: u32) {
        let _ = (&self.shader, self.format);
        self.size = (w, h);
        let cell = (w / COLS as u32, h / ROWS as u32);
        self.cell = cell;
        let atlas = build_atlas(cell.0, cell.1);
        let tex = self.device.create_texture_with_data(
            &self.queue,
            &wgpu::TextureDescriptor {
                label: Some("atlas"),
                size: wgpu::Extent3d {
                    width: 16 * cell.0,
                    height: 8 * cell.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &atlas,
        );
        self.atlas_view = tex.create_view(&Default::default());
        let rt = |w, h| {
            self.device
                .create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d {
                        width: w,
                        height: h,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: HDR,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        self.scene_tex = rt(w, h);
        self.blur_a = rt(w / 2, h / 2);
        self.blur_b = rt(w / 2, h / 2);
    }

    fn bind(
        &self,
        ubuf: &wgpu::Buffer,
        t0: &wgpu::TextureView,
        t1: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: ubuf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(t0),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(t1),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        })
    }

    /// Render `scene` into `target` (must be of `format` and size `self.size`). Returns nothing; submits.
    pub fn render(&mut self, scene: &Scene, time: f32, target: &wgpu::TextureView) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let color = MODES[scene.mode].1;
        let base = Uniforms {
            res: [self.size.0 as f32, self.size.1 as f32],
            cell: [self.cell.0 as f32, self.cell.1 as f32],
            color,
            pulse: scene.pulse,
            dir: [0.0, 0.0],
            glow: 1.1,
            time,
        };
        let ups = [
            base,
            Uniforms {
                dir: [2.0 / (w / 2.0), 0.0],
                ..base
            },
            Uniforms {
                dir: [0.0, 2.0 / (h / 2.0)],
                ..base
            },
            base,
        ];
        for (b, u) in self.ubufs.iter().zip(ups) {
            self.queue.write_buffer(b, 0, bytemuck::bytes_of(&u));
        }
        let insts: Vec<Instance> = scene
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| (c.ch != '\0' && c.ch != ' ' && c.glyph > 0.0) || c.dots != 0)
            .map(|(i, c)| Instance {
                cell: [(i % COLS) as u32, (i / COLS) as u32],
                glyph: if c.ch.is_ascii() && c.ch != ' ' && c.ch != '\0' {
                    c.ch as u32
                } else {
                    0
                },
                dots: c.dots as u32,
                levels: [c.glyph, c.dot_level],
            })
            .collect();
        self.queue
            .write_buffer(&self.inst, 0, bytemuck::cast_slice(&insts));

        let bg_scene = self.bind(&self.ubufs[0], &self.atlas_view, &self.atlas_view);
        let bg_h = self.bind(&self.ubufs[1], &self.scene_tex, &self.scene_tex);
        let bg_v = self.bind(&self.ubufs[2], &self.blur_a, &self.blur_a);
        let bg_c = self.bind(&self.ubufs[3], &self.scene_tex, &self.blur_b);

        let mut enc = self.device.create_command_encoder(&Default::default());
        let mk_pass = |enc: &mut wgpu::CommandEncoder,
                       view: &wgpu::TextureView,
                       pipe: &wgpu::RenderPipeline,
                       bg: &wgpu::BindGroup,
                       draw: &dyn Fn(&mut wgpu::RenderPass)| {
            let mut p = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            p.set_pipeline(pipe);
            p.set_bind_group(0, bg, &[]);
            draw(&mut p);
        };
        let n = insts.len() as u32;
        let inst = &self.inst;
        mk_pass(
            &mut enc,
            &self.scene_tex,
            &self.scene_pipe,
            &bg_scene,
            &|p| {
                p.set_vertex_buffer(0, inst.slice(..));
                p.draw(0..6, 0..n);
            },
        );
        mk_pass(&mut enc, &self.blur_a, &self.blur_pipe, &bg_h, &|p| {
            p.draw(0..3, 0..1)
        });
        mk_pass(&mut enc, &self.blur_b, &self.blur_pipe, &bg_v, &|p| {
            p.draw(0..3, 0..1)
        });
        mk_pass(&mut enc, target, &self.comp_pipe, &bg_c, &|p| {
            p.draw(0..3, 0..1)
        });
        self.queue.submit([enc.finish()]);
    }

    /// Render to an offscreen texture and read it back as RGBA8.
    pub fn render_to_rgba(&mut self, scene: &Scene, time: f32) -> Vec<u8> {
        let (w, h) = self.size;
        let tex = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        self.render(scene, time, &tex.create_view(&Default::default()));
        let bpr = (w * 4).div_ceil(256) * 256;
        let buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (bpr * h) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut enc = self.device.create_command_encoder(&Default::default());
        enc.copy_texture_to_buffer(
            tex.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &buf,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(bpr),
                    rows_per_image: Some(h),
                },
            },
            wgpu::Extent3d {
                width: w,
                height: h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit([enc.finish()]);
        let slice = buf.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.unwrap());
        self.device.poll(wgpu::Maintain::Wait);
        let data = slice.get_mapped_range();
        let mut out = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            let row = &data[(y * bpr) as usize..(y * bpr + w * 4) as usize];
            out.extend_from_slice(row);
        }
        if self.format == wgpu::TextureFormat::Bgra8Unorm {
            for px in out.as_chunks_mut::<4>().0 {
                px.swap(0, 2);
            }
        }
        out
    }

    pub fn wait_idle(&self) {
        self.device.poll(wgpu::Maintain::Wait);
    }
}
