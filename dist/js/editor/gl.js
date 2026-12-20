/* editor/gl.js — WebGL2 编辑预览：几何 pass + 低频 pass + 调色 pass */

import { curveToLut } from './params.js';

const VERT = `#version 300 es
in vec2 a_pos;
out vec2 v_uv;
void main() {
  v_uv = vec2(a_pos.x * 0.5 + 0.5, 0.5 - a_pos.y * 0.5);
  gl_Position = vec4(a_pos, 0.0, 1.0);
}`;

const GEOM_FRAG = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 outColor;
uniform sampler2D u_src;
uniform int u_rot;
uniform float u_flipH;
uniform float u_flipV;
uniform float u_angle;
uniform vec2 u_persp;
uniform vec4 u_crop;
uniform float u_aspect;

vec2 undoRot(vec2 uv) {
  if (u_rot == 1) return vec2(uv.y, 1.0 - uv.x);
  if (u_rot == 2) return vec2(1.0 - uv.x, 1.0 - uv.y);
  if (u_rot == 3) return vec2(1.0 - uv.y, uv.x);
  return uv;
}

void main() {
  vec2 uv = u_crop.xy + v_uv * u_crop.zw;

  float sx = 1.0 + u_persp.y * (2.0 * uv.y - 1.0);
  float sy = 1.0 + u_persp.x * (2.0 * uv.x - 1.0);
  uv = vec2(0.5 + (uv.x - 0.5) / max(0.25, sx), 0.5 + (uv.y - 0.5) / max(0.25, sy));

  if (abs(u_angle) > 0.001) {
    float a = radians(-u_angle);
    vec2 c = uv - 0.5;
    c.x *= u_aspect;
    vec2 r = vec2(c.x * cos(a) - c.y * sin(a), c.x * sin(a) + c.y * cos(a));
    r.x /= u_aspect;
    uv = r + 0.5;
  }

  uv = undoRot(uv);
  if (u_flipH > 0.5) uv.x = 1.0 - uv.x;
  if (u_flipV > 0.5) uv.y = 1.0 - uv.y;

  if (uv.x < 0.0 || uv.x > 1.0 || uv.y < 0.0 || uv.y > 1.0) {
    outColor = vec4(0.0, 0.0, 0.0, 1.0);
    return;
  }
  outColor = vec4(texture(u_src, uv).rgb, 1.0);
}`;

const SMALL_FRAG = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 outColor;
uniform sampler2D u_src;
void main() {
  vec3 c = texture(u_src, v_uv).rgb;
  float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
  outColor = vec4(l, min(min(c.r, c.g), c.b), smoothstep(0.72, 1.0, l), 1.0);
}`;

const BLUR_FRAG = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 outColor;
uniform sampler2D u_src;
uniform vec2 u_texel;
void main() {
  float w[5] = float[5](0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
  vec4 sum = texture(u_src, v_uv) * w[0];
  for (int i = 1; i < 5; i++) {
    vec2 o = u_texel * float(i) * 2.0;
    sum += texture(u_src, v_uv + vec2(o.x, 0.0)) * w[i];
    sum += texture(u_src, v_uv - vec2(o.x, 0.0)) * w[i];
    sum += texture(u_src, v_uv + vec2(0.0, o.y)) * w[i];
    sum += texture(u_src, v_uv - vec2(0.0, o.y)) * w[i];
  }
  outColor = sum;
}`;

const GRADE_FRAG = `#version 300 es
precision highp float;
in vec2 v_uv;
out vec4 outColor;

uniform sampler2D u_src;
uniform sampler2D u_small;
uniform sampler2D u_blur;
uniform sampler2D u_curves;

uniform float u_exposure;
uniform float u_contrast;
uniform float u_highlights;
uniform float u_shadows;
uniform float u_whites;
uniform float u_blacks;
uniform float u_brightness;
uniform float u_saturation;
uniform float u_vibrance;
uniform float u_temperature;
uniform float u_tint;
uniform float u_hue;
uniform vec3 u_shadowBal;
uniform vec3 u_midBal;
uniform vec3 u_highBal;
uniform vec3 u_hsl[8];
uniform float u_clarity;
uniform float u_sharpen;
uniform float u_dehaze;
uniform float u_grain;
uniform float u_vignette;
uniform float u_halation;
uniform float u_seed;

float hue2rgb(float p, float q, float t) {
  if (t < 0.0) t += 1.0;
  if (t > 1.0) t -= 1.0;
  if (t < 1.0 / 6.0) return p + (q - p) * 6.0 * t;
  if (t < 0.5) return q;
  if (t < 2.0 / 3.0) return p + (q - p) * (2.0 / 3.0 - t) * 6.0;
  return p;
}

vec3 rgb2hsl(vec3 c) {
  float mx = max(max(c.r, c.g), c.b);
  float mn = min(min(c.r, c.g), c.b);
  float l = (mx + mn) * 0.5;
  if (mx - mn < 1e-5) return vec3(0.0, 0.0, l);
  float d = mx - mn;
  float s = l > 0.5 ? d / max(1e-5, 2.0 - mx - mn) : d / max(1e-5, mx + mn);
  float h;
  if (mx == c.r) h = (c.g - c.b) / d + (c.g < c.b ? 6.0 : 0.0);
  else if (mx == c.g) h = (c.b - c.r) / d + 2.0;
  else h = (c.r - c.g) / d + 4.0;
  return vec3(h / 6.0, s, l);
}

vec3 hsl2rgb(vec3 hsl) {
  if (hsl.y < 1e-5) return vec3(hsl.z);
  float q = hsl.z < 0.5 ? hsl.z * (1.0 + hsl.y) : hsl.z + hsl.y - hsl.z * hsl.y;
  float p = 2.0 * hsl.z - q;
  return vec3(hue2rgb(p, q, hsl.x + 1.0 / 3.0), hue2rgb(p, q, hsl.x), hue2rgb(p, q, hsl.x - 1.0 / 3.0));
}

float hashNoise(vec2 p) {
  vec3 p3 = fract(vec3(p.xyx) * 0.1031);
  p3 += dot(p3, p3.yzx + 33.33);
  return fract((p3.x + p3.y) * p3.z);
}

float compressCh(float v) {
  return v <= 0.8 ? v : 0.8 + (v - 0.8) / (1.0 + (v - 0.8) * 4.0);
}

void main() {
  // 几何 pass 写进 FBO 后纹理上下是反的（FBO 的原点在左下），
  // 最终合成时把 u_src 的 v 翻回来，否则预览是上下颠倒的。
  vec2 srcUv = vec2(v_uv.x, 1.0 - v_uv.y);
  vec3 c = texture(u_src, srcUv).rgb;

  c *= u_exposure;

  float l = dot(c, vec3(0.2126, 0.7152, 0.0722));
  c *= 1.0 + u_highlights * 0.6 * clamp((l - 0.5) / 0.5, 0.0, 1.0);
  c *= 1.0 + u_shadows * 0.9 * clamp((0.5 - l) / 0.5, 0.0, 1.0);
  c *= 1.0 + u_whites * 0.8 * clamp((l - 0.65) / 0.35, 0.0, 1.0);
  c *= 1.0 + u_blacks * 0.8 * clamp((0.35 - l) / 0.35, 0.0, 1.0);

  c = (c - 0.5) * u_contrast + 0.5 + u_brightness;

  c.r *= 1.0 + u_temperature * 0.18;
  c.b *= 1.0 - u_temperature * 0.18;
  c.g *= 1.0 - u_tint * 0.12;
  c.r *= 1.0 + u_tint * 0.06;
  c.b *= 1.0 + u_tint * 0.06;

  if (abs(u_hue) > 0.0001) {
    vec3 hsl = rgb2hsl(clamp(c, 0.0, 1.0));
    c = hsl2rgb(vec3(fract(hsl.x + u_hue), hsl.y, hsl.z));
  }

  float lw = clamp((0.5 - l) / 0.5, 0.0, 1.0);
  float hw = clamp((l - 0.5) / 0.5, 0.0, 1.0);
  float mw = clamp(1.0 - lw - hw, 0.0, 1.0);
  c += u_shadowBal / 100.0 * 0.06 * lw;
  c += u_midBal / 100.0 * 0.06 * mw;
  c += u_highBal / 100.0 * 0.06 * hw;

  float ll = dot(c, vec3(0.2126, 0.7152, 0.0722));
  float sat = max(0.0, u_saturation + u_vibrance * (1.0 - (max(max(c.r, c.g), c.b) - min(min(c.r, c.g), c.b))));
  c = mix(vec3(ll), c, sat);

  vec3 comp = texture(u_curves, vec2(clamp(c.r, 0.0, 1.0), 0.5)).rgb;
  vec3 compG = texture(u_curves, vec2(clamp(c.g, 0.0, 1.0), 0.5)).rgb;
  vec3 compB = texture(u_curves, vec2(clamp(c.b, 0.0, 1.0), 0.5)).rgb;
  // u_curves 的通道布局：[rgb 复合, r 单通道, g 单通道, b 单通道]
  // comp*.r 才是 RGB 复合曲线的结果；之前误用了 compG.g / compB.b，
  // 导致复合曲线只作用在 R 通道上（黑白预设会出现偏红）。
  c = vec3(
    texture(u_curves, vec2(comp.r, 0.5)).g,
    texture(u_curves, vec2(compG.r, 0.5)).b,
    texture(u_curves, vec2(compB.r, 0.5)).a
  );

  vec3 hsl = rgb2hsl(clamp(c, 0.0, 1.0));
  float hueDeg = hsl.x * 360.0;
  float dh = 0.0;
  float ds = 0.0;
  float dl = 0.0;
  float centers[8] = float[8](0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 280.0, 320.0);
  for (int i = 0; i < 8; i++) {
    float diff = abs(hueDeg - centers[i]);
    if (diff > 180.0) diff = 360.0 - diff;
    float wgt = max(0.0, 1.0 - diff / 45.0);
    dh += u_hsl[i].x / 100.0 * 0.12 * wgt;
    ds += u_hsl[i].y / 100.0 * wgt;
    dl += u_hsl[i].z / 100.0 * 0.35 * wgt;
  }
  if (abs(dh) + abs(ds) + abs(dl) > 0.0001) {
    c = hsl2rgb(vec3(fract(hsl.x + dh), clamp(hsl.y * (1.0 + ds), 0.0, 1.0), clamp(hsl.z + dl, 0.0, 1.0)));
  }

  vec4 small = texture(u_small, v_uv);
  vec4 blur = texture(u_blur, v_uv);
  float lb = dot(c, vec3(0.2126, 0.7152, 0.0722));

  c += (lb - blur.r) * u_clarity * 0.9;
  c += (lb - small.r * 0.85) * u_sharpen * 0.6;

  if (abs(u_dehaze) > 0.0001) {
    float k = u_dehaze * 0.8;
    c = (c - small.g * k) / max(0.2, 1.0 - small.g * k);
  }

  c += vec3(blur.b * u_halation * 0.28, blur.b * u_halation * 0.16, blur.b * u_halation * 0.09);

  if (u_grain > 0.0001) {
    c += (hashNoise(gl_FragCoord.xy + u_seed) * 2.0 - 1.0) * u_grain * 0.06;
  }

  if (abs(u_vignette) > 0.0001) {
    vec2 d = v_uv - 0.5;
    float dist = length(d) / 0.7071;
    c *= 1.0 + u_vignette * dist * dist * 0.85;
  }

  c = vec3(compressCh(c.r), compressCh(c.g), compressCh(c.b));
  outColor = vec4(clamp(c, 0.0, 1.0), 1.0);
}`;

export class EditorGL {
  constructor(canvas) {
    this.canvas = canvas;
    const gl = canvas.getContext('webgl2', {
      alpha: false,
      antialias: false,
      preserveDrawingBuffer: true,
    });
    if (!gl) throw new Error('WebGL2 不可用');
    this.gl = gl;
    this.srcSize = [1, 1];
    this.outSize = [1, 1];
    this.seed = 0;

    this.quad = gl.createBuffer();
    gl.bindBuffer(gl.ARRAY_BUFFER, this.quad);
    gl.bufferData(gl.ARRAY_BUFFER, new Float32Array([-1, -1, 1, -1, -1, 1, 1, 1]), gl.STATIC_DRAW);

    this.programs = {
      geom: this.program(VERT, GEOM_FRAG),
      small: this.program(VERT, SMALL_FRAG),
      blur: this.program(VERT, BLUR_FRAG),
      grade: this.program(VERT, GRADE_FRAG),
    };

    this.textures = {
      src: this.texture(),
      curves: this.texture(),
    };
    this.fbos = {};
    this.writeCurves({});
  }

  program(vsSource, fsSource) {
    const gl = this.gl;
    const compile = (type, source) => {
      const shader = gl.createShader(type);
      gl.shaderSource(shader, source);
      gl.compileShader(shader);
      if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
        throw new Error(gl.getShaderInfoLog(shader) || 'shader 编译失败');
      }
      return shader;
    };
    const program = gl.createProgram();
    gl.attachShader(program, compile(gl.VERTEX_SHADER, vsSource));
    gl.attachShader(program, compile(gl.FRAGMENT_SHADER, fsSource));
    gl.linkProgram(program);
    if (!gl.getProgramParameter(program, gl.LINK_STATUS)) {
      throw new Error(gl.getProgramInfoLog(program) || 'program 链接失败');
    }
    return program;
  }

  texture() {
    const gl = this.gl;
    const tex = gl.createTexture();
    gl.bindTexture(gl.TEXTURE_2D, tex);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_S, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_WRAP_T, gl.CLAMP_TO_EDGE);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MIN_FILTER, gl.LINEAR);
    gl.texParameteri(gl.TEXTURE_2D, gl.TEXTURE_MAG_FILTER, gl.LINEAR);
    return tex;
  }

  writeCurves(curves) {
    const gl = this.gl;
    const luts = ['rgb', 'r', 'g', 'b'].map((key) => curveToLut(curves[key] || []));
    const data = new Uint8Array(256 * 4);
    for (let i = 0; i < 256; i += 1) {
      data[i * 4] = luts[0][i];
      data[i * 4 + 1] = luts[1][i];
      data[i * 4 + 2] = luts[2][i];
      data[i * 4 + 3] = luts[3][i];
    }
    gl.bindTexture(gl.TEXTURE_2D, this.textures.curves);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, 256, 1, 0, gl.RGBA, gl.UNSIGNED_BYTE, data);
  }

  setImage(image) {
    const gl = this.gl;
    gl.bindTexture(gl.TEXTURE_2D, this.textures.src);
    gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, gl.RGBA, gl.UNSIGNED_BYTE, image);
    this.srcSize = [image.width, image.height];
  }

  outputSize(params, maxSide = 2560) {
    let w = this.srcSize[0];
    let h = this.srcSize[1];
    const rot = ((params.geometry.rotate90 % 4) + 4) % 4;
    if (rot % 2 === 1) [w, h] = [h, w];
    const angle = params.geometry.angle || 0;
    if (Math.abs(angle) > 0.01) {
      const rad = (Math.abs(angle) * Math.PI) / 180;
      const nw = w * Math.cos(rad) + h * Math.sin(rad);
      const nh = w * Math.sin(rad) + h * Math.cos(rad);
      w = nw;
      h = nh;
    }
    const crop = params.geometry.crop;
    if (crop) {
      w *= crop[2];
      h *= crop[3];
    }
    const scale = Math.min(1, maxSide / Math.max(w, h));
    return {
      w: Math.max(32, Math.round(w * scale)),
      h: Math.max(32, Math.round(h * scale)),
      aspect: w / Math.max(1, h),
    };
  }

  fbo(key, w, h) {
    const gl = this.gl;
    if (!this.fbos[key]) this.fbos[key] = { fb: gl.createFramebuffer(), tex: this.texture() };
    const entry = this.fbos[key];
    if (entry.w !== w || entry.h !== h) {
      gl.bindTexture(gl.TEXTURE_2D, entry.tex);
      gl.texImage2D(gl.TEXTURE_2D, 0, gl.RGBA, w, h, 0, gl.RGBA, gl.UNSIGNED_BYTE, null);
      gl.bindFramebuffer(gl.FRAMEBUFFER, entry.fb);
      gl.framebufferTexture2D(gl.FRAMEBUFFER, gl.COLOR_ATTACHMENT0, gl.TEXTURE_2D, entry.tex, 0);
      entry.w = w;
      entry.h = h;
    }
    return entry;
  }

  draw(program, target, uniforms) {
    const gl = this.gl;
    gl.bindFramebuffer(gl.FRAMEBUFFER, target ? target.fb : null);
    gl.viewport(0, 0, target ? target.w : this.outSize[0], target ? target.h : this.outSize[1]);
    gl.useProgram(program);
    gl.bindBuffer(gl.ARRAY_BUFFER, this.quad);
    const loc = gl.getAttribLocation(program, 'a_pos');
    gl.enableVertexAttribArray(loc);
    gl.vertexAttribPointer(loc, 2, gl.FLOAT, false, 0, 0);

    for (const [name, value] of Object.entries(uniforms)) {
      const u = gl.getUniformLocation(program, name);
      if (!u) continue;
      if (value && value.tex !== undefined) {
        gl.activeTexture(gl.TEXTURE0 + value.unit);
        gl.bindTexture(gl.TEXTURE_2D, value.tex);
        gl.uniform1i(u, value.unit);
      } else if (value && typeof value === 'object' && 'int' in value) {
        gl.uniform1i(u, value.int | 0);
      } else if (value && value.f4) {
        gl.uniform4fv(u, value.f4);
      } else if (value && value.f3) {
        gl.uniform3fv(u, value.f3);
      } else if (typeof value === 'number') {
        gl.uniform1f(u, value);
      } else if (value instanceof Float32Array) {
        gl.uniform3fv(u, value);
      } else if (Array.isArray(value)) {
        if (value.length === 2) gl.uniform2fv(u, value);
        else if (value.length === 3) gl.uniform3fv(u, value);
        else if (value.length === 4) gl.uniform4fv(u, value);
      }
    }
    gl.drawArrays(gl.TRIANGLE_STRIP, 0, 4);
  }

  passFbos(out) {
    const small = this.fbo('small', Math.max(32, Math.round(out.w / 4)), Math.max(32, Math.round(out.h / 4)));
    const blurA = this.fbo('blurA', small.w, small.h);
    const blurB = this.fbo('blurB', small.w, small.h);
    return { small, blurA, blurB };
  }

  render(params, { maxSide = 2560 } = {}) {
    const gl = this.gl;
    const out = this.outputSize(params, maxSide);
    this.outSize = [out.w, out.h];
    if (this.canvas.width !== out.w || this.canvas.height !== out.h) {
      this.canvas.width = out.w;
      this.canvas.height = out.h;
    }
    this.writeCurves(params.curves);
    this.renderChain(params, out, this.fbo('geom', out.w, out.h));
    this.draw(this.programs.grade, null, this.gradeUniforms(params));
    void gl;
  }

  renderChain(params, out, geom) {
    this.draw(this.programs.geom, geom, {
      u_src: { tex: this.textures.src, unit: 0 },
      u_rot: { int: Math.round(params.geometry.rotate90 || 0) },
      u_flipH: params.geometry.flipH ? 1 : 0,
      u_flipV: params.geometry.flipV ? 1 : 0,
      u_angle: params.geometry.angle || 0,
      u_persp: [params.geometry.perspectiveH || 0, params.geometry.perspectiveV || 0],
      u_crop: params.geometry.crop || [0, 0, 1, 1],
      u_aspect: out.aspect,
    });

    const { small, blurA, blurB } = this.passFbos(out);
    this.draw(this.programs.small, small, { u_src: { tex: geom.tex, unit: 0 } });
    this.draw(this.programs.blur, blurA, {
      u_src: { tex: small.tex, unit: 0 },
      u_texel: [1 / small.w, 0],
    });
    this.draw(this.programs.blur, blurB, {
      u_src: { tex: blurA.tex, unit: 0 },
      u_texel: [0, 1 / small.h],
    });
    this.lastSmall = small;
    this.lastBlur = blurB;
    this.lastGeom = geom;
  }

  gradeUniforms(params) {
    const b = params.basic;
    const c = params.color;
    const e = params.effects;
    const hsl = new Float32Array(24);
    (params.hsl.bands || []).forEach((band, i) => {
      hsl[i * 3] = band[0] || 0;
      hsl[i * 3 + 1] = band[1] || 0;
      hsl[i * 3 + 2] = band[2] || 0;
    });

    return {
      u_src: { tex: this.lastGeom.tex, unit: 0 },
      u_small: { tex: this.lastSmall.tex, unit: 1 },
      u_blur: { tex: this.lastBlur.tex, unit: 2 },
      u_curves: { tex: this.textures.curves, unit: 3 },
      u_exposure: Math.pow(2, b.exposure || 0),
      u_contrast: 1 + (b.contrast || 0) / 100,
      u_highlights: (b.highlights || 0) / 100,
      u_shadows: (b.shadows || 0) / 100,
      u_whites: (b.whites || 0) / 100,
      u_blacks: (b.blacks || 0) / 100,
      u_brightness: ((b.brightness || 0) / 100) * 0.25,
      u_saturation: 1 + (c.saturation || 0) / 100,
      u_vibrance: (c.vibrance || 0) / 100,
      u_temperature: (c.temperature || 0) / 100,
      u_tint: (c.tint || 0) / 100,
      u_hue: (c.hue || 0) / 360,
      u_shadowBal: c.balance?.shadows || [0, 0, 0],
      u_midBal: c.balance?.midtones || [0, 0, 0],
      u_highBal: c.balance?.highlights || [0, 0, 0],
      u_hsl: { f3: hsl },
      u_clarity: (e.clarity || 0) / 100,
      u_sharpen: (e.sharpen || 0) / 100,
      u_dehaze: (e.dehaze || 0) / 100,
      u_grain: (e.grain || 0) / 100,
      u_vignette: (e.vignette || 0) / 100,
      u_halation: (e.halation || 0) / 100,
      u_seed: this.seed,
    };
  }

  /** 渲染到离屏 canvas（预设缩略图 / 直方图） */
  renderCanvas(params, maxSide = 320) {
    const gl = this.gl;
    const out = this.outputSize(params, maxSide);
    const target = this.fbo('export', out.w, out.h);
    const geom = this.fbo('geomExport', out.w, out.h);
    this.writeCurves(params.curves);
    this.renderChain(params, out, geom);
    this.draw(this.programs.grade, target, this.gradeUniforms(params));

    const pixels = new Uint8Array(out.w * out.h * 4);
    gl.bindFramebuffer(gl.FRAMEBUFFER, target.fb);
    gl.readPixels(0, 0, out.w, out.h, gl.RGBA, gl.UNSIGNED_BYTE, pixels);

    const canvas = document.createElement('canvas');
    canvas.width = out.w;
    canvas.height = out.h;
    const ctx = canvas.getContext('2d');
    const data = ctx.createImageData(out.w, out.h);
    for (let y = 0; y < out.h; y += 1) {
      const from = (out.h - 1 - y) * out.w * 4;
      data.data.set(pixels.subarray(from, from + out.w * 4), y * out.w * 4);
    }
    ctx.putImageData(data, 0, 0);
    return canvas;
  }
}
