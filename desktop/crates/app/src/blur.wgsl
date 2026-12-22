// What lies behind a dialog, blurred. The box behind is shrunk, each small
// pixel the mean of a square of pixels, then blurred across and down, and
// drawn back between its pixels. Mirrors paint/backdrop.rs on the CPU.

struct Quad {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) rect: vec4f,
    @location(1) @interpolate(flat) shape: vec4f,
    @location(2) @interpolate(flat) back: vec4f,
}

@group(0) @binding(0) var picture: texture_2d<f32>;

@group(0) @binding(1) var soft: sampler;

// The UI's instances; what the slots carry is said at each step.
@vertex
fn vertex(@builtin(vertex_index) i: u32,
          @location(0) rect: vec4f,
          @location(1) clip: vec4f,
          @location(2) shape: vec4f,
          @location(3) back: vec4f,
          @location(4) scale: vec2f) -> Quad {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let pos = (clip.xy + corner * clip.zw) * scale + vec2f(-1, 1);
    return Quad(vec4f(pos, 0, 1), rect, shape, back);
}

// The pixel a picture of `size` has at `at` when its edges mirror it.
fn mirrored(at: vec2i, size: vec2i) -> vec2i {
    let turn = 2 * size;
    let i = ((at % turn) + turn) % turn;
    return select(turn - 1 - i, i, i < size);
}

// rect is the box in the target behind, shape.x a square's side and
// shape.y the small pixels around the box.
@fragment
fn shrink(q: Quad) -> @location(0) vec4f {
    let side = i32(q.shape.x);
    let size = vec2i(q.rect.zw);
    let first = (vec2i(q.position.xy) - i32(q.shape.y)) * side;
    var sum = vec4f(0.0);
    if side > 1 && all(first >= vec2i(0)) && all(first + side <= size) {
        // A sample in the middle of four pixels is their mean.
        let texels = vec2f(textureDimensions(picture));
        let start = q.rect.xy + vec2f(first) + 1.0;
        let pairs = side / 2;
        for (var y = 0; y < pairs; y++) {
            for (var x = 0; x < pairs; x++) {
                let at = (start + 2.0 * vec2f(f32(x), f32(y))) / texels;
                sum += textureSampleLevel(picture, soft, at, 0.0);
            }
        }
        return sum / f32(pairs * pairs);
    }
    let origin = vec2i(q.rect.xy);
    for (var y = 0; y < side; y++) {
        for (var x = 0; x < side; x++) {
            sum += textureLoad(picture, origin + mirrored(first + vec2i(x, y), size), 0);
        }
    }
    return sum / f32(side * side);
}

// shape is the way it goes, the standard deviation and how far it reaches.
// Two neighbours are read as one sample between them, and their weights
// come from each other: that of the pixel n away is fall^(n * n).
@fragment
fn spread(q: Quad) -> @location(0) vec4f {
    let size = vec2f(textureDimensions(picture));
    let at = q.position.xy;
    let reach = i32(q.shape.w);
    let fall = exp(-0.5 / (q.shape.z * q.shape.z));
    var weight = fall;
    var next = fall * fall * fall;
    var sum = textureLoad(picture, vec2i(at), 0);
    var total = 1.0;
    for (var i = 1; i <= reach; i += 2) {
        let one = weight;
        weight *= next;
        next *= fall * fall;
        let two = select(0.0, weight, i < reach);
        weight *= next;
        next *= fall * fall;
        let both = one + two;
        let away = q.shape.xy * (f32(i) + two / max(both, 1e-20));
        sum += both * textureSampleLevel(picture, soft, (at + away) / size, 0.0);
        sum += both * textureSampleLevel(picture, soft, (at - away) / size, 0.0);
        total += 2.0 * both;
    }
    return sum / total;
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

// The blur in its place: shape is what to add on the way back to the small
// picture, the corner radius and the saturation.
@fragment
fn fragment(q: Quad) -> @location(0) vec4f {
    let p = q.position.xy;
    let at = vec2f(dot(q.back.xy, p), dot(q.back.zw, p)) + q.shape.xy;
    let seen = textureSampleLevel(picture, soft, at / vec2f(textureDimensions(picture)), 0.0);
    let grey = vec3f(dot(seen.rgb, vec3f(0.213, 0.715, 0.072)));
    let rgb = clamp(grey + (seen.rgb - grey) * q.shape.w, vec3f(0.0), vec3f(seen.a));
    let inside = floor(p) - q.rect.xy;
    let edge = coverage(min(inside, q.rect.zw - inside - 1.0), q.shape.z);
    return vec4f(rgb, seen.a) * edge;
}
