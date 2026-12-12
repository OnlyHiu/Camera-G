/* editor/histogram.js — 直方图计算与绘制（查看器 / 编辑页共用）
 *
 * 颜色跟随主题：浅色主题用深色通道线，深色主题用亮线。
 */

import { chartColors, withAlpha, hairlineColors } from '../core/theme.js';

export function computeHistogram(source, bins = 256) {
  const w = source.width || source.naturalWidth;
  const h = source.height || source.naturalHeight;
  if (!w || !h) return null;

  const scale = Math.min(1, 360 / Math.max(w, h));
  const cw = Math.max(1, Math.round(w * scale));
  const ch = Math.max(1, Math.round(h * scale));

  try {
    const canvas = document.createElement('canvas');
    canvas.width = cw;
    canvas.height = ch;
    const ctx = canvas.getContext('2d', { willReadFrequently: true });
    ctx.drawImage(source, 0, 0, cw, ch);
    const data = ctx.getImageData(0, 0, cw, ch).data;

    const r = new Uint32Array(bins);
    const g = new Uint32Array(bins);
    const b = new Uint32Array(bins);
    const l = new Uint32Array(bins);
    let max = 0;

    for (let i = 0; i < data.length; i += 4) {
      const rr = data[i];
      const gg = data[i + 1];
      const bb = data[i + 2];
      r[(rr * (bins - 1)) / 255] += 1;
      g[(gg * (bins - 1)) / 255] += 1;
      b[(bb * (bins - 1)) / 255] += 1;
      const ll = Math.round(0.2126 * rr + 0.7152 * gg + 0.0722 * bb);
      l[(ll * (bins - 1)) / 255] += 1;
    }

    for (let i = 0; i < bins; i += 1) {
      max = Math.max(max, r[i], g[i], b[i], l[i]);
    }
    return { r, g, b, l, max: max || 1, bins };
  } catch {
    return null;
  }
}

export function drawHistogram(canvas, hist, hoverX = null) {
  if (!canvas || !hist) return;
  const dpr = window.devicePixelRatio || 1;
  const width = canvas.clientWidth || 320;
  const height = canvas.clientHeight || 140;
  if (canvas.width !== Math.round(width * dpr) || canvas.height !== Math.round(height * dpr)) {
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
  }
  const ctx = canvas.getContext('2d');
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, width, height);

  const colors = chartColors();
  const hair = hairlineColors();

  ctx.strokeStyle = hair.line;
  ctx.lineWidth = 1;
  for (let i = 1; i < 4; i += 1) {
    const x = (width * i) / 4;
    ctx.beginPath();
    ctx.moveTo(x, 0);
    ctx.lineTo(x, height);
    ctx.stroke();
  }

  const draw = (channel, fill) => {
    ctx.beginPath();
    ctx.moveTo(0, height);
    for (let i = 0; i < hist.bins; i += 1) {
      const x = (i / (hist.bins - 1)) * width;
      const y = height - Math.min(1, hist[channel][i] / hist.max) * (height - 6);
      ctx.lineTo(x, y);
    }
    ctx.lineTo(width, height);
    ctx.closePath();
    ctx.fillStyle = fill;
    ctx.fill();
  };

  draw('l', withAlpha(colors.l, 0.16));
  draw('r', withAlpha(colors.r, 0.45));
  draw('g', withAlpha(colors.g, 0.4));
  draw('b', withAlpha(colors.b, 0.45));

  ctx.beginPath();
  for (let i = 0; i < hist.bins; i += 1) {
    const x = (i / (hist.bins - 1)) * width;
    const y = height - Math.min(1, hist.l[i] / hist.max) * (height - 6);
    if (i === 0) ctx.moveTo(x, y);
    else ctx.lineTo(x, y);
  }
  ctx.strokeStyle = colors.l;
  ctx.lineWidth = 1.3;
  ctx.stroke();

  if (hoverX != null) {
    const x = Math.min(width, Math.max(0, hoverX));
    ctx.strokeStyle = hair.accent;
    ctx.lineWidth = 1;
    ctx.beginPath();
    ctx.moveTo(x, 0);
    ctx.lineTo(x, height);
    ctx.stroke();
  }
}

export function histogramAt(hist, hoverX, width) {
  if (!hist) return null;
  const idx = Math.round((hoverX / Math.max(1, width)) * (hist.bins - 1));
  const i = Math.min(hist.bins - 1, Math.max(0, idx));
  return {
    value: Math.round((i / (hist.bins - 1)) * 255),
    r: hist.r[i],
    g: hist.g[i],
    b: hist.b[i],
    l: hist.l[i],
  };
}
