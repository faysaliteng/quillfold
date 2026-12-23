// Draws a 3D model with WebGL, which the window brings along. Nothing here comes from the file but numbers and pictures.

const VERTEX = `#version 300 es
precision highp float;
layout(location=0) in vec3 place; layout(location=1) in vec3 normal; layout(location=2) in vec4 tint; layout(location=3) in vec2 on;
uniform mat4 toEye; uniform vec4 lens; uniform vec2 deep; uniform mat3 turn; uniform bool own; uniform vec4 color; uniform float dot;
out vec3 seen; out vec3 up; out vec4 paint; out vec2 spot;
void main() {
  vec4 p = toEye * vec4(place, 1.0);
  seen = p.xyz; up = turn * normal; spot = on;
  paint = own ? vec4(tint.rgb, color.a) : color;
  // lens: across, upwards, 1 with perspective. deep: how depth is kept.
  gl_Position = vec4(p.x * lens.x, p.y * lens.y, p.z * deep.x + deep.y, lens.z > 0.5 ? -p.z : 1.0);
  gl_PointSize = dot;
}`;
const FRAGMENT = `#version 300 es
precision highp float;
in vec3 seen; in vec3 up; in vec4 paint; in vec2 spot;
uniform vec3 glow; uniform vec4 shine; uniform vec4 lens; uniform bool lit; uniform bool papered; uniform sampler2D paper; uniform float dark;
out vec4 done;
void main() {
  vec4 c = paint;
  if (papered) { vec4 t = texture(paper, spot); if (t.a < 0.02) discard; c *= t; }
  vec3 out3 = c.rgb;
  if (lit) {
    // Without a direction of its own, a face is flat.
    vec3 n = dot(up, up) < 0.01 ? cross(dFdx(seen), dFdy(seen)) : up;
    vec3 to = lens.z > 0.5 ? normalize(-seen) : vec3(0.0, 0.0, 1.0);
    float d = abs(dot(normalize(n), to));
    out3 = c.rgb * (0.3 + 0.7 * d) + glow;
    if (shine.a > 0.0) out3 += shine.rgb * pow(d, shine.a * 128.0) * 0.6;
  } else out3 += glow;
  done = vec4(min(out3, 1.0) * dark, c.a);
}`;

const dot3 = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const plus = (a, b, k = 1) => [a[0] + b[0] * k, a[1] + b[1] * k, a[2] + b[2] * k];
const unit = (a) => { const l = Math.hypot(...a); return l > 0 ? a.map((v) => v / l) : null; };
const at = (m, p) => [0, 1, 2].map((r) => m[r] * p[0] + m[4 + r] * p[1] + m[8 + r] * p[2] + m[12 + r]);
const RAD = Math.PI / 180;

/** Takes apart what the engine has packed. */
export function unpack(bytes) {
  const all = new Uint8Array(bytes);
  // The numbers must lie at whole places in memory.
  const u8 = all.byteOffset % 4 ? all.slice() : all;
  const size = new DataView(u8.buffer, u8.byteOffset).getUint32(0, true);
  const m = JSON.parse(new TextDecoder().decode(u8.subarray(4, 4 + size)));
  let next = Math.ceil((4 + size) / 4) * 4;
  const take = (Kind, n) => { const v = new Kind(u8.buffer, u8.byteOffset + next, n); next += v.byteLength; return v; };
  m.pos = take(Float32Array, m.corners * 3);
  m.normal = take(Int8Array, m.corners * 4);
  m.tint = take(Uint8Array, m.corners * 4);
  m.spots = m.on ? take(Float32Array, m.corners * 2) : null;
  m.index = take(Uint32Array, m.indexes);
  m.papers = m.pictures.map(([mime, n]) => (mime ? new Blob([take(Uint8Array, n)], { type: mime }) : null));
  return m;
}

/** The middle and the size of all that is there. */
function ball(m) {
  const boxes = m.shapes.map(([, first, count]) => {
    const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
    for (let i = first; i < first + count; i++) for (let k = 0; k < 3; k++) {
      const v = m.pos[m.index[i] * 3 + k];
      if (v < lo[k]) lo[k] = v;
      if (v > hi[k]) hi[k] = v;
    }
    return [lo, hi];
  });
  const lo = [Infinity, Infinity, Infinity], hi = [-Infinity, -Infinity, -Infinity];
  /** Of each place: the middle, and three ways from there to its sides. */
  m.boxes = m.places.map(([shape, , to]) => {
    const [a, b] = boxes[shape];
    for (let i = 0; i < 8; i++) {
      const p = at(to, [i & 1 ? a[0] : b[0], i & 2 ? a[1] : b[1], i & 4 ? a[2] : b[2]]);
      for (let k = 0; k < 3; k++) { lo[k] = Math.min(lo[k], p[k]); hi[k] = Math.max(hi[k], p[k]); }
    }
    return [at(to, a.map((v, k) => (v + b[k]) / 2)), [0, 4, 8].map((c, k) => [to[c], to[c + 1], to[c + 2]].map((v) => (v * (b[k] - a[k])) / 2))];
  });
  const middle = lo.map((v, k) => (v + hi[k]) / 2);
  return { middle, size: Math.max(Math.hypot(...lo.map((v, k) => (hi[k] - v) / 2)), 1e-9) };
}

function program(gl) {
  const p = gl.createProgram();
  for (const [kind, text] of [[gl.VERTEX_SHADER, VERTEX], [gl.FRAGMENT_SHADER, FRAGMENT]]) {
    const s = gl.createShader(kind);
    gl.shaderSource(s, text);
    gl.compileShader(s);
    gl.attachShader(p, s);
  }
  gl.linkProgram(p);
  if (!gl.getProgramParameter(p, gl.LINK_STATUS)) throw new Error('This computer cannot draw 3D models in this window. The picture stays on the page.');
  return p;
}

/**
 * A model on a canvas. `wide` is the width of its area on the page, in points.
 * Null if this window cannot draw in three dimensions.
 */
export async function makeScene(canvas, m, wide) {
  const gl = canvas.getContext('webgl2', { antialias: true, preserveDrawingBuffer: true });
  if (!gl) return null;
  const prog = program(gl);
  const u = Object.fromEntries(['toEye', 'lens', 'deep', 'turn', 'own', 'color', 'dot', 'glow', 'shine', 'lit', 'papered', 'paper', 'dark'].map((n) => [n, gl.getUniformLocation(prog, n)]));
  const box = ball(m);
  const fill = (kind, data) => { const b = gl.createBuffer(); gl.bindBuffer(kind, b); gl.bufferData(kind, data, gl.STATIC_DRAW); return b; };
  gl.bindVertexArray(gl.createVertexArray());
  [[m.pos, 3, gl.FLOAT, false], [m.normal, 4, gl.BYTE, true], [m.tint, 4, gl.UNSIGNED_BYTE, true], [m.spots, 2, gl.FLOAT, false]].forEach(([data, n, kind, norm], i) => {
    if (!data) return;
    fill(gl.ARRAY_BUFFER, data);
    gl.enableVertexAttribArray(i);
    gl.vertexAttribPointer(i, i === 1 ? 3 : n, kind, norm, i === 1 ? 4 : 0, 0);
  });
  const faces = fill(gl.ELEMENT_ARRAY_BUFFER, m.index);
  let edges = null;
  const papers = await Promise.all(m.papers.map(async (blob) => {
    if (!blob) return null;
    const url = URL.createObjectURL(blob);
    try {
      const img = new Image();
      img.src = url;
      await img.decode();
      const t = gl.createTexture();
      gl.bindTexture(gl.TEXTURE_2D, t);
      gl.pixelStorei(gl.UNPACK_FLIP_Y_WEBGL, true);
      const k = Math.min(1, gl.getParameter(gl.MAX_TEXTURE_SIZE) / Math.max(img.naturalWidth, img.naturalHeight));
      let from = img;
      if (k < 1) {
        from = document.createElement('canvas');
        from.width = Math.floor(img.naturalWidth * k);
        from.height = Math.floor(img.naturalHeight * k);
        from.getContext('2d').drawImage(img, 0, 0, from.width, from.height);
      }
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, from);
      gl.generateMipmap(gl.TEXTURE_2D);
      gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR_MIPMAP_LINEAR);
      return t;
    } catch { return null; } finally { URL.revokeObjectURL(url); }
  }));

  /** The eye: to the right, up, ahead, where it is, how far the middle is, and what it sees. */
  let eye;
  let view = null;
  let mode = 'solid';
  let hidden = new Set();
  let faint = new Map();
  let asked = 0;

  function look(v) {
    view = v;
    const c = v?.from;
    const ahead = c && unit(c.slice(3, 6));
    const right = ahead && unit(cross(ahead, c.slice(0, 3)));
    const angle = v?.angle ?? (v?.span ? null : 30);
    const fit = v?.fit ?? 'min';
    if (right) {
      const pos = c.slice(6, 9);
      const orbit = v.orbit ?? Math.max(dot3(plus(box.middle, pos, -1), ahead), box.size * 0.05);
      eye = { x: right, y: cross(right, ahead), z: ahead, pos, orbit, angle, span: v.span, fit };
    } else {
      // From the front, a little from the right and from above.
      const z = unit([-0.5, 0.75, -0.45]);
      const x = unit(cross(z, [0, 0, 1]));
      const orbit = (box.size * 1.05) / Math.sin(15 * RAD);
      eye = { x, y: cross(x, z), z, pos: plus(box.middle, z, -orbit), orbit, angle: 30, span: null, fit: 'min' };
    }
    if (eye.span && fit === 'points') Object.assign(eye, { span: eye.span * wide, fit: 'w' });
    mode = v?.mode ?? 'solid';
    hidden = new Set(v?.hidden);
    faint = new Map(v?.faint);
    draw();
  }
  /** The length in points of the screen of the side that counts for what is seen. */
  const side = (w, h) => (eye.fit === 'w' ? w : eye.fit === 'h' ? h : eye.fit === 'max' ? Math.max(w, h) : Math.min(w, h));
  /** What one point of the screen is in the model, at the distance of the middle. */
  const step = () => { const r = canvas.getBoundingClientRect(); return (eye.span ?? 2 * Math.tan((eye.angle * RAD) / 2) * eye.orbit) / side(r.width, r.height); };

  function wires() {
    const out = new Uint32Array(m.shapes.reduce((n, [k, , c]) => n + (k ? 0 : c * 2), 0));
    let n = 0;
    m.lines = m.shapes.map(([kind, first, count]) => {
      const from = n;
      if (!kind) for (let i = first; i < first + count; i += 3) {
        const [a, b, c] = [m.index[i], m.index[i + 1], m.index[i + 2]];
        out.set([a, b, b, c, c, a], n);
        n += 6;
      }
      return [from, n - from];
    });
    edges = fill(gl.ELEMENT_ARRAY_BUFFER, out);
  }
  function paint() {
    asked = 0;
    if (gl.isContextLost()) return;
    const r = canvas.getBoundingClientRect();
    const [w, h] = [r.width, r.height].map((v) => Math.max(1, Math.min(4096, Math.round(v * devicePixelRatio))));
    if (canvas.width !== w || canvas.height !== h) { canvas.width = w; canvas.height = h; }
    gl.viewport(0, 0, w, h);
    const [red, green, blue] = view?.back ?? [1, 1, 1];
    gl.clearColor(red, green, blue, 1);
    gl.depthMask(true);
    gl.clear(gl.COLOR_BUFFER_BIT | gl.DEPTH_BUFFER_BIT);
    gl.useProgram(prog);
    gl.enable(gl.DEPTH_TEST);
    const s = side(w, h);
    const { x, y, z, pos, angle, span } = eye;
    const f = span ? 2 / span : 1 / Math.tan((angle * RAD) / 2);
    const middle = dot3(plus(box.middle, pos, -1), z);
    const reach = box.size * 1.01;
    const far = Math.max(middle + reach, reach * 1e-3);
    const near = span ? middle - reach : Math.max(middle - reach, far * 1e-3);
    gl.uniform4f(u.lens, (f * s) / w, (f * s) / h, span ? 0 : 1, 0);
    if (span) gl.uniform2f(u.deep, -2 / (far - near), -(far + near) / (far - near)); else gl.uniform2f(u.deep, -(far + near) / (far - near), (-2 * far * near) / (far - near));
    gl.uniform1f(u.dot, 4 * devicePixelRatio);
    gl.uniform1i(u.paper, 0);

    const one = (i, wire) => {
      const [shape, l, to] = m.places[i];
      const [kind, first, count] = m.shapes[shape];
      const k = m.looks[l];
      const cols = [0, 4, 8].map((c) => [to[c], to[c + 1], to[c + 2]]);
      const turned = cols.map((c) => [dot3(c, x), dot3(c, y), -dot3(c, z)]);
      const off = plus([to[12], to[13], to[14]], pos, -1);
      gl.uniformMatrix4fv(u.toEye, false, [...turned[0], 0, ...turned[1], 0, ...turned[2], 0, dot3(off, x), dot3(off, y), -dot3(off, z), 1]);
      // Directions turn with the sides of a face, not with its corners.
      const n = [cross(turned[1], turned[2]), cross(turned[2], turned[0]), cross(turned[0], turned[1])];
      const long = Math.max(...n.map((c) => Math.hypot(...c)), 1e-30);
      gl.uniformMatrix3fv(u.turn, false, n.flatMap((c) => c.map((v) => v / long)));
      const alpha = Math.min(1, Math.max(0, k.color[3])) * (faint.get(i) ?? 1);
      gl.uniform1i(u.own, k.own && wire !== 2 ? 1 : 0);
      gl.uniform4f(u.color, ...(wire === 2 ? [0.08, 0.09, 0.1, 1] : [...k.color.slice(0, 3), wire ? 1 : alpha]));
      gl.uniform3f(u.glow, ...(wire === 2 ? [0, 0, 0] : k.glow));
      gl.uniform4f(u.shine, ...k.shine, k.gloss);
      gl.uniform1i(u.lit, k.lit && !wire ? 1 : 0);
      gl.uniform1f(u.dark, wire === 1 ? 0.6 : 1);
      const paper = k.picture == null || wire ? null : papers[k.picture];
      gl.uniform1i(u.papered, paper ? 1 : 0);
      if (paper) gl.bindTexture(gl.TEXTURE_2D, paper);
      if (wire && !kind) gl.drawElements(gl.LINES, m.lines[shape][1], gl.UNSIGNED_INT, m.lines[shape][0] * 4);
      else gl.drawElements([gl.TRIANGLES, gl.LINES, gl.POINTS][kind], count, gl.UNSIGNED_INT, first * 4);
    };
    const shown = m.places.map((_, i) => i).filter((i) => !hidden.has(i));
    const isFace = (i) => m.shapes[m.places[i][0]][0] === 0;
    const glass = (i) => mode !== 'wire' && isFace(i) && m.looks[m.places[i][1]].color[3] * (faint.get(i) ?? 1) < 0.999;
    if (mode !== 'solid' && !edges) wires();
    gl.disable(gl.BLEND);
    if (mode !== 'wire') {
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, faces);
      gl.enable(gl.POLYGON_OFFSET_FILL);
      gl.polygonOffset(1, 1);
      for (const i of shown) if (isFace(i) && !glass(i)) one(i, 0);
      gl.disable(gl.POLYGON_OFFSET_FILL);
    }
    gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, faces);
    for (const i of shown) if (!isFace(i)) one(i, 0);
    if (mode !== 'solid') {
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, edges);
      for (const i of shown) if (isFace(i)) one(i, mode === 'wire' ? 1 : 2);
      gl.bindBuffer(gl.ELEMENT_ARRAY_BUFFER, faces);
    }
    const clear = shown.filter(glass);
    if (clear.length) {
      // What can be seen through comes last, the farthest first: at first the insides that look this way, then the outsides.
      const depth = clear.map((i) => {
        const [c, ways] = m.boxes[i];
        const [d, r] = [dot3(plus(c, pos, -1), z), ways.reduce((n, v) => n + Math.abs(dot3(v, z)), 0)];
        return [i, d + r, d - r];
      });
      gl.enable(gl.BLEND);
      gl.blendFunc(gl.SRC_ALPHA, gl.ONE_MINUS_SRC_ALPHA);
      gl.depthMask(false);
      gl.enable(gl.CULL_FACE);
      for (const [cut, k] of [[gl.FRONT, 1], [gl.BACK, 2]]) {
        gl.cullFace(cut);
        depth.sort((a, b) => b[k] - a[k]).forEach(([i]) => one(i, 0));
      }
      gl.disable(gl.CULL_FACE);
      gl.depthMask(true);
    }
  }
  const draw = () => { asked ||= requestAnimationFrame(paint); };
  const spin = (a, b, t) => plus(a.map((v) => v * Math.cos(t)), b, Math.sin(t));

  return {
    draw, look,
    get mode() { return mode; },
    set mode(v) { mode = v; draw(); },
    /** Turns around the middle, in points of the screen. */
    turn(dx, dy) {
      const c = plus(eye.pos, eye.z, eye.orbit);
      const [a, b] = [-dx * 0.008, dy * 0.008];
      const { x, y, z } = eye;
      const x2 = spin(x, z, -a), z2 = spin(z, x, a);
      const y2 = spin(y, z2, b), z3 = spin(z2, y, -b);
      Object.assign(eye, { x: unit(x2), y: unit(y2), z: unit(z3) });
      eye.pos = plus(c, eye.z, -eye.orbit);
      draw();
    },
    move(dx, dy) {
      const k = step();
      eye.pos = plus(plus(eye.pos, eye.x, -dx * k), eye.y, dy * k);
      draw();
    },
    /** Below 1 comes nearer. */
    zoom(k) {
      if (eye.span) { eye.span = Math.min(Math.max(eye.span * k, box.size * 1e-4), box.size * 1e3); return draw(); }
      const c = plus(eye.pos, eye.z, eye.orbit);
      eye.orbit = Math.min(Math.max(eye.orbit * k, box.size * 1e-3), box.size * 1e3);
      eye.pos = plus(c, eye.z, -eye.orbit);
      draw();
    },
    close() {
      cancelAnimationFrame(asked);
      gl.getExtension('WEBGL_lose_context')?.loseContext();
    },
  };
}
