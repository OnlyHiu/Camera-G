/* editor/params.js — 编辑参数模型（与 Rust EditParams 一一对应） */

export function defaultParams() {
  return {
    version: 1,
    geometry: {
      rotate90: 0,
      flipH: false,
      flipV: false,
      angle: 0,
      crop: null,
      perspectiveH: 0,
      perspectiveV: 0,
    },
    basic: {
      exposure: 0,
      contrast: 0,
      highlights: 0,
      shadows: 0,
      whites: 0,
      blacks: 0,
      brightness: 0,
    },
    color: {
      saturation: 0,
      vibrance: 0,
      temperature: 0,
      tint: 0,
      hue: 0,
      balance: { shadows: [0, 0, 0], midtones: [0, 0, 0], highlights: [0, 0, 0] },
    },
    curves: { rgb: [], r: [], g: [], b: [] },
    hsl: {
      bands: [
        [0, 0, 0],
        [0, 0, 0],
        [0, 0, 0],
        [0, 0, 0],
        [0, 0, 0],
        [0, 0, 0],
        [0, 0, 0],
        [0, 0, 0],
      ],
    },
    effects: {
      dehaze: 0,
      clarity: 0,
      sharpen: 0,
      noiseReduction: 0,
      grain: 0,
      vignette: 0,
      halation: 0,
    },
    preset: { id: '', intensity: 0 },
  };
}

export const HSL_LABELS = ['红', '橙', '黄', '绿', '青', '蓝', '紫', '品红'];

export function cloneParams(params) {
  return structuredClone(params);
}

export function isEdited(params) {
  const d = defaultParams();
  return JSON.stringify(stripMeta(params)) !== JSON.stringify(stripMeta(d));
}

function stripMeta(params) {
  const copy = cloneParams(params);
  copy.preset = { id: '', intensity: 0 };
  return copy;
}

/** 预设 patch 与恒等参数按 intensity 插值；几何保持当前值 */
export function applyPreset(current, preset, intensity) {
  const base = defaultParams();
  const t = Math.min(1, Math.max(0, intensity));
  const patched = deepMerge(base, preset.patch || {});
  const lerped = lerpParams(base, patched, t);

  const next = cloneParams(lerped);
  next.geometry = cloneParams(current.geometry);

  // 曲线控制点的基底是空数组（恒等），不能按数组长度插值：
  // 按强度把每个点的输出值从 y=x（恒等）线性拉向预设的 y。
  for (const key of ['rgb', 'r', 'g', 'b']) {
    const pts = patched.curves?.[key] || [];
    next.curves[key] = t <= 0 ? [] : pts.map(([x, y]) => [x, x + (y - x) * t]);
  }

  next.preset = { id: preset.id, intensity: t };
  return next;
}

function deepMerge(target, patch) {
  const out = cloneParams(target);
  for (const [key, value] of Object.entries(patch)) {
    if (value && typeof value === 'object' && !Array.isArray(value)) {
      out[key] = deepMerge(out[key] || {}, value);
    } else {
      out[key] = value;
    }
  }
  return out;
}

function lerpParams(a, b, t) {
  if (typeof a === 'number' && typeof b === 'number') {
    return a + (b - a) * t;
  }
  if (Array.isArray(a) && Array.isArray(b)) {
    // 嵌套数组（例如 HSL 的 8 组 [h,s,l]）也要递归插值，
    // 之前只处理了「数组里的数字」，整条 HSL 预设会被丢掉。
    if (a.length === b.length) return a.map((v, i) => lerpParams(v, b[i], t));
    return cloneParams(t >= 0.5 ? b : a);
  }
  if (a && typeof a === 'object' && b && typeof b === 'object') {
    const out = {};
    for (const key of Object.keys(a)) {
      out[key] = key in b ? lerpParams(a[key], b[key], t) : a[key];
    }
    return out;
  }
  return b === undefined ? a : b;
}

/** 把曲线控制点整理成 0–255 的升序数组 */
export function normalizeCurve(points) {
  if (!Array.isArray(points)) return [];
  const pts = points
    .filter((p) => Array.isArray(p) && p.length >= 2)
    .map((p) => [clamp(p[0], 0, 255), clamp(p[1], 0, 255)])
    .sort((a, b) => a[0] - b[0]);
  const out = [];
  for (const p of pts) {
    if (!out.length || p[0] - out[out.length - 1][0] > 0.5) out.push(p);
  }
  return out;
}

export function curveToLut(points) {
  const pts = normalizeCurve(points);
  const lut = new Uint8Array(256);
  if (pts.length < 2) {
    for (let i = 0; i < 256; i += 1) lut[i] = i;
    return lut;
  }
  const n = pts.length;
  const slopes = [];
  for (let i = 0; i < n - 1; i += 1) {
    const dx = Math.max(0.001, pts[i + 1][0] - pts[i][0]);
    slopes.push((pts[i + 1][1] - pts[i][1]) / dx);
  }
  const tangents = new Array(n);
  tangents[0] = slopes[0];
  tangents[n - 1] = slopes[n - 2];
  for (let i = 1; i < n - 1; i += 1) tangents[i] = (slopes[i - 1] + slopes[i]) * 0.5;

  let seg = 0;
  for (let x = 0; x < 256; x += 1) {
    while (seg + 1 < n - 1 && x > pts[seg + 1][0]) seg += 1;
    const p0 = pts[seg];
    const p1 = pts[seg + 1];
    const h = Math.max(0.001, p1[0] - p0[0]);
    const t = Math.min(1, Math.max(0, (x - p0[0]) / h));
    const t2 = t * t;
    const t3 = t2 * t;
    const y =
      (2 * t3 - 3 * t2 + 1) * p0[1] +
      (t3 - 2 * t2 + t) * tangents[seg] * h +
      (-2 * t3 + 3 * t2) * p1[1] +
      (t3 - t2) * tangents[seg + 1] * h;
    lut[x] = Math.round(Math.min(255, Math.max(0, y)));
  }
  return lut;
}

export function clamp(v, lo, hi) {
  const n = Number(v);
  if (!Number.isFinite(n)) return lo;
  return Math.min(hi, Math.max(lo, n));
}

export function hslCss(index) {
  return ['0 70% 52%', '28 75% 55%', '52 80% 52%', '120 55% 45%', '185 60% 48%', '220 65% 55%', '275 55% 58%', '320 60% 58%'][index] || '0 0% 50%';
}
