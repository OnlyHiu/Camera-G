/* core/format.js — 展示层的格式化与文案 */

export const DATE_LABEL = { exif: 'EXIF', filename: '文件名', modified: '文件时间', none: '未知' };

export const MODE_LABEL = { Move: '移动', Copy: '复制', Hardlink: '硬链接', DryRun: '干跑预览' };

export function modeText(mode) {
  return MODE_LABEL[mode] || mode;
}

export function bytes(n) {
  if (!n) return '0 B';
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  let v = Number(n);
  while (v >= 1024 && i < u.length - 1) {
    v /= 1024;
    i += 1;
  }
  return `${v.toFixed(i === 0 ? 0 : 1)} ${u[i]}`;
}

export function shortTime(iso) {
  if (!iso) return '-';
  return String(iso).replace('T', ' ').slice(0, 19);
}

/** 2024-03-09T15:04:05 → { y, m, d, hh, mm, ss } */
export function splitTime(iso) {
  const m = String(iso || '').match(/^(\d{4})-(\d{2})-(\d{2})[T ](\d{2}):(\d{2}):(\d{2})/);
  if (!m) return null;
  return { y: m[1], m: m[2], d: m[3], hh: m[4], mm: m[5], ss: m[6] };
}
