/* views/viewer.js — 全屏查看器：信箱、缩放、键盘、胶片条 */

import { $, esc } from '../core/dom.js';
import { state } from '../core/store.js';
import { invoke } from '../core/api.js';
import { mediaUrl, thumbUrl, thumbWidth, previewUrl, fetchBitmap } from '../data/thumbs.js';
import { bytes, shortTime } from '../core/format.js';
import { formatDuration } from '../ui/tile.js';
import { toast } from '../ui/toast.js';
import { openEditor } from './editor.js';
import { computeHistogram, drawHistogram, histogramAt } from '../editor/histogram.js';
import { refresh as refreshLibrary } from '../data/library.js';

let current = null;
let neighbors = null;
const zoom = { scale: 1, x: 0, y: 0 };
let drag = null;
let viewerHist = null;
let viewerImageToken = 0;

export function initViewer() {
  $('viewerClose').onclick = close;
  $('viewerPrev').onclick = () => navigate(-1);
  $('viewerNext').onclick = () => navigate(1);
  $('viewerFav').onclick = toggleFavorite;
  $('viewerOpen').onclick = openExternal;
  $('viewerReveal').onclick = reveal;
  $('viewerEdit').onclick = () => {
    if (!current) return;
    if (current.kind === 'video') {
      toast('视频暂不支持编辑', 'warn');
      return;
    }
    const asset = current;
    close();
    openEditor(asset);
  };
  $('viewerCurves').onclick = () => {
    const panel = $('viewerCurvesPanel');
    panel.classList.toggle('hidden');
    if (!panel.classList.contains('hidden')) drawViewerHistogram();
  };
  $('viewerShot').onclick = captureVideoFrame;
  $('viewerHistogram').addEventListener('pointermove', onHistogramMove);
  $('viewerHistogram').addEventListener('pointerleave', () => {
    $('viewerCurveReadout').textContent = '移动鼠标查看亮度与 RGB 计数';
    if (viewerHist) drawHistogram($('viewerHistogram'), viewerHist);
  });
  document.addEventListener('themechange', () => {
    if (state.viewer.open) drawViewerHistogram();
  });
  $('viewerStage').addEventListener('wheel', onWheel, { passive: false });
  $('viewerStage').addEventListener('pointerdown', onPointerDown);
  $('viewerStage').addEventListener('pointermove', onPointerMove);
  $('viewerStage').addEventListener('pointerup', onPointerUp);
  $('viewerStage').addEventListener('pointercancel', onPointerUp);
  $('viewerStage').addEventListener('dblclick', onDoubleClick);
  $('viewerStrip').addEventListener('click', (event) => {
    const node = event.target.closest('[data-id]');
    if (node) show(node.dataset.id);
  });
  document.addEventListener('keydown', onKey);
}

export function isViewerOpen() {
  return state.viewer.open;
}

export async function openViewer(id) {
  state.viewer.open = true;
  $('viewer').classList.remove('hidden');
  await show(id);
}

async function show(id) {
  try {
    current = await invoke('asset_detail', { id });
  } catch (error) {
    toast(String(error), 'err');
    return;
  }
  state.viewer.id = id;
  neighbors = await invoke('asset_neighbors', { id, filters: state.library.filters }).catch(
    () => null
  );
  resetZoom();
  render();
}

function close() {
  state.viewer.open = false;
  $('viewer').classList.add('hidden');
  const video = $('viewerVideo');
  if (video) {
    try {
      video.pause();
      video.removeAttribute('src');
      video.load();
    } catch {
      /* 忽略 */
    }
  }
  current = null;
  viewerImageToken += 1;
  setViewerGlow(null);
}

/** 查看器留白处的环境底色：同一张图的缩略图放大模糊 */
function setViewerGlow(asset) {
  const glow = $('viewerGlow');
  if (!glow) return;
  if (!asset || asset.kind === 'video') {
    glow.classList.add('hidden');
    glow.style.backgroundImage = '';
    return;
  }
  glow.style.backgroundImage = `url("${thumbUrl(asset, 320)}")`;
  glow.classList.remove('hidden');
}

function render() {
  if (!current) return;
  const asset = current;
  const isVideo = asset.kind === 'video';
  const img = $('viewerImg');
  const video = $('viewerVideo');
  const hint = $('viewerHint');

  viewerImageToken += 1;
  const loadToken = viewerImageToken;

  hint.classList.add('hidden');
  hint.innerHTML = '';

  if (isVideo) {
    img.classList.add('hidden');
    video.classList.remove('hidden');
    setViewerGlow(null);
    // 允许把视频帧画进 canvas（协议已带 Access-Control-Allow-Origin）
    video.crossOrigin = 'anonymous';
    // 不设 poster：视频缩略图在缺少系统解码器时可能 404，poster 又被 CORS 模式放大成报错；
    // 视频本身加载后会自动显示当前帧。
    video.src = mediaUrl(asset);
    video.onerror = () => showHint(asset, '当前系统缺少该视频编码器，或文件不可读。');
  } else {
    video.classList.add('hidden');
    img.classList.remove('hidden');
    setViewerGlow(asset);
    loadViewerImage(asset, loadToken);
  }

  const time = shortTime(asset.takenAt);
  const camera = asset.camera || '未知相机';
  $('viewerKicker').textContent = `${time} · ${camera}`;
  $('viewerTitle').textContent = asset.fileName;

  const rows = [
    ['格式', `${(asset.ext || '').toUpperCase()}${asset.width && asset.height ? ` · ${asset.width} × ${asset.height}` : ''}`],
    ['大小', bytes(asset.size)],
    ['设备', deviceName(asset.device) || '—'],
    ['时间来源', sourceName(asset.takenSrc)],
  ];
  if (asset.durationMs) rows.splice(1, 0, ['时长', formatDuration(asset.durationMs)]);
  if (asset.codec) rows.push(['编码', asset.codec.toUpperCase()]);
  if (asset.edited || asset.editHash) rows.push(['编辑', '已调色（原图未改动）']);

  $('viewerMeta').innerHTML = rows
    .map(([key, value]) => `<div><dt>${esc(key)}</dt><dd>${esc(value)}</dd></div>`)
    .join('');

  $('viewerPath').textContent = asset.path;
  $('viewerPos').textContent = neighbors
    ? `${neighbors.position} / ${neighbors.total}`
    : '';
  $('viewerPrev').disabled = !neighbors?.prev;
  $('viewerNext').disabled = !neighbors?.next;
  $('viewerShot').classList.toggle('hidden', !isVideo);
  $('viewerEdit').classList.toggle('hidden', isVideo);
  updateFavButton();

  renderStrip();
  applyZoom();
}

let histToken = 0;

async function drawViewerHistogram() {
  const panel = $('viewerCurvesPanel');
  const img = $('viewerImg');
  if (!panel || panel.classList.contains('hidden')) return;
  if (!img || !img.src || img.classList.contains('hidden')) return;

  const token = (histToken += 1);
  try {
    // 不走 <img>：跨域图片会污染 canvas，必须用 fetch + ImageBitmap
    const bitmap = await fetchBitmap(img.src);
    if (token !== histToken) {
      bitmap.close();
      return;
    }
    const hist = computeHistogram(bitmap);
    bitmap.close();
    if (!hist) {
      $('viewerCurveReadout').textContent = '色彩信息暂不可用';
      return;
    }
    viewerHist = hist;
    drawHistogram($('viewerHistogram'), hist);
    $('viewerCurveReadout').textContent = '移动鼠标查看亮度与 RGB 计数';
  } catch {
    if (token === histToken) $('viewerCurveReadout').textContent = '色彩信息暂不可用';
  }
}

function onHistogramMove(event) {
  if (!viewerHist) return;
  const rect = event.currentTarget.getBoundingClientRect();
  const x = event.clientX - rect.left;
  drawHistogram($('viewerHistogram'), viewerHist, x);
  const at = histogramAt(viewerHist, x, rect.width);
  if (at) {
    $('viewerCurveReadout').textContent = `亮度 ${at.value} · R ${at.r} · G ${at.g} · B ${at.b}`;
  }
}

/**
 * 打开查看器时先显示已在缓存里的缩略图（立刻有画面），
 * 同时在后台加载 2560 预览，完成后无缝替换；失败再退回 1600。
 */
function loadViewerImage(asset, token) {
  const img = $('viewerImg');
  img.onload = null;
  img.onerror = null;
  img.dataset.fallback = '';
  img.src = thumbUrl(asset, thumbWidth(320));

  const fullUrl = previewUrl(asset, 2560);
  const loader = new Image();
  loader.decoding = 'async';
  loader.onload = () => {
    if (token !== viewerImageToken) return;
    img.src = fullUrl;
    drawViewerHistogram();
    prefetchNeighbors(asset);
  };
  loader.onerror = () => {
    if (token !== viewerImageToken) return;
    const fallbackUrl = thumbUrl(asset, 1600);
    const fallback = new Image();
    fallback.decoding = 'async';
    fallback.onload = () => {
      if (token !== viewerImageToken) return;
      img.src = fallbackUrl;
      drawViewerHistogram();
      prefetchNeighbors(asset);
    };
    fallback.onerror = () => {
      if (token !== viewerImageToken) return;
      showHint(asset, '预览不可用。可尝试用系统程序打开。');
    };
    fallback.src = fallbackUrl;
  };
  loader.src = fullUrl;
}

/** 预取上一张/下一张的 2560 预览（与打开查看器用的是同一个 URL），按方向键时更快出图 */
const prefetchedPreviews = new Map();

function prefetchNeighbors(asset) {
  if (asset?.kind === 'video') return;
  const ids = [neighbors?.prev, neighbors?.next].filter(Boolean).slice(0, 2);
  if (!ids.length) return;
  const items = state.library.items || [];
  for (const id of ids) {
    const item = items.find((entry) => entry.id === id);
    if (item && item.kind === 'video') continue;
    const url = previewUrl(item || { id }, 2560);
    if (prefetchedPreviews.has(url)) continue;
    const image = new Image();
    image.decoding = 'async';
    image.src = url;
    prefetchedPreviews.set(url, image);
    if (prefetchedPreviews.size > 18) {
      prefetchedPreviews.delete(prefetchedPreviews.keys().next().value);
    }
  }
}

function showHint(asset, message) {
  const hint = $('viewerHint');
  hint.classList.remove('hidden');
  hint.innerHTML = `<p>${esc(message)}</p>
    <div class="viewer-hint-actions">
      <button class="pill pill--xs" data-act="diag">格式诊断</button>
      <button class="pill pill--xs" data-act="open">用系统程序打开</button>
    </div>`;

  hint.querySelector('[data-act="open"]').onclick = () => invoke('open_external', { path: asset.path });
  hint.querySelector('[data-act="diag"]').onclick = async () => {
    try {
      const rows = await invoke('diagnose_file', { path: asset.path });
      hint.innerHTML = `<p>${esc(asset.fileName)}</p><dl class="diag">${rows
        .map((row) => `<div><dt>${esc(row.tier)}</dt><dd>${esc(row.result)}</dd></div>`)
        .join('')}</dl>`;
    } catch (error) {
      toast(String(error), 'err');
    }
  };
}

function renderStrip() {
  const strip = $('viewerStrip');
  const items = state.library.items;
  const index = items.findIndex((item) => item.id === state.viewer.id);
  if (index < 0) {
    strip.innerHTML = '';
    strip.classList.add('hidden');
    return;
  }

  const from = Math.max(0, index - 6);
  const to = Math.min(items.length, index + 7);
  strip.classList.remove('hidden');
  const slice = items.slice(from, to);
  strip.innerHTML = slice
    .map(
      (item) =>
        `<button class="strip-item ${item.id === state.viewer.id ? 'is-active' : ''}" data-id="${
          item.id
        }"><span class="strip-glow" aria-hidden="true"></span><img src="${thumbUrl(
          item,
          320
        )}" alt="" loading="lazy"></button>`
    )
    .join('');
  // 胶片条里的竖图同样用照片自己的模糊色填左右留白（比例不符时才会露出来）
  slice.forEach((item, index) => {
    const glow = strip.children[index]?.querySelector('.strip-glow');
    if (glow) glow.style.backgroundImage = `url("${thumbUrl(item, 320)}")`;
  });
}

function deviceName(device) {
  return (
    { dji: '大疆 DJI', apple: 'Apple', gopro: 'GoPro', insta360: 'Insta360', camera: '相机' }[
      device
    ] || ''
  );
}

function sourceName(source) {
  return { exif: 'EXIF', filename: '文件名', modified: '文件时间' }[source] || '未知';
}

/* ---------------- 导航 ---------------- */

function navigate(delta) {
  const id = delta < 0 ? neighbors?.prev : neighbors?.next;
  if (id) show(id);
}

async function captureVideoFrame() {
  const video = $('viewerVideo');
  if (!video || video.classList.contains('hidden') || !current) return;
  if (video.readyState < 2 || !video.videoWidth) {
    toast('视频还没准备好，稍等再截取', 'warn');
    return;
  }

  try {
    const canvas = document.createElement('canvas');
    canvas.width = video.videoWidth;
    canvas.height = video.videoHeight;
    canvas.getContext('2d').drawImage(video, 0, 0, canvas.width, canvas.height);
    const dataUrl = canvas.toDataURL('image/jpeg', 0.95);
    const res = await invoke('save_video_frame', {
      id: current.id,
      dataUrl,
      timeMs: Math.round(video.currentTime * 1000),
      dir: '',
    });
    toast(`已保存画面：${res.path}`, 'ok');
    await refreshLibrary();
  } catch (error) {
    toast(`截取失败：${String(error)}`, 'err');
  }
}

async function toggleFavorite() {
  if (!current) return;
  const on = ((Number(current.flags) || 0) & 1) === 0;
  try {
    await invoke('set_flag', { ids: [current.id], flag: 'favorite', on });
    current.flags = on
      ? (Number(current.flags) || 0) | 1
      : (Number(current.flags) || 0) & ~1;
    const item = state.library.items.find((entry) => entry.id === current.id);
    if (item) item.flags = current.flags;
    updateFavButton();
  } catch (error) {
    toast(String(error), 'err');
  }
}

function updateFavButton() {
  const on = ((Number(current?.flags) || 0) & 1) !== 0;
  $('viewerFav').textContent = on ? '已收藏' : '收藏';
}

function openExternal() {
  if (current) invoke('open_external', { path: current.path }).catch((e) => toast(String(e), 'err'));
}

function reveal() {
  if (current) invoke('reveal_path', { path: current.path }).catch((e) => toast(String(e), 'err'));
}

/* ---------------- 缩放 ---------------- */

function resetZoom() {
  zoom.scale = 1;
  zoom.x = 0;
  zoom.y = 0;
  applyZoom();
}

function applyZoom() {
  const img = $('viewerImg');
  if (!img) return;
  img.style.transform = `translate(${zoom.x}px, ${zoom.y}px) scale(${zoom.scale})`;
  img.classList.toggle('is-zoomed', zoom.scale > 1);
  $('viewerStage').classList.toggle('is-zoomed', zoom.scale > 1);
}

function onWheel(event) {
  if ($('viewerImg').classList.contains('hidden')) return;
  event.preventDefault();
  const next = Math.min(6, Math.max(1, zoom.scale * Math.exp(-event.deltaY * 0.0015)));
  zoom.scale = next;
  if (next === 1) {
    zoom.x = 0;
    zoom.y = 0;
  }
  applyZoom();
}

function onPointerDown(event) {
  if (zoom.scale <= 1) return;
  drag = { x: event.clientX - zoom.x, y: event.clientY - zoom.y };
  $('viewerStage').setPointerCapture(event.pointerId);
}

function onPointerMove(event) {
  if (!drag) return;
  zoom.x = event.clientX - drag.x;
  zoom.y = event.clientY - drag.y;
  applyZoom();
}

function onPointerUp() {
  drag = null;
}

function onDoubleClick() {
  if (zoom.scale > 1) {
    resetZoom();
  } else {
    zoom.scale = 2.5;
    applyZoom();
  }
}

/* ---------------- 键盘 ---------------- */

function onKey(event) {
  if (!state.viewer.open) return;
  if (event.key === 'Escape') close();
  else if (event.key === 'ArrowLeft') navigate(-1);
  else if (event.key === 'ArrowRight') navigate(1);
  else if (event.key === 'f' || event.key === 'F') toggleFavorite();
  else if (event.key === 'o' || event.key === 'O') openExternal();
  else if (event.key === 'r' || event.key === 'R') reveal();
}
