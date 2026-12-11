// Desenha o frame do core em tela cheia (triângulo único), com scanlines opcionais.

struct Params {
    scanlines: f32,
    src_height: f32,
    _pad0: f32,
    _pad1: f32,
};

@group(0) @binding(0) var frame_tex: texture_2d<f32>;
@group(0) @binding(1) var frame_smp: sampler;
@group(0) @binding(2) var<uniform> params: Params;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> VsOut {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let xy = corners[i];
    var out: VsOut;
    out.pos = vec4<f32>(xy, 0.0, 1.0);
    out.uv = vec2<f32>((xy.x + 1.0) * 0.5, 1.0 - (xy.y + 1.0) * 0.5);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var color = textureSample(frame_tex, frame_smp, in.uv).rgb;
    if (params.scanlines > 0.5) {
        // Escurece a borda de cada linha original do console.
        let d = abs(fract(in.uv.y * params.src_height) - 0.5) * 2.0;
        color = color * (1.0 - 0.45 * d * d) * 1.12;
    }
    return vec4<f32>(color, 1.0);
}
