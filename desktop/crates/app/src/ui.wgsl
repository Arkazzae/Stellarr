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

@fragment
fn fragment(q: Quad) -> @location(0) vec4f {
    let p = floor(q.position.xy) - q.rect.xy;
    if q.shape.x < 0.0 {
        if q.shape.x < -1.0 {
            let uv = (p + 0.5) / q.rect.zw;
            let d = uv * 2.0 - 1.0;
            if q.shape.x < -2.0 && dot(d,d)>1.0 {return vec4f(0.0);}
            // In integers, as Surface::cover samples on the CPU: a float
            // product can land just under a whole texel and take its
            // neighbour.
            let offset = (2 * vec2i(p) + 1) * vec2i(q.color.zw) / (2 * vec2i(q.rect.zw));
            let idx = i32(q.color.x) + i32(q.color.y) * 2048 + offset.x + offset.y * i32(q.color.z);
            let texel = textureLoad(sprites,vec2i(idx%2048,idx/2048),0);
            // A picture in a rounded rectangle: shape.y is its radius.
            if q.shape.y > 0.0 {
                let edge = coverage(min(p, q.rect.zw - p - 1.0), q.shape.y);
                return vec4f(texel.rgb, texel.a * edge);
            }
            return texel;
        }
        let source = q.color.xy + floor((p + 0.5) * q.color.zw / q.rect.zw);
        return textureLoad(art, vec2i(source), 0);
    }
    var alpha = 1.0;
    if q.shape.z >= 0.0 {
        alpha = textureLoad(atlas, vec2i(p + q.shape.zw), 0).r;
    } else if q.shape.w >= 0.0 {
        // No mask, but a reach: a shadow. shape.y is its deviation.
        alpha = shadow(p, q.rect.zw, q.shape.x, q.shape.y, q.shape.w);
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
