struct U {
    res: vec2f,
    cell: vec2f,
    color: vec3f,
    pulse: f32,
    dir: vec2f,
    glow: f32,
    time: f32,
};
@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var tex0: texture_2d<f32>;
@group(0) @binding(2) var tex1: texture_2d<f32>;
@group(0) @binding(3) var samp: sampler;

// ---- scene pass: one quad per cell -------------------------------------
struct CellIn {
    @location(0) cell: vec2u,
    @location(1) glyph: u32,
    @location(2) dots: u32,
    @location(3) levels: vec2f,
};
struct CellV {
    @builtin(position) pos: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) glyph: u32,
    @location(2) @interpolate(flat) dots: u32,
    @location(3) @interpolate(flat) levels: vec2f,
};

@vertex
fn vs_cell(@builtin(vertex_index) vi: u32, c: CellIn) -> CellV {
    var q = array<vec2f, 6>(vec2f(0,0), vec2f(1,0), vec2f(0,1), vec2f(1,0), vec2f(1,1), vec2f(0,1));
    let corner = q[vi];
    let px = (vec2f(c.cell) + corner) * u.cell;
    var o: CellV;
    o.pos = vec4f(px.x / u.res.x * 2.0 - 1.0, 1.0 - px.y / u.res.y * 2.0, 0.0, 1.0);
    o.uv = corner;
    o.glyph = c.glyph;
    o.dots = c.dots;
    o.levels = c.levels;
    return o;
}

@fragment
fn fs_cell(v: CellV) -> @location(0) vec4f {
    let p = v.uv * u.cell;
    var cover = 0.0;
    if (v.glyph > 0u) {
        let g = vec2u(v.glyph % 16u, v.glyph / 16u);
        let px = vec2u(vec2f(g) * u.cell + min(p, u.cell - 1.0));
        cover = textureLoad(tex0, px, 0).r * v.levels.x;
    }
    var dot = 0.0;
    if (v.dots != 0u) {
        let sx = u.cell.x * 0.4;
        let sy = u.cell.y * 0.25;
        let r = 0.36 * min(sx, sy);
        for (var b = 0u; b < 8u; b++) {
            if ((v.dots & (1u << b)) == 0u) { continue; }
            var col = 0u; var row = 0u;
            if (b < 3u) { col = 0u; row = b; }
            else if (b < 6u) { col = 1u; row = b - 3u; }
            else if (b == 6u) { col = 0u; row = 3u; }
            else { col = 1u; row = 3u; }
            let c = vec2f(u.cell.x * (0.3 + 0.4 * f32(col)), (f32(row) + 0.5) * sy);
            dot = max(dot, smoothstep(r + 0.7, r - 0.7, distance(p, c)));
        }
        dot = dot * v.levels.y;
    }
    // dots get a hot white core so glow has something to bloom.
    let a = max(cover, dot);
    let col = u.color * a + vec3f(0.35) * dot * dot;
    return vec4f(col, 1.0);
}

// ---- fullscreen passes ---------------------------------------------------
struct FsV { @builtin(position) pos: vec4f, @location(0) uv: vec2f };

@vertex
fn vs_fs(@builtin(vertex_index) vi: u32) -> FsV {
    var q = array<vec2f, 3>(vec2f(0,0), vec2f(2,0), vec2f(0,2));
    var o: FsV;
    o.uv = q[vi];
    o.pos = vec4f(q[vi].x * 2.0 - 1.0, 1.0 - q[vi].y * 2.0, 0.0, 1.0);
    return o;
}

@fragment
fn fs_blur(v: FsV) -> @location(0) vec4f {
    // 9-tap gaussian, `dir` is the per-tap uv step.
    var w = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var acc = textureSample(tex0, samp, v.uv).rgb * w[0];
    for (var i = 1; i < 5; i++) {
        let o = u.dir * f32(i);
        acc += textureSample(tex0, samp, v.uv + o).rgb * w[i];
        acc += textureSample(tex0, samp, v.uv - o).rgb * w[i];
    }
    return vec4f(acc, 1.0);
}

@fragment
fn fs_comp(v: FsV) -> @location(0) vec4f {
    let scene = textureSample(tex0, samp, v.uv).rgb;
    let glow = textureSample(tex1, samp, v.uv).rgb;
    // dark tinted background with a soft vignette
    let c = v.uv - 0.5;
    let vig = 1.0 - dot(c, c) * 0.9;
    var col = u.color * 0.035 * vig;
    // edge pulse: glow hugging the screen border, decays with the beat
    let px = v.uv * u.res;
    let d = min(min(px.x, u.res.x - px.x), min(px.y, u.res.y - px.y));
    let edge = exp(-d / (0.05 * u.res.y)) * u.pulse;
    col += u.color * edge * 0.9;
    col += scene + glow * u.glow;
    return vec4f(col, 1.0);
}
