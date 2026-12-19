// Desenha o frame do core em tela cheia (triângulo único), com scanlines opcionais.
//
// Modos de redimensionar:
// - pixel: o texel mais próximo, a pixel art crua (em escala quebrada, pixels desiguais);
// - suave (2D): "sharp bilinear": cada pixel do console vira um bloco liso e só a faixa de
//   1 pixel da tela na borda entre dois deles é misturada, então todos saem do mesmo
//   tamanho e continuam nítidos;
// - TV de tubo (SNES): cada linha do console é um feixe gaussiano que engrossa onde a
//   imagem é clara (como o feixe de elétrons), mais a máscara de fósforo RGB da tela;
// - tela LCD (GBA): o suave com a grade escura entre os pixels;
// - nítido (3D: PS1, N64, PS2): bicúbico com realce (Mitchell-Netravali com B = 0 e C
//   ajustável; C = 0,5 é o Catmull-Rom, acima disso realça as bordas) e sem halo: o
//   resultado fica preso entre o menor e o maior dos 4 texels vizinhos, como o FSR faz.
//   Em escalas quebradas (1024x896 numa tela de 1080p) evita os pixels desiguais do
//   "nearest" sem borrar como o bilinear.

struct Params {
    scanlines: f32,
    src_height: f32,
    // 0 = pixel, 1 = nítido, 2 = suave, 3 = TV de tubo, 4 = tela LCD
    mode: f32,
    // C do filtro cúbico (0,5 a 1,0)
    sharpness: f32,
    // tamanho da imagem na tela, em pixels
    out_size: vec2<f32>,
    // 1 se a superfície é sRGB (o shader já recebe e devolve cor linear)
    linear: f32,
    _pad: f32,
};

const MODE_SHARP: i32 = 1;
const MODE_SMOOTH: i32 = 2;
const MODE_CRT: i32 = 3;
const MODE_LCD: i32 = 4;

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

fn texel(p: vec2<i32>, dim: vec2<i32>) -> vec3<f32> {
    return textureLoad(frame_tex, clamp(p, vec2<i32>(0, 0), dim - vec2<i32>(1, 1)), 0).rgb;
}

// Peso cúbico (Mitchell-Netravali com B = 0).
fn cubic(x: f32, c: f32) -> f32 {
    let a = abs(x);
    if (a < 1.0) {
        return (2.0 - c) * a * a * a + (c - 3.0) * a * a + 1.0;
    }
    if (a < 2.0) {
        return c * (-a * a * a + 5.0 * a * a - 8.0 * a + 4.0);
    }
    return 0.0;
}

fn sharp(uv: vec2<f32>) -> vec3<f32> {
    let dim = vec2<i32>(textureDimensions(frame_tex));
    let pos = uv * vec2<f32>(dim) - vec2<f32>(0.5, 0.5);
    let base = floor(pos);
    let f = pos - base;
    let b = vec2<i32>(base);
    let c = params.sharpness;
    var sum = vec3<f32>(0.0);
    var wsum = 0.0;
    for (var j = -1; j <= 2; j++) {
        let wy = cubic(f32(j) - f.y, c);
        for (var i = -1; i <= 2; i++) {
            let w = cubic(f32(i) - f.x, c) * wy;
            sum += texel(b + vec2<i32>(i, j), dim) * w;
            wsum += w;
        }
    }
    let color = sum / wsum;
    // sem halo: não passa do que os 4 texels mais próximos têm
    let t00 = texel(b, dim);
    let t10 = texel(b + vec2<i32>(1, 0), dim);
    let t01 = texel(b + vec2<i32>(0, 1), dim);
    let t11 = texel(b + vec2<i32>(1, 1), dim);
    let lo = min(min(t00, t10), min(t01, t11));
    let hi = max(max(t00, t10), max(t01, t11));
    return clamp(color, lo, hi);
}

// Pixels da tela por pixel do console, em cada eixo.
fn out_scale(dim: vec2<i32>) -> vec2<f32> {
    return max(params.out_size / vec2<f32>(dim), vec2<f32>(1.0, 1.0));
}

// Sharp bilinear num eixo: `p` em coordenadas de texel (centro em n + 0,5); devolve onde
// amostrar com interpolação linear para que só a borda de 1 pixel da tela se misture.
fn sharp_coord(p: f32, scale: f32) -> f32 {
    let fl = floor(p);
    let d = p - fl - 0.5;
    let region = 0.5 - 0.5 / scale;
    return fl + (d - clamp(d, -region, region)) * scale + 0.5;
}

fn bilinear(p: vec2<f32>, dim: vec2<i32>) -> vec3<f32> {
    let q = p - vec2<f32>(0.5, 0.5);
    let b = floor(q);
    let f = q - b;
    let i = vec2<i32>(b);
    let top = mix(texel(i, dim), texel(i + vec2<i32>(1, 0), dim), f.x);
    let bottom = mix(texel(i + vec2<i32>(0, 1), dim), texel(i + vec2<i32>(1, 1), dim), f.x);
    return mix(top, bottom, f.y);
}

fn smooth_px(uv: vec2<f32>) -> vec3<f32> {
    let dim = vec2<i32>(textureDimensions(frame_tex));
    let p = uv * vec2<f32>(dim);
    let s = out_scale(dim);
    return bilinear(vec2<f32>(sharp_coord(p.x, s.x), sharp_coord(p.y, s.y)), dim);
}

fn to_linear(c: vec3<f32>) -> vec3<f32> {
    if (params.linear > 0.5) {
        return c;
    }
    return pow(c, vec3<f32>(2.2));
}

fn from_linear(c: vec3<f32>) -> vec3<f32> {
    if (params.linear > 0.5) {
        return c;
    }
    return pow(c, vec3<f32>(1.0 / 2.2));
}

// Uma linha do console no ponto x (sharp bilinear na horizontal), em cor linear.
fn crt_row(row: i32, x: f32, scale_x: f32, dim: vec2<i32>) -> vec3<f32> {
    let q = sharp_coord(x, scale_x) - 0.5;
    let b = floor(q);
    let i = i32(b);
    let c = mix(texel(vec2<i32>(i, row), dim), texel(vec2<i32>(i + 1, row), dim), q - b);
    return to_linear(c);
}

// Feixe gaussiano a `d` linhas do centro; mais largo quanto mais clara a cor.
fn beam(d: f32, c: vec3<f32>) -> vec3<f32> {
    let w = mix(vec3<f32>(0.26), vec3<f32>(0.44), sqrt(c));
    let x = d / w;
    return exp(-0.5 * x * x);
}

fn crt(uv: vec2<f32>, frag: vec2<f32>) -> vec3<f32> {
    let dim = vec2<i32>(textureDimensions(frame_tex));
    let p = uv * vec2<f32>(dim);
    let s = out_scale(dim);
    let y = p.y - 0.5;
    let row = floor(y);
    let dy = y - row;
    let r = i32(row);
    let c0 = crt_row(r, p.x, s.x, dim);
    let c1 = crt_row(r + 1, p.x, s.x, dim);
    var color = c0 * beam(dy, c0) + c1 * beam(1.0 - dy, c1);
    // Máscara de abertura (faixas R, G, B de 1 pixel da tela). Só aparece com espaço:
    // em janela pequena viraria moiré.
    let strength = clamp((s.y - 2.0) * 0.5, 0.0, 1.0) * 0.22;
    let k = u32(frag.x) % 3u;
    var mask = vec3<f32>(1.0 - strength);
    mask[k] = 1.0;
    color *= mask;
    // devolve o brilho que as linhas escuras e a máscara tiram
    color *= 1.32 / (1.0 - strength * 0.667);
    return from_linear(clamp(color, vec3<f32>(0.0), vec3<f32>(1.0)));
}

fn lcd(uv: vec2<f32>) -> vec3<f32> {
    let dim = vec2<i32>(textureDimensions(frame_tex));
    let p = uv * vec2<f32>(dim);
    let s = out_scale(dim);
    let color = bilinear(vec2<f32>(sharp_coord(p.x, s.x), sharp_coord(p.y, s.y)), dim);
    // distância até a borda do pixel do console, em pixels da tela
    let f = fract(p);
    let edge = min(f, vec2<f32>(1.0) - f) * s;
    let g = smoothstep(0.0, 1.0, min(edge.x, edge.y));
    // a grade só aparece com 3 pixels da tela ou mais por pixel do console
    let strength = clamp((min(s.x, s.y) - 2.0) * 0.5, 0.0, 1.0) * 0.28;
    return to_linear_mul(color, (1.0 - strength * (1.0 - g)) * (1.0 + strength * 0.35));
}

// Multiplica o brilho em luz linear (o escurecimento da grade fica igual com ou sem sRGB).
fn to_linear_mul(c: vec3<f32>, k: f32) -> vec3<f32> {
    return from_linear(min(to_linear(c) * k, vec3<f32>(1.0)));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    var color: vec3<f32>;
    let mode = i32(params.mode + 0.5);
    if (mode == MODE_SHARP) {
        color = sharp(in.uv);
    } else if (mode == MODE_SMOOTH) {
        color = smooth_px(in.uv);
    } else if (mode == MODE_CRT) {
        // já tem as linhas de varredura
        return vec4<f32>(crt(in.uv, in.pos.xy), 1.0);
    } else if (mode == MODE_LCD) {
        color = lcd(in.uv);
    } else {
        color = textureSample(frame_tex, frame_smp, in.uv).rgb;
    }
    if (params.scanlines > 0.5) {
        // Escurece a borda de cada linha original do console.
        let d = abs(fract(in.uv.y * params.src_height) - 0.5) * 2.0;
        color = color * (1.0 - 0.45 * d * d) * 1.12;
    }
    return vec4<f32>(color, 1.0);
}
