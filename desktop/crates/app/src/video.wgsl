// Video pictures: the three 8-bit planes of I420 at the stream's own size,
// shrunk with a box of bilinear taps and converted from BT.601 studio
// range. Every step mirrors paint/video.rs on the CPU, in f32 and in the
// same order, so both draw the same picture.

struct Quad {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) rect: vec4f,
    @location(1) @interpolate(flat) shape: vec4f,
    @location(2) @interpolate(flat) dest: vec4f,
}

@group(0) @binding(0) var luma: texture_2d<f32>;

@group(0) @binding(1) var blue: texture_2d<f32>;

@group(0) @binding(2) var red: texture_2d<f32>;

// The UI's instances: shape is (radius, 0, dest.x, dest.y) and the colour
// slot carries the size the picture is drawn at.
@vertex
fn vertex(@builtin(vertex_index) i: u32,
          @location(0) rect: vec4f,
          @location(1) clip: vec4f,
          @location(2) shape: vec4f,
          @location(3) dest: vec4f,
          @location(4) scale: vec2f) -> Quad {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let pos = (clip.xy + corner * clip.zw) * scale + vec2f(-1, 1);
    return Quad(vec4f(pos, 0, 1), rect, shape, dest);
}

// As in ui.wgsl: the eight vertical samples of paint::Edge.
fn coverage(d: vec2f, r: f32) -> f32 {
    if min(d.x, d.y) < 0.0 { return 0.0; }
    if max(d.x, d.y) >= r { return 1.0; }
    var sum = 0.0;
    for (var i = 0; i < 8; i++) {
        let y = d.y + (f32(i) + 0.5) / 8.0;
        let inset = r - sqrt(y * (2.0 * r - y));
        sum += clamp(d.x + 1.0 - inset, 0.0, 1.0);
    }
    return round(sum * (255.0 / 8.0)) / 255.0;
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    return a + (b - a) * t;
}

// One plane at the picture's pixel `l`, the picture drawn `d` wide and
// high: the mean of one to three bilinear taps a side, rows outermost.
fn plane(t: texture_2d<f32>, l: vec2f, d: vec2u) -> f32 {
    let size = textureDimensions(t);
    let n = clamp((size + 2u * d - 1u) / (2u * d), vec2u(1u), vec2u(3u));
    let s = vec2f(size) / vec2f(d);
    let last = vec2i(size) - 1;
    var sum = 0.0;
    for (var j = 0u; j < n.y; j++) {
        let ty = (l.y + (f32(j) + 0.5) / f32(n.y)) * s.y - 0.5;
        let y0 = floor(ty);
        let fy = ty - y0;
        let ya = clamp(i32(y0), 0, last.y);
        let yb = clamp(i32(y0) + 1, 0, last.y);
        for (var i = 0u; i < n.x; i++) {
            let tx = (l.x + (f32(i) + 0.5) / f32(n.x)) * s.x - 0.5;
            let x0 = floor(tx);
            let fx = tx - x0;
            let xa = clamp(i32(x0), 0, last.x);
            let xb = clamp(i32(x0) + 1, 0, last.x);
            let a = textureLoad(t, vec2i(xa, ya), 0).r * 255.0;
            let b = textureLoad(t, vec2i(xb, ya), 0).r * 255.0;
            let c = textureLoad(t, vec2i(xa, yb), 0).r * 255.0;
            let e = textureLoad(t, vec2i(xb, yb), 0).r * 255.0;
            sum += lerp(lerp(a, b, fx), lerp(c, e, fx), fy);
        }
    }
    return sum / f32(n.x * n.y);
}

@fragment
fn fragment(q: Quad) -> @location(0) vec4f {
    let at = floor(q.position.xy);
    // The corners round on the rectangle; the picture is read from where
    // it lands.
    let p = at - q.rect.xy;
    let l = at - q.shape.zw;
    let d = vec2u(q.dest.xy);
    let y = plane(luma, l, d) - 16.0;
    let u = plane(blue, l, d) - 128.0;
    let v = plane(red, l, d) - 128.0;
    let rgb = vec3f(
        1.164383 * y + 1.596027 * v,
        1.164383 * y - 0.391762 * u - 0.812968 * v,
        1.164383 * y + 2.017232 * u,
    );
    let edge = coverage(min(p, q.rect.zw - p - 1.0), q.shape.x);
    return vec4f(clamp(rgb / 255.0, vec3f(0.0), vec3f(1.0)), edge);
}
