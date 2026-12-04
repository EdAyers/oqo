//! Graphics spike: raylib candidate. Throwaway.
//!
//! just try gfx-raylib                      windowed (keys 1-5 mode, f fullscreen, esc quit)
//! just try gfx-raylib --secs 5          windowed, auto-exit, print frame stats
//! just try gfx-raylib --png out.png [--mode 0..4] [--t 1.51] [--size 1920x1080]
//! just try gfx-raylib --bench 600       headless frame time (with glFinish)
use lab_gfxscene as scene;
use raylib::prelude::*;
use std::time::Instant;

unsafe extern "C" {
    fn glFinish();
}

const BLUR_FS: &str = r#"#version 330
in vec2 fragTexCoord;
uniform sampler2D texture0;
uniform vec2 dir;
out vec4 finalColor;
void main() {
    float w[5] = float[](0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    vec3 acc = texture(texture0, fragTexCoord).rgb * w[0];
    for (int i = 1; i < 5; i++) {
        acc += texture(texture0, fragTexCoord + dir * float(i)).rgb * w[i];
        acc += texture(texture0, fragTexCoord - dir * float(i)).rgb * w[i];
    }
    finalColor = vec4(acc, 1.0);
}
"#;

const COMP_FS: &str = r#"#version 330
in vec2 fragTexCoord;
uniform sampler2D texture0; // scene
uniform sampler2D texture1; // glow
uniform vec2 res;
uniform vec3 color;
uniform float pulse;
out vec4 finalColor;
void main() {
    vec3 sc = texture(texture0, fragTexCoord).rgb;
    vec3 glow = texture(texture1, fragTexCoord).rgb;
    vec2 uv = gl_FragCoord.xy / res;
    vec2 c = uv - 0.5;
    float vig = 1.0 - dot(c, c) * 0.9;
    vec3 col = color * 0.035 * vig;
    vec2 px = uv * res;
    float d = min(min(px.x, res.x - px.x), min(px.y, res.y - px.y));
    col += color * exp(-d / (0.05 * res.y)) * pulse * 0.9;
    col += sc + glow * 1.1;
    finalColor = vec4(col, 1.0);
}
"#;

fn arg(name: &str) -> Option<String> {
    let a: Vec<String> = std::env::args().collect();
    a.iter()
        .position(|x| x == name)
        .and_then(|i| a.get(i + 1).cloned())
}

fn find_font() -> String {
    let home = std::env::var("HOME").unwrap_or_default();
    let mut c = vec![];
    if let Ok(p) = std::env::var("OQO_FONT") {
        c.push(p);
    }
    c.push(format!("{home}/Library/Fonts/PragmataPro_Mono_R_0903.ttf"));
    c.push("/System/Library/Fonts/Supplemental/Andale Mono.ttf".into());
    c.push("/System/Library/Fonts/SFNSMono.ttf".into());
    c.into_iter()
        .find(|p| std::path::Path::new(p).exists())
        .expect("no font; set OQO_FONT")
}

struct Gfx {
    font: Font,
    dot: Texture2D,
    blur: Shader,
    comp: Shader,
    scene_rt: RenderTexture2D,
    a: RenderTexture2D,
    b: RenderTexture2D,
    size: (i32, i32),
}

impl Gfx {
    fn new(rl: &mut RaylibHandle, th: &RaylibThread, w: i32, h: i32) -> Self {
        let font = rl.load_font_ex(th, &find_font(), 96, None).unwrap();
        font.texture()
            .set_texture_filter(th, TextureFilter::TEXTURE_FILTER_BILINEAR);
        // soft-edged white disc, encoded as an in-memory PNG (raylib's image-generation helpers and
        // TGA/BMP loaders are not compiled into the Rust crate's default build).
        let mut rgba = vec![];
        for y in 0..32 {
            for x in 0..32 {
                let d = ((x as f32 + 0.5 - 16.0).powi(2) + (y as f32 + 0.5 - 16.0).powi(2)).sqrt()
                    / 16.0;
                let a = ((1.0 - d) / 0.25).clamp(0.0, 1.0);
                rgba.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
            }
        }
        let mut pngb = vec![];
        let mut enc = png::Encoder::new(&mut pngb, 32, 32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header().unwrap().write_image_data(&rgba).unwrap();
        let img = Image::load_image_from_mem(".png", &pngb).unwrap();
        let dot = rl.load_texture_from_image(th, &img).unwrap();
        dot.set_texture_filter(th, TextureFilter::TEXTURE_FILTER_BILINEAR);
        let blur = rl.load_shader_from_memory(th, None, Some(BLUR_FS));
        let comp = rl.load_shader_from_memory(th, None, Some(COMP_FS));
        let mk = |rl: &mut RaylibHandle, w, h| {
            let rt = rl.load_render_texture(th, w as u32, h as u32).unwrap();
            rt.texture()
                .set_texture_filter(th, TextureFilter::TEXTURE_FILTER_BILINEAR);
            rt
        };
        let (scene_rt, a, b) = (mk(rl, w, h), mk(rl, w / 2, h / 2), mk(rl, w / 2, h / 2));
        Self {
            font,
            dot,
            blur,
            comp,
            scene_rt,
            a,
            b,
            size: (w, h),
        }
    }

    /// Draw everything except the final composite (scene + blur passes).
    fn pre(&mut self, d: &mut RaylibDrawHandle, th: &RaylibThread, sc: &scene::Scene) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let (cw, ch) = (
            (self.size.0 / scene::COLS as i32) as f32,
            (self.size.1 / scene::ROWS as i32) as f32,
        );
        let m = self.font.measure_text("M", 100.0, 0.0).x / 100.0;
        let mut fs = cw / m;
        if fs > ch * 0.95 {
            fs = ch * 0.95;
        }
        let [r, g, b] = scene::MODES[sc.mode].1;
        let tint = |lv: f32| {
            Color::new(
                (r * 255.0 * lv.min(1.0)) as u8,
                (g * 255.0 * lv.min(1.0)) as u8,
                (b * 255.0 * lv.min(1.0)) as u8,
                255,
            )
        };
        {
            let mut t = d.begin_texture_mode(th, &mut self.scene_rt);
            t.clear_background(Color::BLACK);
            let (sx, sy) = (cw * 0.4, ch * 0.25);
            let rad = 0.36 * sx.min(sy) * 1.25;
            for (i, c) in sc.cells.iter().enumerate() {
                let (x, y) = ((i % scene::COLS) as f32 * cw, (i / scene::COLS) as f32 * ch);
                if c.ch.is_ascii_graphic() && c.glyph > 0.0 {
                    t.draw_text_codepoint(
                        &self.font,
                        c.ch as i32,
                        Vector2::new(x, y + (ch - fs) * 0.5),
                        fs,
                        tint(c.glyph),
                    );
                }
                if c.dots != 0 {
                    for bit in 0..8 {
                        if c.dots & (1 << bit) != 0 {
                            let (dx, dy) = scene::dot_pos(bit);
                            let (cx, cy) =
                                (x + cw * (0.3 + 0.4 * dx as f32), y + (dy as f32 + 0.5) * sy);
                            let core = c.dot_level * c.dot_level * 0.35;
                            let col = Color::new(
                                ((r * c.dot_level + core) * 255.0).min(255.0) as u8,
                                ((g * c.dot_level + core) * 255.0).min(255.0) as u8,
                                ((b * c.dot_level + core) * 255.0).min(255.0) as u8,
                                255,
                            );
                            t.draw_texture_pro(
                                &self.dot,
                                Rectangle::new(0.0, 0.0, 32.0, 32.0),
                                Rectangle::new(cx - rad, cy - rad, rad * 2.0, rad * 2.0),
                                Vector2::zero(),
                                0.0,
                                col,
                            );
                        }
                    }
                }
            }
        }
        // blur H: scene -> a, blur V: a -> b  (half res). Textures drawn with flipped source rect.
        let src = |w: f32, h: f32| Rectangle::new(0.0, 0.0, w, -h);
        {
            self.blur.set_shader_value(
                self.blur.get_shader_location("dir"),
                Vector2::new(2.0 / (w / 2.0), 0.0),
            );
            let mut t = d.begin_texture_mode(th, &mut self.a);
            let mut s = t.begin_shader_mode(&mut self.blur);
            s.draw_texture_pro(
                &self.scene_rt,
                src(w, h),
                Rectangle::new(0.0, 0.0, w / 2.0, h / 2.0),
                Vector2::zero(),
                0.0,
                Color::WHITE,
            );
        }
        {
            self.blur.set_shader_value(
                self.blur.get_shader_location("dir"),
                Vector2::new(0.0, 2.0 / (h / 2.0)),
            );
            let mut t = d.begin_texture_mode(th, &mut self.b);
            let mut s = t.begin_shader_mode(&mut self.blur);
            s.draw_texture_pro(
                &self.a,
                src(w / 2.0, h / 2.0),
                Rectangle::new(0.0, 0.0, w / 2.0, h / 2.0),
                Vector2::zero(),
                0.0,
                Color::WHITE,
            );
        }
    }

    fn comp<D: RaylibDraw + RaylibShaderModeExt>(&mut self, d: &mut D, sc: &scene::Scene) {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let loc = |s: &Shader, n: &str| s.get_shader_location(n);
        let l = [
            loc(&self.comp, "res"),
            loc(&self.comp, "color"),
            loc(&self.comp, "pulse"),
            loc(&self.comp, "texture1"),
        ];
        self.comp.set_shader_value(l[0], Vector2::new(w, h));
        self.comp.set_shader_value(
            l[1],
            Vector3::new(
                scene::MODES[sc.mode].1[0],
                scene::MODES[sc.mode].1[1],
                scene::MODES[sc.mode].1[2],
            ),
        );
        self.comp.set_shader_value(l[2], sc.pulse);
        let (sh, tex) = (*self.comp.as_ref(), *self.b.texture().as_ref());
        let mut s = d.begin_shader_mode(&mut self.comp);
        // must be set inside shader mode, and the safe wrapper can't (the shader is mutably borrowed)
        unsafe { raylib::ffi::SetShaderValueTexture(sh, l[3], tex) };
        s.draw_texture_pro(
            &self.scene_rt,
            Rectangle::new(0.0, 0.0, w, -h),
            Rectangle::new(0.0, 0.0, w, h),
            Vector2::zero(),
            0.0,
            Color::WHITE,
        );
    }
}

fn report(what: &str, w: i32, h: i32, ms: &mut [f64]) {
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let avg = ms.iter().sum::<f64>() / ms.len() as f64;
    let p = |q: f64| ms[((ms.len() - 1) as f64 * q) as usize];
    println!(
        "{what} [raylib {w}x{h}] n={} avg={avg:.3}ms p50={:.3} p99={:.3} max={:.3} -> {:.0} fps",
        ms.len(),
        p(0.5),
        p(0.99),
        ms[ms.len() - 1],
        1000.0 / avg
    );
}

fn main() {
    let mode: usize = arg("--mode").and_then(|m| m.parse().ok()).unwrap_or(0);
    let headless = arg("--png").is_some() || arg("--bench").is_some();
    let (hw, hh) = arg("--size")
        .and_then(|s| {
            s.split_once('x')
                .map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap()))
        })
        .unwrap_or((1920, 1080));
    let mut builder = raylib::init();
    builder
        .title("oqo gfx-raylib")
        .log_level(TraceLogLevel::LOG_WARNING);
    if headless {
        // Window is only a GL context here; `.hidden()` at init aborts on macOS (GLFW ObjC
        // exception), so open a tiny window and hide it after init. Render targets are FBOs.
        builder.size(64, 64);
    } else {
        builder.size(1280, 800).vsync().highdpi().resizable();
    }
    let (mut rl, th) = builder.build();
    if headless {
        rl.set_window_state(WindowState::default().set_window_hidden(true));
    }

    if headless {
        let mut g = Gfx::new(&mut rl, &th, hw, hh);
        let mut fin = rl.load_render_texture(&th, hw as u32, hh as u32).unwrap();
        if let Some(path) = arg("--png") {
            let t: f32 = arg("--t").and_then(|m| m.parse().ok()).unwrap_or(1.51);
            let sc = scene::build(t, mode);
            {
                let mut d = rl.begin_drawing(&th);
                g.pre(&mut d, &th, &sc);
                let mut tm = d.begin_texture_mode(&th, &mut fin);
                g.comp(&mut tm, &sc);
            }
            let mut img = fin.texture().load_image().unwrap();
            img.flip_vertical();
            img.export_image(&path);
            println!("wrote {path} ({hw}x{hh})");
        } else {
            let n: u32 = arg("--bench").and_then(|s| s.parse().ok()).unwrap_or(600);
            let mut times = vec![];
            for i in 0..n + 30 {
                let t = i as f32 / 120.0;
                let t0 = Instant::now();
                let sc = scene::build(t, 0);
                {
                    let mut d = rl.begin_drawing(&th);
                    g.pre(&mut d, &th, &sc);
                    let mut tm = d.begin_texture_mode(&th, &mut fin);
                    g.comp(&mut tm, &sc);
                }
                unsafe { glFinish() };
                if i >= 30 {
                    times.push(t0.elapsed().as_secs_f64() * 1000.0);
                }
            }
            report(
                "headless build+draw+GPU (hidden window, incl. swap)",
                hw,
                hh,
                &mut times,
            );
        }
        return;
    }

    let secs: Option<f32> = arg("--secs").and_then(|s| s.parse().ok());
    let (rw, rh) = (rl.get_render_width(), rl.get_render_height());
    let mut g = Gfx::new(&mut rl, &th, rw, rh);
    let mut mode = mode;
    let start = Instant::now();
    let mut last = Instant::now();
    let (mut iv, mut cpu) = (vec![], vec![]);
    while !rl.window_should_close() {
        let t0 = Instant::now();
        let t = start.elapsed().as_secs_f32();
        let (rw, rh) = (rl.get_render_width(), rl.get_render_height());
        if (rw, rh) != g.size && rw > 0 && rh > 0 {
            g = Gfx::new(&mut rl, &th, rw, rh);
        }
        if let Some(k) = rl.get_char_pressed() {
            match k {
                '1'..='5' => mode = k as usize - '1' as usize,
                'f' => rl.toggle_fullscreen(),
                _ => {}
            }
        }
        let sc = scene::build(t, mode);
        {
            let mut d = rl.begin_drawing(&th);
            g.pre(&mut d, &th, &sc);
            d.clear_background(Color::BLACK);
            g.comp(&mut d, &sc);
        }
        cpu.push(t0.elapsed().as_secs_f64() * 1000.0);
        iv.push(last.elapsed().as_secs_f64() * 1000.0);
        last = Instant::now();
        if secs.is_some_and(|s| t > s) {
            break;
        }
    }
    if secs.is_some() {
        let n = iv.len();
        report(
            "windowed frame interval (vsync hint)",
            g.size.0,
            g.size.1,
            &mut iv[10.min(n)..],
        );
        report(
            "windowed CPU per frame (build+draw+swap)",
            g.size.0,
            g.size.1,
            &mut cpu[10.min(n)..],
        );
    }
}
