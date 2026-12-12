/* ui/tile.js — 瓦片：frame 底板 + 自然比例 + 角标 */

import { thumbUrl, thumbWidth } from '../data/thumbs.js';
import { esc } from '../core/dom.js';

export function aspectOf(asset) {
  const w = Number(asset.width) || 0;
  const h = Number(asset.height) || 0;
  let ratio = w > 0 && h > 0 ? w / h : asset.kind === 'video' ? 16 / 9 : 4 / 3;
  const rotated = asset.kind === 'video' && asset.codec && false;
  if (rotated) ratio = 1 / ratio;
  return Math.min(4.2, Math.max(0.32, ratio));
}

export function formatDuration(ms) {
  const total = Math.round((Number(ms) || 0) / 1000);
  if (!total) return '';
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${String(s).padStart(2, '0')}`;
}

export function tileBadge(asset) {
  const flags = Number(asset.flags) || 0;
  if (asset.kind === 'video') {
    const duration = formatDuration(asset.durationMs);
    return duration ? `▶ ${duration}` : '视频';
  }
  if (flags & 32) return 'LIVE';
  if (flags & 16) return 'PANO';
  if (asset.kind === 'raw') return 'RAW';
  return '';
}

export function createTile(asset) {
  const tile = document.createElement('div');
  tile.className = 'tile';
  tile.dataset.id = asset.id;

  const img = document.createElement('img');
  img.alt = asset.fileName || '';
  img.draggable = false;
  img.decoding = 'async';
  img.src = thumbUrl(asset, thumbWidth(320));
  img.addEventListener(
    'error',
    () => {
      img.remove();
      tile.appendChild(failBlock(asset));
    },
    { once: true }
  );
  tile.appendChild(img);

  const badge = tileBadge(asset);
  if (badge) {
    const node = document.createElement('span');
    node.className = 'badge';
    node.textContent = badge;
    tile.appendChild(node);
  }

  if ((Number(asset.flags) || 0) & 1) {
    const dot = document.createElement('span');
    dot.className = 'fav';
    tile.appendChild(dot);
  }

  return tile;
}

function failBlock(asset) {
  const node = document.createElement('div');
  node.className = 'fail';
  const ext = String(asset.ext || '?').toUpperCase();
  node.innerHTML = `<span>${esc(ext)}</span>`;
  if (asset.device) {
    const device = document.createElement('span');
    device.className = 'fail-device';
    device.textContent = String(asset.device).toUpperCase();
    node.appendChild(device);
  }
  return node;
}
