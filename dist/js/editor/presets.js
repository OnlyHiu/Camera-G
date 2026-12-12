/* editor/presets.js — 20 个参数化风格预设
 *
 * 品牌名仅作风格标签，不使用厂商 LUT，也不代表官方配置文件。
 */

const p = (id, name, group, patch) => ({ id, name, group, patch });

export const PRESETS = [
  p('leica-classic', 'Leica Classic', 'Leica', {
    basic: { contrast: 14, shadows: 10, highlights: -14 },
    color: { saturation: -6, temperature: 6 },
    curves: { rgb: [[0, 0], [56, 50], [160, 170], [255, 250]] },
    effects: { grain: 8, vignette: -16, clarity: 8 },
  }),
  p('leica-bw', 'Leica B&W', 'Leica', {
    basic: { contrast: 20, shadows: 12, highlights: -16 },
    color: { saturation: -100 },
    curves: { rgb: [[0, 0], [70, 60], [150, 165], [255, 252]] },
    effects: { grain: 14, vignette: -20, clarity: 14 },
  }),
  p('leica-vivid', 'Leica Vivid', 'Leica', {
    basic: { contrast: 16, shadows: 6, highlights: -10 },
    color: { saturation: 18, vibrance: 10, temperature: 4 },
    effects: { clarity: 12, vignette: -10 },
  }),
  p('leica-soft', 'Leica Soft', 'Leica', {
    basic: { contrast: -8, shadows: 16, highlights: -8 },
    color: { saturation: -10, temperature: 8 },
    curves: { rgb: [[0, 0], [80, 86], [160, 168], [255, 250]] },
    effects: { grain: 6, vignette: 6, clarity: -10 },
  }),

  p('hasselblad-natural', 'Hasselblad Natural', 'Hasselblad', {
    basic: { contrast: 6, shadows: 8 },
    color: { saturation: 8, temperature: 3 },
    curves: { rgb: [[0, 0], [72, 74], [176, 178], [255, 255]] },
    effects: { clarity: 6, grain: 4 },
  }),
  p('hasselblad-portrait', 'Hasselblad Portrait', 'Hasselblad', {
    basic: { contrast: 4, shadows: 12, highlights: -8 },
    color: { saturation: 4, temperature: 10, vibrance: 6 },
    hsl: { bands: [[4, 0, 6], [6, 0, 4], [0, 0, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0]] },
    effects: { clarity: 2, grain: 3, vignette: -6 },
  }),
  p('hasselblad-landscape', 'Hasselblad Landscape', 'Hasselblad', {
    basic: { contrast: 12, shadows: 10, highlights: -12 },
    color: { saturation: 14, vibrance: 12 },
    hsl: { bands: [[0, 0, 0], [0, 0, 0], [0, 6, 4], [-8, 10, 0], [0, 8, 0], [6, 10, -4], [0, 0, 0], [0, 0, 0]] },
    effects: { clarity: 14, dehaze: 8 },
  }),

  p('dji-aerial', 'DJI Aerial', 'DJI', {
    basic: { contrast: 12, shadows: 14, highlights: -10 },
    color: { saturation: 10, vibrance: 12 },
    effects: { clarity: 16, dehaze: 12, vignette: -8 },
  }),
  p('dji-vivid', 'DJI Vivid', 'DJI', {
    basic: { contrast: 18, shadows: 4 },
    color: { saturation: 24, vibrance: 16, temperature: 2 },
    effects: { clarity: 12, sharpen: 10, vignette: -6 },
  }),
  p('dji-cinematic', 'DJI Cinematic', 'DJI', {
    basic: { contrast: 10, shadows: 18, highlights: -18, blacks: -8 },
    color: { saturation: -6, temperature: -6, vibrance: 8 },
    curves: { rgb: [[0, 10], [64, 68], [180, 170], [255, 240]] },
    effects: { clarity: 8, halation: 18, vignette: -12, grain: 6 },
  }),

  p('fujifilm', 'Fujifilm', 'Other', {
    basic: { contrast: 10, shadows: 8, highlights: -10 },
    color: { saturation: -4, temperature: 6 },
    hsl: { bands: [[0, 4, 0], [0, 4, 2], [0, 0, 0], [-10, -6, 0], [-6, -8, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0]] },
    curves: { rgb: [[0, 8], [70, 66], [170, 176], [255, 246]] },
    effects: { grain: 8, clarity: 4 },
  }),
  p('kodak-film', 'Kodak Film', 'Other', {
    basic: { contrast: 8, shadows: 14 },
    color: { saturation: 6, temperature: 12, tint: -4 },
    curves: { rgb: [[0, 12], [60, 58], [170, 176], [255, 244]] },
    hsl: { bands: [[8, 6, 0], [6, 4, 0], [0, 0, 0], [0, -4, 0], [0, -8, 0], [0, 0, 0], [0, 0, 0], [0, 0, 0]] },
    effects: { grain: 16, vignette: -10, halation: 10 },
  }),
  p('teal-orange', 'Teal & Orange', 'Other', {
    basic: { contrast: 14 },
    color: { saturation: 6, balance: { shadows: [-10, 4, 14], midtones: [0, 0, 0], highlights: [16, 6, -10] } },
    curves: { r: [[0, 8], [255, 255]], b: [[0, 12], [255, 250]] },
    effects: { clarity: 10, vignette: -12 },
  }),
  p('japanese-fresh', 'Japanese Fresh', 'Other', {
    basic: { contrast: -6, shadows: 18, highlights: -6 },
    color: { saturation: -8, temperature: -4, vibrance: 6 },
    curves: { rgb: [[0, 14], [80, 92], [180, 190], [255, 255]] },
    hsl: { bands: [[0, 0, 0], [0, 0, 0], [0, 0, 4], [-6, 6, 6], [-4, 6, 4], [0, 0, 0], [0, 0, 0], [0, 0, 0]] },
    effects: { clarity: -6, grain: 2 },
  }),
  p('cyberpunk', 'Cyberpunk', 'Other', {
    basic: { contrast: 20, blacks: -14 },
    color: { saturation: 18, balance: { shadows: [-4, 6, 22], midtones: [0, 0, 0], highlights: [20, -4, 12] } },
    effects: { clarity: 14, halation: 22, vignette: -18 },
  }),
  p('retro-hong-kong', 'Retro Hong Kong', 'Other', {
    basic: { contrast: 12, shadows: 10 },
    color: { saturation: 10, temperature: 10, tint: 6 },
    curves: { rgb: [[0, 16], [64, 60], [168, 176], [255, 240]] },
    effects: { grain: 20, halation: 16, vignette: -16 },
  }),
  p('high-contrast-bw', 'High-Contrast B&W', 'Other', {
    basic: { contrast: 34, shadows: 6, highlights: -10, blacks: -18 },
    color: { saturation: -100 },
    curves: { rgb: [[0, 0], [60, 40], [190, 214], [255, 255]] },
    effects: { clarity: 20, grain: 10 },
  }),
  p('dark-moody', 'Dark Moody', 'Other', {
    basic: { exposure: -0.25, contrast: 10, shadows: -16, highlights: -12, blacks: -10 },
    color: { saturation: -18, temperature: -8 },
    curves: { rgb: [[0, 0], [80, 66], [190, 186], [255, 245]] },
    effects: { vignette: -28, grain: 8, clarity: 8 },
  }),
  p('portra-400', 'Portra 400', 'Other', {
    basic: { contrast: 4, shadows: 16, highlights: -8 },
    color: { saturation: -2, temperature: 8, tint: 2 },
    curves: { rgb: [[0, 10], [72, 78], [180, 184], [255, 248]] },
    effects: { grain: 12, halation: 8, vignette: -6 },
  }),
  p('fade-matte', 'Fade Matte', 'Other', {
    basic: { contrast: -14, shadows: 22, blacks: 16 },
    color: { saturation: -12, temperature: 2 },
    curves: { rgb: [[0, 28], [90, 96], [180, 186], [255, 240]] },
    effects: { grain: 6, clarity: -8 },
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
