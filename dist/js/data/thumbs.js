/* data/thumbs.js — 缩略图 / 原文件 / 编辑预览 URL */

const hasTauri = Boolean(window.__TAURI__) && !window.__CAMERAG_MOCK_THUMBS__;
const isWindows = /Windows/i.test(navigator.userAgent);
const useHttp = isWindows || Boolean(window.__TAURI_HTTP_SCHEME__);

/** 高分屏要 2 倍图，避免糊；上限 640 */
export function thumbWidth(base = 320) {
  const dpr = window.devicePixelRatio || 1;
  return Math.min(640, Math.round(base * (dpr >= 1.75 ? 2 : 1)));
}

export function thumbUrl(asset, width = thumbWidth(320)) {
  if (!asset) return '';
  if (!hasTauri) return mockThumb(asset);
  const host = useHttp ? 'http://thumb.localhost' : 'thumb://localhost';
  const version = asset.fingerprint || asset.id;
  // 编辑后的素材：带 hash 让协议出「调色后的缩略图」，同时天然破缓存
  const edit = asset.editHash ? `&e=${asset.editHash}` : '';
  return `${host}/${asset.id}?w=${width}&v=${version}${edit}`;
}

export function mediaUrl(asset) {
  if (!asset) return '';
  if (!hasTauri) return '';
  const host = useHttp ? 'http://media.localhost' : 'media://localhost';
  return `${host}/${asset.id}`;
}

/**
 * 跨域图片不能直接喂给 WebGL / Canvas（会污染画布）。
 * 协议已经带 Access-Control-Allow-Origin: *，所以用 fetch 拿到 blob，
 * 再 createImageBitmap —— 这样 texImage2D / getImageData 都不会被拒。
 */
export async function fetchBitmap(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`预览请求失败 ${res.status}`);
  const blob = await res.blob();
  return createImageBitmap(blob);
}

export async function fetchImage(url) {
  const res = await fetch(url);
  if (!res.ok) throw new Error(`预览请求失败 ${res.status}`);
  const blob = await res.blob();
  const bitmap = await createImageBitmap(blob);
  return { bitmap, objectUrl: URL.createObjectURL(blob) };
}

/**
 * 查看器大打图：有编辑就出调色版（与网格缩略图一致），否则出 2560 原图预览。
 */
export function previewUrl(asset, width = 2560) {
  if (!asset) return '';
  if (!hasTauri) return mockThumb(asset);
  const host = useHttp ? 'http://thumb.localhost' : 'thumb://localhost';
  const version = asset.fingerprint || asset.id;
  const variant = asset.editHash ? `e=${asset.editHash}` : 'raw=1';
  return `${host}/${asset.id}?w=${width}&${variant}&v=${version}`;
}

/** 编辑页的 2560 预览：走已验证的 thumb 协议（raw=1），不再依赖新 scheme */
export function editUrl(asset, { raw = true, width = 2560, version = '' } = {}) {
  if (!asset) return '';
  if (!hasTauri) return mockThumb(asset);
  const host = useHttp ? 'http://thumb.localhost' : 'thumb://localhost';
  const query = [`w=${width}`];
  if (raw) query.push('raw=1');
  if (version) query.push(`v=${version}`);
  return `${host}/${asset.id}?${query.join('&')}`;
}

/* ---------------- 预览用占位图 ---------------- */

function mockThumb(asset) {
  const seed = hash(asset.id || asset.fileName || 'x');
  const hue = 26 + (seed % 14);
  const light = 19 + (seed % 10);
  const w = asset.width || 800;
  const h = asset.height || 600;
  const horizon = 54 + (seed % 10);
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${w}" height="${h}" viewBox="0 0 100 75" preserveAspectRatio="none">
    <rect width="100" height="75" fill="hsl(${hue} 14% ${light}%)"/>
    <rect y="${horizon}" width="100" height="${75 - horizon}" fill="hsl(${hue} 12% ${light - 7}%)"/>
    <path d="M0 ${horizon} L24 ${horizon - 26} L42 ${horizon - 7} L58 ${horizon - 20} L100 ${horizon + 4} L100 75 L0 75 Z" fill="hsl(${hue} 11% ${light + 5}%)"/>
    <circle cx="${66 + (seed % 18)}" cy="${12 + (seed % 8)}" r="${4 + (seed % 3)}" fill="hsl(${hue} 24% ${light + 24}%)" opacity="0.45"/>
  </svg>`;
  return `data:image/svg+xml,${encodeURIComponent(svg)}`;
}

function hash(text) {
  let value = 0;
  for (let i = 0; i < text.length; i += 1) {
    value = (value * 31 + text.charCodeAt(i)) >>> 0;
  }
  return value;
}
