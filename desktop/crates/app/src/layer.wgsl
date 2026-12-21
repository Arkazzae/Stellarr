// A group drawn into a picture of its own first, with its colours'
// alpha multiplied in, placed where the group goes. Mirrors
// Surface::place in paint/layer.rs on the CPU.

struct Quad {
    @builtin(position) position: vec4f,
    @location(0) @interpolate(flat) back: vec4f,
    @location(1) @interpolate(flat) shift: vec4f,
    @location(2) @interpolate(flat) area: vec4f,
}

@group(0) @binding(0) var layer: texture_2d<f32>;

// The UI's instances: the rectangle's slot carries the way back from the
// target to the picture, shape what to add to it and the opacity, and the
// colour slot the picture's size.
@vertex
fn vertex(@builtin(vertex_index) i: u32,
          @location(0) back: vec4f,
          @location(1) clip: vec4f,
          @location(2) shift: vec4f,
          @location(3) area: vec4f,
          @location(4) scale: vec2f) -> Quad {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    let pos = (clip.xy + corner * clip.zw) * scale + vec2f(-1, 1);
    return Quad(vec4f(pos, 0, 1), back, shift, area);
}

fn texel(at: vec2i, size: vec2i) -> vec4f {
    if any(at < vec2i(0)) || any(at >= size) { return vec4f(0.0); }
    return textureLoad(layer, at, 0);
}

@fragment
fn fragment(q: Quad) -> @location(0) vec4f {
    let p = q.position.xy;
    let at = vec2f(dot(q.back.xy, p), dot(q.back.zw, p)) + q.shift.xy - 0.5;
    let first = floor(at);
    let f = at - first;
    let i = vec2i(first);
    let size = vec2i(q.area.xy);
    let top = mix(texel(i, size), texel(i + vec2i(1, 0), size), f.x);
    let low = mix(texel(i + vec2i(0, 1), size), texel(i + vec2i(1, 1), size), f.x);
    return mix(top, low, f.y) * q.shift.z;
}
