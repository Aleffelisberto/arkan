// Pós-processamento dos consoles 3D, na resolução do próprio jogo (antes de esticar até a
// tela, que é feito por blit.wgsl): o serrilhado e as cores são corrigidos onde nasceram.
//
// - FXAA (o "lite", da família do FXAA 2 da NVIDIA): acha a direção da borda pela luma dos
//   4 vizinhos em diagonal e mistura ao longo dela, só onde há contraste. Barato (5 + 4
//   leituras) e não borra as áreas lisas.
// - Vibrance: satura mais as cores apagadas que as já fortes (pele e céu não estouram).

struct Params {
    // 1 = FXAA
    fxaa: f32,
    // 0 = sem realce de cor; 0,25 é discreto
    vibrance: f32,
    // 1 se as texturas são sRGB (o shader recebe e devolve cor linear)
    linear: f32,
    _pad: f32,
};

@group(0) @binding(0) var src: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var<uniform> params: Params;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    var corners = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let xy = corners[i];
    var out: VsOut;
    out.pos = vec4<f32>(xy, 0.0, 1.0);
    out.uv = vec2<f32>((xy.x + 1.0) * 0.5, 1.0 - (xy.y + 1.0) * 0.5);
    return out;
}

// Cor como o olho vê (gama): a FXAA e o realce trabalham nela.
fn tap(uv: vec2<f32>) -> vec3<f32> {
    let c = textureSampleLevel(src, smp, uv, 0.0).rgb;
    if (params.linear > 0.5) {
        return sqrt(c);
    }
    return c;
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.299, 0.587, 0.114));
}

const REDUCE_MIN: f32 = 1.0 / 128.0;
const REDUCE_MUL: f32 = 1.0 / 8.0;
const SPAN_MAX: f32 = 8.0;

fn fxaa(uv: vec2<f32>, px: vec2<f32>) -> vec3<f32> {
    let m = tap(uv);
    let nw = luma(tap(uv + vec2<f32>(-1.0, -1.0) * px));
    let ne = luma(tap(uv + vec2<f32>(1.0, -1.0) * px));
    let sw = luma(tap(uv + vec2<f32>(-1.0, 1.0) * px));
    let se = luma(tap(uv + vec2<f32>(1.0, 1.0) * px));
    let lm = luma(m);
    let lo = min(lm, min(min(nw, ne), min(sw, se)));
    let hi = max(lm, max(max(nw, ne), max(sw, se)));
    // pouco contraste: área lisa, fica como está
    if (hi - lo < max(0.0312, hi * 0.125)) {
        return m;
    }
    var dir = vec2<f32>(-((nw + ne) - (sw + se)), (nw + sw) - (ne + se));
    let reduce = max((nw + ne + sw + se) * 0.25 * REDUCE_MUL, REDUCE_MIN);
    let rcp_min = 1.0 / (min(abs(dir.x), abs(dir.y)) + reduce);
    dir = clamp(dir * rcp_min, vec2<f32>(-SPAN_MAX), vec2<f32>(SPAN_MAX)) * px;
    let a = 0.5 * (tap(uv + dir * (1.0 / 3.0 - 0.5)) + tap(uv + dir * (2.0 / 3.0 - 0.5)));
    let b = a * 0.5 + 0.25 * (tap(uv - dir * 0.5) + tap(uv + dir * 0.5));
    let lb = luma(b);
    if (lb < lo || lb > hi) {
        return a;
    }
    return b;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let dim = vec2<f32>(textureDimensions(src));
    let px = 1.0 / dim;
    var c: vec3<f32>;
    if (params.fxaa > 0.5) {
        c = fxaa(in.uv, px);
    } else {
        c = tap(in.uv);
    }
    if (params.vibrance > 0.0) {
        let l = luma(c);
        let sat = max(c.r, max(c.g, c.b)) - min(c.r, min(c.g, c.b));
        c = clamp(mix(vec3<f32>(l), c, 1.0 + params.vibrance * (1.0 - sat)), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    if (params.linear > 0.5) {
        c = c * c;
    }
    return vec4<f32>(c, 1.0);
}
