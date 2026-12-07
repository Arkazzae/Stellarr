// The hero's night sky, drawn by one fragment shader: an indigo nebula, two
// layers of twinkling stars, a shooting star now and then, and a banded
// planet rising behind the app screenshot with its atmosphere lit from above.
// The planet is placed from the screenshot's position, so it always sits
// behind the app. Without WebGL the CSS gradient under the canvas stays.

const VERTEX = `
attribute vec2 aPosition;
void main() {
  gl_Position = vec4(aPosition, 0.0, 1.0);
}
`;

const FRAGMENT = `
precision highp float;

uniform vec2 uResolution;
uniform float uTime;
uniform vec3 uPlanet;
uniform vec2 uShift;
uniform float uScale;

float hash(vec2 p) {
  p = fract(p * vec2(123.34, 456.21));
  p += dot(p, p + 45.32);
  return fract(p.x * p.y);
}

float noise(vec2 p) {
  vec2 i = floor(p);
  vec2 f = fract(p);
  vec2 u = f * f * (3.0 - 2.0 * f);
  return mix(mix(hash(i), hash(i + vec2(1.0, 0.0)), u.x), mix(hash(i + vec2(0.0, 1.0)), hash(i + vec2(1.0, 1.0)), u.x), u.y);
}

float fbm(vec2 p) {
  float value = 0.0;
  float amplitude = 0.5;
  mat2 turn = mat2(1.6, 1.2, -1.2, 1.6);
  for (int i = 0; i < 5; i++) {
    value += amplitude * noise(p);
    p = turn * p;
    amplitude *= 0.5;
  }
  return value;
}

vec3 starLayer(vec2 px, float cell, float density, float t) {
  vec2 grid = px / cell;
  vec2 id = floor(grid);
  float pick = hash(id);
  if (pick > density) return vec3(0.0);
  vec2 spot = vec2(hash(id + 1.3), hash(id + 7.1)) * 0.8 + 0.1;
  vec2 offset = (fract(grid) - spot) * cell;
  float dist = length(offset);
  float size = mix(0.5, 1.5, hash(id + 3.7)) * uScale;
  float twinkle = 0.55 + 0.45 * sin(t * mix(0.5, 2.0, hash(id + 5.0)) + pick * 40.0);
  float glow = smoothstep(size + uScale, 0.0, dist);
  // The brightest few get a soft four-point flare.
  if (hash(id + 11.0) > 0.86) {
    float arms = max(smoothstep(0.9 * uScale, 0.0, abs(offset.x)) * smoothstep(7.0 * uScale, 0.0, abs(offset.y)),
                     smoothstep(0.9 * uScale, 0.0, abs(offset.y)) * smoothstep(7.0 * uScale, 0.0, abs(offset.x)));
    glow += arms * 0.6;
  }
  vec3 tint = mix(vec3(0.95, 0.96, 1.0), vec3(0.78, 0.75, 1.0), hash(id + 9.0));
  return tint * glow * twinkle;
}

void main() {
  vec2 px = gl_FragCoord.xy;
  float t = uTime;
  float height = px.y / uResolution.y;

  // Base: deep indigo at the top, graphite lower down.
  vec3 color = mix(vec3(0.06, 0.06, 0.09), vec3(0.15, 0.12, 0.33), smoothstep(0.25, 1.0, height));

  // Nebula: warped noise drifting slowly, strongest high up and to the right.
  vec2 q = (px + uShift * 0.35) / (uResolution.y * 0.5) + vec2(t * 0.006, 0.0);
  vec2 warp = vec2(fbm(q + vec2(0.0, t * 0.012)), fbm(q + vec2(5.2, 1.3)));
  float cloud = fbm(q + 2.4 * warp);
  float reach = smoothstep(0.2, 1.0, height) * (0.55 + 0.45 * smoothstep(0.0, 1.0, px.x / uResolution.x));
  vec3 nebula = mix(vec3(0.22, 0.16, 0.55), vec3(0.58, 0.46, 0.98), cloud);
  nebula = mix(nebula, vec3(0.18, 0.42, 0.62), smoothstep(0.55, 0.85, warp.x) * 0.45);
  color += nebula * pow(cloud, 2.3) * 0.7 * reach;

  // Stars, the nearer layer drifting more with the pointer.
  color += starLayer(px + uShift * 0.25, 26.0 * uScale, 0.11, t);
  color += starLayer(px + uShift * 0.6 + 13.0, 47.0 * uScale, 0.14, t) * 1.15;

  // A shooting star every nine seconds, high in the sky.
  float period = 9.0;
  float cycle = floor(t / period);
  float age = t - cycle * period;
  if (age < 1.1) {
    vec2 start = vec2(0.45 + 0.5 * hash(vec2(cycle, 1.0)), 0.72 + 0.25 * hash(vec2(cycle, 2.0))) * uResolution;
    vec2 direction = normalize(vec2(-1.0, -0.42));
    vec2 head = start + direction * 620.0 * uScale * age;
    vec2 rel = px - head;
    float behind = dot(rel, -direction);
    float side = abs(dot(rel, vec2(-direction.y, direction.x)));
    float tail = 170.0 * uScale;
    if (behind > -2.0 * uScale && behind < tail) {
      float fade = sin(age / 1.1 * 3.14159);
      color += vec3(0.95, 0.95, 1.0) * (1.0 - max(behind, 0.0) / tail) * smoothstep(1.4 * uScale, 0.0, side) * fade;
    }
  }

  // The planet: a sphere lit from above and behind, with bands and a rim of atmosphere.
  vec2 d = (px + uShift * 0.12 - uPlanet.xy) / uPlanet.z;
  float r = length(d);
  vec3 sun = normalize(vec3(-0.3, 0.8, 0.5));
  if (r < 1.0) {
    float z = sqrt(1.0 - r * r);
    vec3 normal = vec3(d, z);
    float diffuse = clamp(dot(normal, sun), 0.0, 1.0);
    float latitude = normal.y;
    float longitude = atan(normal.x, normal.z);
    float bands = fbm(vec2(longitude * 1.4 + t * 0.012, latitude * 7.0));
    bands += 0.35 * sin(latitude * 30.0 + fbm(vec2(longitude * 3.0, latitude * 5.0)) * 4.0);
    vec3 surface = mix(vec3(0.17, 0.13, 0.42), vec3(0.45, 0.38, 0.85), clamp(bands, 0.0, 1.0));
    surface = mix(surface, vec3(0.72, 0.66, 0.98), smoothstep(0.7, 1.0, bands) * 0.35);
    vec3 lit = surface * (0.08 + 1.15 * diffuse);
    float rim = pow(1.0 - z, 3.0);
    lit += vec3(0.62, 0.56, 1.0) * rim * (0.25 + diffuse) * 0.9;
    float inside = smoothstep(1.0, 1.0 - 1.5 * uScale / uPlanet.z, r);
    color = mix(color, lit, inside);
  }
  float outside = max(r - 1.0, 0.0) * uPlanet.z;
  if (r >= 1.0 - 2.0 / uPlanet.z) {
    float facing = clamp(dot(normalize(d), normalize(sun.xy)) * 0.5 + 0.5, 0.0, 1.0);
    color += vec3(0.56, 0.5, 1.0) * exp(-outside / (24.0 * uScale)) * (0.25 + 0.75 * facing) * 0.85;
    color += vec3(0.38, 0.32, 0.9) * exp(-outside / (140.0 * uScale)) * 0.16 * facing;
  }

  gl_FragColor = vec4(color, 1.0);
}
`;

const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)');

function compile(gl, type, source) {
  const shader = gl.createShader(type);
  gl.shaderSource(shader, source);
  gl.compileShader(shader);
  if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
    console.warn('Sky shader:', gl.getShaderInfoLog(shader));
    return null;
  }
  return shader;
}

export class ShaderSky {
  constructor(section) {
    this.section = section;
    this.sky = section.querySelector('.sky');
    this.canvas = section.querySelector('.sky__gl');
    this.shot = section.querySelector('.hero__shot');
    this.floaters = [...section.querySelectorAll('.floater')];
    this.pointer = { x: 0, y: 0 };
    this.eased = { x: 0, y: 0 };
    this.visible = true;
    this.running = false;
    this.last = 0;
    this.started = performance.now();
    this.frame = this.frame.bind(this);

    const gl = this.canvas.getContext('webgl', { alpha: false, antialias: false, powerPreference: 'low-power' });
    if (!gl || !this.setup(gl)) {
      this.canvas.remove();
      return;
    }

    window.addEventListener(
      'pointermove',
      (event) => {
        if (event.pointerType && event.pointerType !== 'mouse') return;
        this.pointer.x = (event.clientX / window.innerWidth) * 2 - 1;
        this.pointer.y = (event.clientY / window.innerHeight) * 2 - 1;
      },
      { passive: true },
    );
    new IntersectionObserver(([entry]) => {
      this.visible = entry.isIntersecting;
      this.update();
    }).observe(section);
    new ResizeObserver(() => this.reset()).observe(this.sky);
    this.shot?.addEventListener('load', () => this.reset());
    document.addEventListener('visibilitychange', () => this.update());
    reducedMotion.addEventListener('change', () => this.update());
    this.reset();
  }

  setup(gl) {
    const vertex = compile(gl, gl.VERTEX_SHADER, VERTEX);
    const fragment = compile(gl, gl.FRAGMENT_SHADER, FRAGMENT);
    if (!vertex || !fragment) return false;
    const program = gl.createProgram();
    gl.attachShader(program, vertex);
    gl.attachShader(program, fragment);
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) return false;
    gl.useProgram(program);
    // One triangle covering the whole canvas.
    gl.bindBuffer(gl.ARRAY_BUFFER, gl.createBuffer());
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 3, -1, -1, 3]), gl.STATIC_DRAW);
    const position = gl.getAttribLocation(program, 'aPosition');
    gl.enableVertexAttribArray(position);
    gl.vertexAttribPointer(position, 2, gl.FLOAT, false, 0, 0);
    this.gl = gl;
    this.uniforms = Object.fromEntries(
      ['uResolution', 'uTime', 'uPlanet', 'uShift', 'uScale'].map((name) => [name, gl.getUniformLocation(program, name)]),
    );
    return true;
  }

  get moving() {
    return this.visible && !document.hidden && !reducedMotion.matches;
  }

  reset() {
    if (!this.gl) return;
    const sky = this.sky.getBoundingClientRect();
    // The nebula is soft, so the sky renders below device resolution.
    this.scale = Math.min(window.devicePixelRatio || 1, 2) * 0.6;
    this.canvas.width = Math.max(1, Math.round(sky.width * this.scale));
    this.canvas.height = Math.max(1, Math.round(sky.height * this.scale));
    this.gl.viewport(0, 0, this.canvas.width, this.canvas.height);

    // The planet's top shows a little above the screenshot, centred on it.
    const shot = this.shot?.getBoundingClientRect();
    let x = sky.width * 0.5;
    let top = sky.height * 0.45;
    let radius = Math.max(sky.width * 0.8, 480);
    if (shot && shot.width) {
      x = shot.left - sky.left + shot.width * 0.5;
      radius = Math.max(shot.width * 0.95, 460);
      top = shot.top - sky.top - Math.min(Math.max(sky.width * 0.06, 44), 96);
    }
    const centreFromTop = top + radius;
    this.planet = [x * this.scale, (sky.height - centreFromTop) * this.scale, radius * this.scale];
    this.draw(this.elapsed());
    this.update();
  }

  elapsed() {
    return reducedMotion.matches ? 40 : (performance.now() - this.started) / 1000 + 40;
  }

  update() {
    if (!this.gl) return;
    if (this.moving && !this.running) {
      this.running = true;
      requestAnimationFrame(this.frame);
    } else if (!this.moving && this.running) {
      this.running = false;
      this.floaters.forEach((floater) => (floater.style.translate = ''));
    }
  }

  draw(time) {
    const { gl, uniforms } = this;
    gl.uniform2f(uniforms.uResolution, this.canvas.width, this.canvas.height);
    gl.uniform1f(uniforms.uTime, time);
    gl.uniform3f(uniforms.uPlanet, ...this.planet);
    gl.uniform2f(uniforms.uShift, this.eased.x * -40 * this.scale, this.eased.y * 28 * this.scale);
    gl.uniform1f(uniforms.uScale, this.scale);
    gl.drawArrays(gl.TRIANGLES, 0, 3);
  }

  frame(now) {
    if (!this.running) return;
    requestAnimationFrame(this.frame);
    const { eased, pointer } = this;
    eased.x += (pointer.x - eased.x) * 0.06;
    eased.y += (pointer.y - eased.y) * 0.06;
    for (const floater of this.floaters) {
      const depth = Number(floater.dataset.depth) || 0;
      floater.style.translate = `${(eased.x * -22 * depth).toFixed(2)}px ${(eased.y * -16 * depth).toFixed(2)}px`;
    }
    // The sky changes slowly, so thirty frames a second are enough.
    if (now - this.last < 32) return;
    this.last = now;
    this.draw(this.elapsed());
  }
}
