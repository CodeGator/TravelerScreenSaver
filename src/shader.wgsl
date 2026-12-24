struct Screen {
    size: vec2f,
    // The height of a tear row and the top of the first one, in pixels.
    row_height: f32,
    top: f32,
    // The front symbol size and how far behind a head a row is settling.
    symbol: f32,
    trail: f32,
    rows: u32,
    seed: u32,
    // How much of the desktop goes dark behind a head, from 0 to 1.
    dark: f32,
    // How bright the symbols are, from 0 to 1.
    dim: f32,
    // How far each row's leading symbol has got, four rows to a vector.
    heads: array<vec4f, 64>,
}

@group(0) @binding(0) var<uniform> screen: Screen;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;
@group(0) @binding(3) var desktop: texture_2d<f32>;

fn hash(p: vec2u) -> f32 {
    var x = p.x * 1597334677u ^ p.y * 3812015801u ^ screen.seed * 2798796415u;
    x = (x ^ (x >> 16u)) * 2246822519u;
    x = (x ^ (x >> 13u)) * 3266489917u;
    return f32((x ^ (x >> 16u)) >> 8u) / 16777215.0;
}

fn head(row: i32) -> f32 {
    let r = u32(clamp(row, 0, i32(screen.rows) - 1));
    return screen.heads[r / 4u][r % 4u];
}

struct Corner {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn desktop_vertex(@builtin(vertex_index) index: u32) -> Corner {
    let uv = vec2f(f32((index << 1u) & 2u), f32(index & 2u));
    return Corner(vec4f(uv * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0), 0.0, 1.0), uv);
}

@fragment
fn desktop_fragment(corner: Corner) -> @location(0) vec4f {
    let pixel = corner.position.xy;
    let place = (pixel.y - screen.top) / screen.row_height;
    let row = i32(floor(place));
    // Blend with the neighbouring row near the border between two rows.
    let part = fract(place);
    let near = select(row + 1, row - 1, part < 0.5);
    let share = 0.5 * (1.0 - smoothstep(0.0, 0.22, min(part, 1.0 - part)));

    // Thin slices each run a little ahead or behind, which ragges the edge.
    let slice = vec2u(u32(pixel.y / max(screen.symbol * 0.14, 2.0)), 3u);
    let ragged = (hash(slice) - 0.5) * screen.symbol * 3.0;

    var left = 0.0;
    var pull = 0.0;
    for (var i = 0; i < 2; i++) {
        let at = head(select(near, row, i == 0));
        let weight = select(share, 1.0 - share, i == 0);
        let behind = at + ragged - pixel.x;
        left += weight * (1.0 - smoothstep(-0.5 * screen.symbol, 0.75 * screen.trail, behind));
        // Around the head, the desktop is dragged along with it.
        if (at > -screen.symbol) {
            let reach = exp(-abs(behind) / (screen.symbol * 1.6));
            pull += weight * reach * screen.symbol * (0.4 + 1.4 * hash(slice + vec2u(0u, 1u)));
        }
    }

    let uv = corner.uv - vec2f(pull / screen.size.x, 0.0);
    // At first the desktop stays in view behind the symbols, then goes dark.
    left = 1.0 - (1.0 - left) * screen.dark;
    let color = textureSampleLevel(desktop, smooth_sampler, uv, 0.0).rgb;
    // Premultiplied: fading out lets the background show through.
    return vec4f(color * left, left);
}

struct Symbol {
    // Left, top, width and height, in pixels.
    @location(0) rect: vec4f,
    // Left, top, width and height in the atlas, from 0 to 1.
    @location(1) uv: vec4f,
    // The color of the symbol, and its opacity.
    @location(2) core: vec4f,
    // The color of the glow.
    @location(3) halo: vec4f,
}

struct Drawn {
    @builtin(position) position: vec4f,
    // Where in the symbol's square, from 0 to 1.
    @location(0) local: vec2f,
    @location(1) core: vec4f,
    @location(2) halo: vec3f,
    // The symbol's place in the atlas.
    @location(3) tile: vec4f,
    // How far the symbol is turned, in radians.
    @location(4) turn: f32,
}

@vertex
fn symbol_vertex(@builtin(vertex_index) index: u32, symbol: Symbol) -> Drawn {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let pixel = symbol.rect.xy + corner * symbol.rect.zw;
    let clip = pixel / screen.size * vec2f(2.0, -2.0) + vec2f(-1.0, 1.0);

    var out: Drawn;
    out.position = vec4f(clip, 0.0, 1.0);
    out.local = corner;
    out.core = symbol.core;
    out.halo = symbol.halo.rgb;
    out.tile = symbol.uv;
    out.turn = symbol.halo.w;
    return out;
}

@fragment
fn symbol_fragment(in: Drawn) -> @location(0) vec4f {
    // To turn the symbol, look it up from the other way round, inside its square.
    let c = cos(in.turn);
    let s = sin(in.turn);
    let d = in.local - vec2f(0.5);
    let q = vec2f(c * d.x - s * d.y, s * d.x + c * d.y) + vec2f(0.5);
    let inside = select(0.0, 1.0, all(q >= vec2f(-0.001)) && all(q <= vec2f(1.001)));
    let uv = in.tile.xy + clamp(q, vec2f(0.0), vec2f(1.0)) * in.tile.zw;
    let coverage = textureSample(atlas, smooth_sampler, uv).r * inside;
    let color = mix(in.halo, in.core.rgb, smoothstep(0.4, 0.9, coverage));
    let alpha = coverage * in.core.a * screen.dim;
    return vec4f(color * alpha, alpha);
}
