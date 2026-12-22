struct Quad {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) rect: vec4f,
    @location(1) @interpolate(flat) shape: vec4f,
    @location(2) @interpolate(flat) color: vec4f,
}

@group(0) @binding(0) var atlas: texture_2d<f32>;

@group(0) @binding(1) var art: texture_2d<f32>;

@group(0) @binding(2) var sprites: texture_2d<f32>;

@vertex
fn vertex(@builtin(vertex_index) i: u32,
          @location(0) rect: vec4f,
          @location(1) clip: vec4f,
          @location(2) shape: vec4f,
          @location(3) color: vec4f,
          @location(4) scale: vec2f) -> Quad {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let pos = (clip.xy + corner * clip.zw) * scale + vec2f(-1, 1);
    return Quad(vec4f(pos, 0, 1), rect, shape, color);
}

// Mirror the eight vertical samples in paint::Edge for corner pixels only.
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

// The error function, as in paint::shadow.
fn erf4(x: vec4f) -> vec4f {
    let a = min(abs(x), vec4f(4.0));
    let d = 1.0 + a * (0.278393 + a * (0.230389 + a * (0.000972 + a * 0.078108)));
    let q = d * d;
    return sign(x) * (1.0 - 1.0 / (q * q));
}

// What strips `side` to either side of the middle leave at `v`.
fn strips(v: f32, side: vec4f, k: f32) -> vec4f {
    return (erf4((v + side) * k) - erf4((v - side) * k)) * 0.5;
}

// The blurred box of paint::shadow: the strip between its corners, and the
// eight that follow their arcs.
fn shadow(p: vec2f, size: vec2f, radius: f32, sigma: f32, reach: f32) -> f32 {
    let v = abs(p + 0.5 - size * 0.5);
    let body = size * 0.5 - reach;
    let straight = body - radius;
    // Far from every edge: most of what lies under a card.
    if all(v < straight - 3.5 * sigma) { return 1.0; }
    let k = 0.70710678 / sigma;
    let ends = strips(v.y, vec4f(straight.y), k).x;
    let low = strips(v.y, straight.y + radius * vec4f(0.1950903, 0.3826834, 0.5555702, 0.7071068), k);
    let high = strips(v.y, straight.y + radius * vec4f(0.8314696, 0.9238795, 0.9807853, 1.0), k);
    let wide = strips(v.x, straight.x + radius * vec4f(0.9936199, 0.9556887, 0.8813163, 0.7734430), k);
    let narrow = strips(v.x, straight.x + radius * vec4f(0.6364012, 0.4759401, 0.2999510, 0.1303122), k);
    let share = ends * strips(v.x, vec4f(body.x), k).x
        + dot(low - vec4f(ends, low.xyz), wide)
        + dot(high - vec4f(low.w, high.xyz), narrow);
    return round(share * 255.0) / 255.0;
}

// A texel of the picture `source`, its first texel and its size. The artwork
// is one image; a sprite's rows follow one another with no gap.
fn texel(baked: bool, source: vec4i, at: vec2i) -> vec4f {
    if baked { return textureLoad(art, source.xy + at, 0); }
    let i = source.x + source.y * 2048 + at.x + at.y * source.z;
    return textureLoad(sprites, vec2i(i % 2048, i / 2048), 0);
}

// Pixel `p` of a picture drawn `size` large, as paint/sample.rs has it: the
// mean of one to eight bilinear taps a side, and at its own size the texel
// itself. One texel a turn: a renderer without a GPU runs the first turn for
// every pixel of the window, picture or not.
fn picture(baked: bool, source: vec4i, p: vec2f, size: vec2f) -> vec4f {
    let d = vec2u(size);
    let same = all(vec2u(source.zw) == d);
    let n = clamp((vec2u(source.zw) + 2u * d - 1u) / (2u * d), vec2u(1u), vec2u(8u));
    let s = vec2f(source.zw) / size;
    var sum = vec4f(0.0);
    var tap = vec2u(0u);
    var corner = 0u;
    loop {
        let t = (p + (vec2f(tap) + 0.5) / vec2f(n)) * s - 0.5;
        let first = floor(t);
        let next = vec2u(corner & 1u, corner >> 1u);
        let beside = clamp(vec2i(first) + vec2i(next), vec2i(0), source.zw - 1);
        let c = texel(baked, source, select(beside, vec2i(p), same));
        if same { return c; }
        let f = t - first;
        let share = select(1.0 - f, f, next == vec2u(1u));
        // Colours count by their alpha.
        let a = share.x * share.y * c.a;
        sum += vec4f(c.rgb * a, a);
        continuing {
            corner = (corner + 1u) & 3u;
            if corner == 0u {
                tap.x += 1u;
                if tap.x == n.x { tap = vec2u(0u, tap.y + 1u); }
            }
            break if tap.y == n.y;
        }
    }
    if sum.a <= 0.0 { return vec4f(0.0); }
    return vec4f(sum.rgb / sum.a, sum.a / f32(n.x * n.y));
}

@fragment
fn fragment(q: Quad) -> @location(0) vec4f {
    let p = floor(q.position.xy) - q.rect.xy;
    if q.shape.x < 0.0 {
        // From -2 a sprite, under it cut to a circle.
        let d = (p + 0.5) / q.rect.zw * 2.0 - 1.0;
        if q.shape.x < -2.0 && dot(d, d) > 1.0 { return vec4f(0.0); }
        let color = picture(q.shape.x >= -1.0, vec4i(q.color), p, q.rect.zw);
        // A picture in a rounded rectangle: shape.y is its radius.
        if q.shape.y > 0.0 {
            let edge = coverage(min(p, q.rect.zw - p - 1.0), q.shape.y);
            return vec4f(color.rgb, color.a * edge);
        }
        return color;
    }
    var alpha = 1.0;
    if q.shape.z >= 0.0 {
        alpha = textureLoad(atlas, vec2i(p + q.shape.zw), 0).r;
    } else if q.shape.w >= 0.0 {
        // No mask, but a reach: a shadow. shape.y is its deviation.
        alpha = shadow(p, q.rect.zw, q.shape.x, q.shape.y, q.shape.w);
        if q.shape.z <= -2.0 {
            // Outside its box alone, which stands -2 - shape.z higher.
            let at = p - q.shape.w - vec2f(0.0, q.shape.z + 2.0);
            let size = q.rect.zw - 2.0 * q.shape.w;
            alpha *= 1.0 - coverage(min(at, size - at - 1.0), q.shape.x);
            alpha = round(alpha * 255.0) / 255.0;
        }
    } else {
        let d = min(p, q.rect.zw - p - 1.0);
        let radius = q.shape.x;
        let stroke = q.shape.y;
        alpha = coverage(d, radius);
        if stroke > 0.0 {
            alpha -= coverage(d - stroke, max(radius - stroke, 0.0));
        }
    }
    return vec4f(q.color.rgb, round(q.color.a * alpha * 255.0) / 255.0);
}
