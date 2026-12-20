/* editor/presets.js — 20 个参数化风格预设
 *
 * 品牌名仅作风格标签，不使用厂商 LUT，也不代表官方配置文件。
 * 参数取向参考了一些公开的调色教学（数值按本引擎的滑杆体感重新标定）：
 *  - Fujifilm Classic Chrome：低饱和、略偏冷、抬黑、柔和对比、颗粒
 *    https://theeditingstudio.co/blog/fujifilm-look-lightroom-preset
 *  - Kodak Portra 400：暖肤色、抬阴影、柔和高光、细颗粒
 *    https://mastinlabs.com/blogs/photoism/blog-portra-400-lightroom-authentic-look
 *  - Teal & Orange：压高光、青阴影、暖高光、克制 S 曲线
 *    https://tourboxtech.com/en/news/teal-and-orange-color-grading.html
 *  - 无人机航拍：去雾 +10..25、清晰度 +10..20、自然饱和度优先
 *    https://improvephotography.com/73713/your-drone-shots-look-amateur-heres-the-5-minute-edit-that-fixes-them/
 *  - 日系：提曝光、低对比、绿色降饱和、橙色提亮；赛博/港风：深黑 + 冷影暖光
 *    https://github.com/NoMeaning13/photo-postprocess-coach-skill/blob/main/photo-postprocess-coach/references/style-library.md
 *
 * 预设只是一组参数（basic / color / curves / hsl / effects），
 * 应用时从恒等参数插值到预设（强度 0–100%），几何保持不变。
 */

const p = (id, name, group, patch) => ({ id, name, group, patch });

const band = (h = 0, s = 0, l = 0) => [h, s, l];

export const PRESETS = [
  /* ===================== Leica ===================== */
  p('leica-classic', 'Leica Classic', 'Leica', {
    basic: { exposure: 0.03, contrast: 18, highlights: -24, shadows: 10, whites: -4, blacks: -10 },
    color: {
      saturation: -2,
      vibrance: 8,
      temperature: 8,
      tint: 1,
      balance: { shadows: [-2, 0, 4], highlights: [5, 2, -2] },
    },
    curves: { rgb: [[0, 0], [56, 49], [160, 172], [255, 250]] },
    hsl: {
      bands: [
        band(4, 4, 0), band(2, 4, 4), band(-4, -4, 0), band(-8, -10, -2),
        band(-4, -6, 0), band(0, -4, 0), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: 12, grain: 8, vignette: -14, halation: 4 },
  }),
  p('leica-bw', 'Leica B&W', 'Leica', {
    basic: { exposure: 0.02, contrast: 26, highlights: -22, shadows: 8, whites: 6, blacks: -12 },
    color: { saturation: -100 },
    curves: { rgb: [[0, 0], [48, 36], [128, 132], [200, 214], [255, 252]] },
    effects: { clarity: 18, grain: 16, vignette: -14, dehaze: 4, sharpen: 8 },
  }),
  p('leica-vivid', 'Leica Vivid', 'Leica', {
    basic: { exposure: 0.04, contrast: 20, highlights: -16, shadows: 8, whites: 8, blacks: -8 },
    color: { saturation: 8, vibrance: 20, temperature: 3, tint: 1 },
    curves: { rgb: [[0, 0], [60, 54], [160, 170], [255, 252]] },
    hsl: {
      bands: [
        band(0, 6, 0), band(0, 2, 2), band(0, 0, 0), band(-4, 0, 0),
        band(0, 4, 0), band(-2, 8, -4), band(0, 2, 0), band(0, 2, 0),
      ],
    },
    effects: { clarity: 14, sharpen: 12, vignette: -8, grain: 2 },
  }),
  p('leica-soft', 'Leica Soft', 'Leica', {
    basic: { exposure: 0.08, contrast: -8, highlights: -16, shadows: 16, whites: -4, blacks: 6 },
    color: {
      saturation: -10,
      vibrance: -2,
      temperature: 8,
      tint: 2,
      balance: { shadows: [0, 0, 2], highlights: [4, 0, -2] },
    },
    curves: { rgb: [[0, 8], [64, 70], [160, 168], [255, 250]] },
    hsl: {
      bands: [
        band(0, -4, 2), band(0, -2, 4), band(0, -4, 2), band(-4, -10, 0),
        band(-2, -6, 0), band(0, -4, 0), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: -8, grain: 5, halation: 6, vignette: -4 },
  }),

  /* ===================== Hasselblad ===================== */
  p('hasselblad-natural', 'Hasselblad Natural', 'Hasselblad', {
    basic: { exposure: 0.03, contrast: 4, highlights: -12, shadows: 8, whites: 2 },
    color: { saturation: 4, vibrance: 8, temperature: 2 },
    curves: { rgb: [[0, 0], [64, 65], [128, 131], [192, 193], [255, 255]] },
    hsl: {
      bands: [
        band(0, 0, 0), band(0, 0, 2), band(0, -2, 0), band(0, -4, 0),
        band(0, 0, 0), band(0, 0, 0), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: 5, dehaze: 4, sharpen: 8, noiseReduction: 6 },
  }),
  p('hasselblad-portrait', 'Hasselblad Portrait', 'Hasselblad', {
    basic: { exposure: 0.08, contrast: 2, highlights: -16, shadows: 14, whites: 0, blacks: 6 },
    color: {
      saturation: -2,
      vibrance: 4,
      temperature: 7,
      tint: 1,
      balance: { shadows: [-1, 0, 2], highlights: [4, 2, 0] },
    },
    curves: { rgb: [[0, 4], [64, 68], [160, 164], [255, 252]] },
    hsl: {
      bands: [
        band(2, -4, 4), band(-4, -8, 8), band(0, -4, 2), band(0, 0, 0),
        band(0, 0, 0), band(0, 0, 0), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: -4, grain: 3, vignette: -6 },
  }),
  p('hasselblad-landscape', 'Hasselblad Landscape', 'Hasselblad', {
    basic: { exposure: 0.02, contrast: 10, highlights: -22, shadows: 14, whites: 2, blacks: -4 },
    color: { saturation: 4, vibrance: 18 },
    hsl: {
      bands: [
        band(0, 0, 0), band(0, 0, 0), band(-4, -6, 0), band(-8, -8, 2),
        band(0, 2, 0), band(-6, 4, -4), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: 12, dehaze: 8, sharpen: 14, vignette: -6 },
  }),

  /* ===================== DJI ===================== */
  p('dji-aerial', 'DJI Aerial', 'DJI', {
    basic: { exposure: 0.03, contrast: 12, highlights: -24, shadows: 16, whites: 2, blacks: -4 },
    color: { saturation: 4, vibrance: 16, temperature: 0, tint: -1 },
    hsl: {
      bands: [
        band(0, 0, 0), band(0, 0, 0), band(-4, -8, 0), band(-4, -10, 2),
        band(0, 2, 0), band(-4, 6, -4), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: 16, dehaze: 16, sharpen: 12, vignette: -8 },
  }),
  p('dji-vivid', 'DJI Vivid', 'DJI', {
    basic: { exposure: 0.05, contrast: 18, highlights: -18, shadows: 8, whites: 6, blacks: -6 },
    color: { saturation: 10, vibrance: 22, temperature: 2 },
    curves: { rgb: [[0, 0], [60, 54], [170, 180], [255, 252]] },
    hsl: {
      bands: [
        band(0, 6, 0), band(0, 2, 2), band(0, 2, 0), band(-4, 2, 2),
        band(0, 4, 0), band(-4, 10, -4), band(0, 2, 0), band(0, 2, 0),
      ],
    },
    effects: { clarity: 12, dehaze: 8, sharpen: 12, vignette: -6 },
  }),
  p('dji-cinematic', 'DJI Cinematic', 'DJI', {
    basic: { exposure: 0, contrast: 10, highlights: -28, shadows: 16, whites: -8, blacks: 4 },
    color: {
      saturation: -8,
      vibrance: 8,
      temperature: -4,
      balance: { shadows: [-12, 2, 14], midtones: [2, 0, 2], highlights: [14, 4, -8] },
    },
    curves: { rgb: [[0, 8], [56, 58], [160, 168], [255, 246]] },
    hsl: {
      bands: [
        band(0, 0, 0), band(-2, 4, 2), band(-6, -8, 0), band(-12, -14, -4),
        band(-4, -2, 0), band(-10, -4, 0), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: 6, dehaze: 4, halation: 18, grain: 6, vignette: -12, sharpen: 6 },
  }),

  /* ===================== Other / 网红风格 ===================== */
  p('fujifilm', 'Fujifilm', 'Other', {
    basic: { exposure: 0.05, contrast: -14, highlights: -24, shadows: 14, blacks: 14 },
    color: {
      saturation: -8,
      vibrance: -16,
      temperature: -4,
      balance: { shadows: [-4, 0, 6] },
    },
    curves: { rgb: [[0, 6], [64, 67], [160, 163], [255, 252]] },
    hsl: {
      bands: [
        band(0, -8, 0), band(0, -4, 0), band(-4, -10, 0), band(-6, -22, 0),
        band(0, -12, 0), band(-2, -16, -2), band(0, -4, 0), band(0, -4, 0),
      ],
    },
    effects: { clarity: -4, grain: 16, vignette: -6 },
  }),
  p('kodak-film', 'Kodak Film', 'Other', {
    basic: { exposure: 0.06, contrast: 8, highlights: -18, shadows: 14, whites: 2, blacks: 6 },
    color: {
      saturation: 4,
      vibrance: 8,
      temperature: 14,
      tint: 1,
      balance: { highlights: [6, 2, -4] },
    },
    curves: { rgb: [[0, 10], [64, 60], [170, 178], [255, 244]] },
    hsl: {
      bands: [
        band(0, 6, 0), band(0, 4, 2), band(0, 4, 0), band(-4, -8, 0),
        band(0, -6, 0), band(0, -4, 0), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { grain: 18, halation: 10, vignette: -10, clarity: 2, noiseReduction: 6 },
  }),
  p('teal-orange', 'Teal & Orange', 'Other', {
    basic: { contrast: 14, highlights: -32, shadows: 12, whites: -10, blacks: -8 },
    color: {
      saturation: -10,
      vibrance: 4,
      balance: { shadows: [-12, 4, 16], midtones: [2, 0, 2], highlights: [16, 6, -10] },
    },
    curves: { rgb: [[0, 6], [64, 68], [160, 170], [255, 248]] },
    hsl: {
      bands: [
        band(0, 4, 0), band(-2, 6, 2), band(-10, -10, 0), band(-14, -18, -2),
        band(-4, -2, 0), band(-14, -6, -2), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: 10, dehaze: 6, vignette: -12, grain: 4, sharpen: 6 },
  }),
  p('japanese-fresh', 'Japanese Fresh', 'Other', {
    basic: { exposure: 0.35, contrast: -16, highlights: -22, shadows: 20, whites: 4, blacks: 12 },
    color: {
      saturation: -8,
      vibrance: 6,
      temperature: -4,
      balance: { shadows: [0, 2, 4], highlights: [2, 0, 0] },
    },
    curves: { rgb: [[0, 16], [80, 92], [180, 190], [255, 250]] },
    hsl: {
      bands: [
        band(0, -2, 2), band(0, -4, 8), band(0, -6, 4), band(-6, -16, 6),
        band(0, -4, 2), band(-4, -2, 4), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { clarity: -8, grain: 2, halation: 6, dehaze: -4 },
  }),
  p('cyberpunk', 'Cyberpunk', 'Other', {
    basic: { exposure: -0.05, contrast: 22, highlights: -20, shadows: 10, whites: -4, blacks: -16 },
    color: {
      saturation: 10,
      vibrance: 14,
      temperature: -4,
      balance: { shadows: [-8, 6, 22], midtones: [14, -4, 16], highlights: [22, -4, 6] },
    },
    curves: {
      r: [[0, 4], [64, 72], [180, 190], [255, 255]],
      b: [[0, 10], [64, 76], [180, 196], [255, 255]],
    },
    hsl: {
      bands: [
        band(0, 4, 0), band(-4, -6, 0), band(-6, -14, 0), band(-8, -10, -4),
        band(0, 12, 4), band(-8, 12, 4), band(0, 10, 2), band(0, 12, 2),
      ],
    },
    effects: { clarity: 14, dehaze: 8, halation: 22, vignette: -20, grain: 4, sharpen: 8 },
  }),
  p('retro-hong-kong', 'Retro Hong Kong', 'Other', {
    basic: { exposure: 0.02, contrast: 12, highlights: -20, shadows: 12, whites: -4, blacks: 8 },
    color: {
      saturation: 8,
      vibrance: 4,
      temperature: 10,
      tint: 4,
      balance: { shadows: [-4, 2, 8], midtones: [4, 0, 4], highlights: [12, 4, -6] },
    },
    curves: { rgb: [[0, 14], [64, 60], [168, 176], [255, 240]] },
    hsl: {
      bands: [
        band(4, 8, 0), band(2, 2, 2), band(-4, -10, 0), band(-8, -14, 0),
        band(0, -6, 0), band(0, -4, 0), band(0, 2, 0), band(4, 6, 0),
      ],
    },
    effects: { grain: 22, halation: 16, vignette: -16, clarity: 2, noiseReduction: 6 },
  }),
  p('high-contrast-bw', 'High-Contrast B&W', 'Other', {
    basic: { exposure: 0.02, contrast: 30, highlights: -18, shadows: 4, whites: 10, blacks: -24 },
    color: { saturation: -100 },
    curves: { rgb: [[0, 0], [56, 36], [132, 140], [200, 226], [255, 255]] },
    effects: { clarity: 22, grain: 12, vignette: -10, sharpen: 14 },
  }),
  p('dark-moody', 'Dark Moody', 'Other', {
    basic: { exposure: -0.25, contrast: 12, highlights: -24, shadows: -10, whites: -6, blacks: -12 },
    color: {
      saturation: -18,
      vibrance: -4,
      temperature: -8,
      balance: { shadows: [-4, 0, 6], midtones: [-2, 0, 2], highlights: [0, 2, 0] },
    },
    curves: { rgb: [[0, 0], [80, 66], [190, 186], [255, 245]] },
    hsl: {
      bands: [
        band(0, 0, 0), band(0, -6, 0), band(0, -10, 0), band(-4, -16, -6),
        band(0, -4, -2), band(0, -8, -4), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { vignette: -28, grain: 8, clarity: 8, dehaze: 6 },
  }),
  p('portra-400', 'Portra 400', 'Other', {
    basic: { exposure: 0.05, contrast: 4, highlights: -22, shadows: 16, whites: -4, blacks: 6 },
    color: {
      saturation: -2,
      vibrance: 2,
      temperature: 12,
      tint: 2,
      balance: { shadows: [-4, 0, 4], highlights: [4, 2, 0] },
    },
    curves: { rgb: [[0, 12], [72, 78], [180, 184], [255, 248]] },
    hsl: {
      bands: [
        band(2, 0, 2), band(-2, -4, 6), band(-4, -8, 2), band(-6, -12, 0),
        band(0, -4, 0), band(-4, -4, 0), band(0, 0, 0), band(0, 0, 0),
      ],
    },
    effects: { grain: 14, halation: 8, vignette: -6, clarity: -2, noiseReduction: 6 },
  }),
  p('fade-matte', 'Fade Matte', 'Other', {
    basic: { exposure: 0.05, contrast: -16, highlights: -12, shadows: 18, whites: -4, blacks: 18 },
    color: {
      saturation: -12,
      vibrance: -4,
      temperature: 3,
      tint: 1,
      balance: { highlights: [2, 0, -2] },
    },
    curves: { rgb: [[0, 26], [90, 98], [180, 186], [255, 240]] },
    effects: { grain: 8, clarity: -6, halation: 4, vignette: -4 },
  }),
];

export const GROUPS = ['Leica', 'Hasselblad', 'DJI', 'Other'];

export const GROUP_LABELS = {
  Leica: 'Leica',
  Hasselblad: 'Hasselblad',
  DJI: 'DJI',
  Other: '网红风格',
};

export function presetById(id) {
  return PRESETS.find((item) => item.id === id) || null;
}
