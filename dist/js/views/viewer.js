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
let stripRaf = 0;
let viewerResizeRaf = 0;
let showToken = 0;
/** true = 从资源管理器直接打开的散图：只显示这一张，没有胶片条 / 上一张下一张 */
let looseView = false;

/* 胶片条是虚拟列表：DOM 里只保留视口附近的十几张，数据按块从后端取，
 * 所以 14k 张的相册也能用滚轮一直往后翻，而不会建 14k 个节点。 */
const STRIP_CHUNK = 80;
const stripState = {
  /** 会话号：关闭查看器 / 总条数变化时递增，用来丢弃过期响应 */
  session: 0,
  total: 0,
  active: -1,
  /** 全局下标（0 基）→ 资产；只保留已经取过的窗口 */
  items: new Map(),
  loading: new Set(),
  fetched: new Set(),
  /** 当前 DOM 里挂着的节点：全局下标 → 按钮 / 占位 */
  nodes: new Map(),
  from: -1,
  to: -1,
  itemW: 0,
  gap: 0,
  pitch: 0,
  warned: false,
};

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
  $('viewerImg').addEventListener('load', () => positionViewerNav());
  // .viewer-img 的 transform 有 0.12s 过渡：滚轮缩放 / 切换后要等过渡结束再按真实画面重新贴按钮
  $('viewerImg').addEventListener('transitionend', (event) => {
    if (event.propertyName === 'transform') positionViewerNav();
  });
  $('viewerVideo').addEventListener('loadedmetadata', () => positionViewerNav());
  $('viewerVideo').addEventListener('resize', () => positionViewerNav());
  const stripEl = $('viewerStrip');
  stripEl.addEventListener('click', (event) => {
    const node = event.target.closest('[data-id]');
    if (node) show(node.dataset.id);
  });
  stripEl.addEventListener('scroll', onStripScroll, { passive: true });
  stripEl.addEventListener('wheel', onStripWheel, { passive: false });
  window.addEventListener('resize', onViewerResize);
  document.addEventListener('keydown', onKey);
}

export function isViewerOpen() {
  return state.viewer.open;
}

async function startViewer(id, loose) {
  looseView = loose;
  resetStrip();
  state.viewer.open = true;
  $('viewer').classList.toggle('is-loose', loose);
  $('viewer').classList.remove('hidden');
  await show(id);
}

/** 相册里的图片：正常查看器（胶片条、左右切图） */
export function openViewer(id) {
  return startViewer(id, false);
}

/** 未导入相册的外部图片：单张查看（同一套查看器 / 编辑 / 导出能力，不显示相邻关系） */
export function openLooseViewer(id) {
  return startViewer(id, true);
}

async function show(id) {
  // 连续点选缩略图 / 快速切图时只让最后一次请求生效，避免旧响应把新图覆盖回去
  const token = (showToken += 1);
  let detail;
  try {
    detail = await invoke('asset_detail', { id });
  } catch (error) {
    toast(String(error), 'err');
    return;
  }
  if (token !== showToken) return;
  current = detail;
  state.viewer.id = id;
  if (looseView) {
    // 散图不在相册的筛选结果里，不能拿相册的 prev/next 和 position；单张模式不显示导航。
    neighbors = null;
  } else {
    const around = await invoke('asset_neighbors', { id, filters: state.library.filters }).catch(
      () => null
    );
    if (token !== showToken) return;
    neighbors = around;
  }
  resetZoom();
  render();
}

function close() {
  showToken += 1;
  state.viewer.open = false;
  $('viewer').classList.add('hidden');
  looseView = false;
  $('viewer').classList.remove('is-loose');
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
  resetStrip();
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

  $('viewer').classList.toggle('is-loose', looseView);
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
  if (looseView) rows.push(['相册', '未导入 · 单张查看']);

  $('viewerMeta').innerHTML = rows
    .map(([key, value]) => `<div><dt>${esc(key)}</dt><dd>${esc(value)}</dd></div>`)
    .join('');

  $('viewerPath').textContent = asset.path;
  $('viewerPos').textContent = looseView
    ? '单张'
    : neighbors
      ? `${neighbors.position} / ${neighbors.total}`
      : '';
  $('viewerPrev').disabled = !neighbors?.prev;
  $('viewerNext').disabled = !neighbors?.next;
  $('viewerShot').classList.toggle('hidden', !isVideo);
  $('viewerEdit').classList.toggle('hidden', isVideo);
  $('viewerFav').classList.toggle('hidden', looseView);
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

/* ---------------- 胶片条（虚拟滚动） ---------------- */

function resetStrip() {
  stripState.session += 1;
  stripState.total = 0;
  stripState.active = -1;
  stripState.items.clear();
  stripState.loading.clear();
  stripState.fetched.clear();
  stripState.nodes.clear();
  stripState.from = -1;
  stripState.to = -1;
  stripState.pitch = 0;
  stripState.warned = false;
  const stripEl = $('viewerStrip');
  const track = $('viewerStripTrack');
  if (track) track.innerHTML = '';
  if (stripEl) stripEl.scrollLeft = 0;
}

/** 滚轮在胶片条上 = 横向翻缩略图；竖向滚轮也接（鼠标只有竖向滚轮） */
function onStripWheel(event) {
  if (!state.viewer.open || !stripState.total) return;
  if (event.ctrlKey) return;
  let delta = Math.abs(event.deltaY) >= Math.abs(event.deltaX) ? event.deltaY : event.deltaX;
  if (!delta) return;
  event.preventDefault();
  const stripEl = $('viewerStrip');
  if (event.deltaMode === 1) delta *= 32;
  else if (event.deltaMode === 2) delta *= stripEl.clientWidth;
  stripEl.scrollLeft += delta;
}

function onStripScroll() {
  if (stripRaf) return;
  stripRaf = requestAnimationFrame(() => {
    stripRaf = 0;
    paintStrip();
  });
}

function onViewerResize() {
  if (!state.viewer.open || viewerResizeRaf) return;
  // 拖窗口边框会连续触发 resize：合到一帧里，避免反复重建缩略图节点
  viewerResizeRaf = requestAnimationFrame(() => {
    viewerResizeRaf = 0;
    if (!state.viewer.open) return;
    positionViewerNav();
    renderStrip();
  });
}

function measureStrip(stripEl) {
  const style = getComputedStyle(stripEl);
  const itemW = parseFloat(style.getPropertyValue('--strip-item-w')) || 100;
  const gap = parseFloat(style.getPropertyValue('--strip-gap')) || 6;
  stripState.itemW = itemW;
  stripState.gap = gap;
  stripState.pitch = itemW + gap;
  return stripState.pitch;
}

/**
 * 重置为「当前这张」所在的整库胶片条：
 * 总条数来自后端 neighbors().total（全库 14253 张，不只是已加载的前 200 张）。
 * 当前项不在可视区时把它放到胶片条中间；在可视区内（例如刚点了某张缩略图）则保持滚动位置。
 */
function renderStrip() {
  const stripEl = $('viewerStrip');
  const track = $('viewerStripTrack');
  if (looseView) {
    // 散图没有同一筛选结果的邻居，收起胶片条；舞台 / 信息栏自动占满空出的行
    resetStrip();
    stripEl.classList.add('hidden');
    return;
  }
  const library = state.library.items || [];
  const total = Number(neighbors?.total) > 0 ? Number(neighbors.total) : library.length;
  const position = Number(neighbors?.position);
  let active =
    position > 0 ? position - 1 : library.findIndex((item) => item.id === state.viewer.id);
  if (!total || active < 0) {
    resetStrip();
    stripEl.classList.add('hidden');
    return;
  }
  stripEl.classList.remove('hidden');

  if (stripState.total !== total) {
    // 总条数变了（筛选 / 清理）：旧窗口与在途请求作废
    stripState.session += 1;
    stripState.items.clear();
    stripState.loading.clear();
    stripState.fetched.clear();
    stripState.nodes.clear();
    track.innerHTML = '';
    stripState.warned = false;
    stripState.total = total;
    stripState.from = -1;
    stripState.to = -1;
    stripEl.scrollLeft = 0;
  }

  // 相册已经加载的前几页直接当种子：这些缩略图点选无需等新 IPC
  for (let i = 0; i < library.length && i < total; i += 1) {
    if (!stripState.items.has(i)) stripState.items.set(i, library[i]);
  }

  active = Math.min(total - 1, Math.max(0, active));
  stripState.active = active;
  const pitch = measureStrip(stripEl);
  track.style.width = `${Math.max(0, total * pitch - stripState.gap)}px`;

  const viewStart = stripEl.scrollLeft;
  const viewEnd = viewStart + stripEl.clientWidth;
  const left = active * pitch;
  const outsideView = left < viewStart || left + stripState.itemW > viewEnd + 0.5;
  if (outsideView) {
    const maxScroll = Math.max(0, total * pitch - stripState.gap - stripEl.clientWidth);
    const centered = left - (stripEl.clientWidth - stripState.itemW) / 2;
    stripEl.scrollLeft = Math.min(maxScroll, Math.max(0, centered));
  }
  paintStrip(true);
}

/**
 * 只画可视区附近的缩略图；滚到以前没看过的位置时先画占位，再按块向后端取数。
 * 节点按全局下标复用：滚动时已加载的缩略图不会被反复销毁重建（不闪、不重新请求图片）。
 */
function paintStrip(force = false) {
  if (!state.viewer.open) return;
  const stripEl = $('viewerStrip');
  const track = $('viewerStripTrack');
  const { total, pitch } = stripState;
  if (!total || !pitch || stripEl.classList.contains('hidden')) return;
  const first = Math.max(0, Math.floor(stripEl.scrollLeft / pitch) - 1);
  const last = Math.min(total - 1, Math.ceil((stripEl.scrollLeft + stripEl.clientWidth) / pitch) + 1);
  if (!force && first === stripState.from && last === stripState.to) {
    ensureStripWindow(first, last);
    return;
  }
  stripState.from = first;
  stripState.to = last;
  const nodes = stripState.nodes;

  // 1) 回收滚出视口的按钮 / 被真实数据替换掉的占位
  for (const [i, node] of nodes) {
    const wantButton = stripState.items.has(i);
    if (i < first || i > last || (wantButton ? node.tagName !== 'BUTTON' : node.tagName === 'BUTTON')) {
      node.remove();
      nodes.delete(i);
    }
  }

  // 2) 只创建新进入视口的节点；已在 DOM 里的只改位置与选中态
  for (let i = first; i <= last; i += 1) {
    const item = stripState.items.get(i);
    const x = Math.round(i * pitch);
    let node = nodes.get(i);
    if (item && !node) {
      const active = i === stripState.active;
      const name = esc(item.fileName || '');
      const holder = document.createElement('div');
      holder.innerHTML = `<button type="button" class="strip-item" data-index="${i}" data-id="${esc(item.id)}" title="${name}" aria-label="第 ${i + 1} 张 · ${name}"><span class="strip-glow" aria-hidden="true"></span><img src="${esc(thumbUrl(item, 320))}" alt="" loading="lazy" draggable="false"></button>`;
      node = holder.firstElementChild;
      // 胶片条里的竖图同样用照片自己的模糊色填左右留白（比例不符时才会露出来）
      const glow = node.querySelector('.strip-glow');
      if (glow) glow.style.backgroundImage = `url("${thumbUrl(item, 320)}")`;
      node.style.left = `${x}px`;
      node.classList.toggle('is-active', active);
      if (active) node.setAttribute('aria-current', 'true');
      track.appendChild(node);
      nodes.set(i, node);
    } else if (!item && !node) {
      node = document.createElement('span');
      node.className = 'strip-item strip-item--ghost';
      node.setAttribute('aria-hidden', 'true');
      node.style.left = `${x}px`;
      track.appendChild(node);
      nodes.set(i, node);
    } else {
      node.style.left = `${x}px`;
      if (item) {
        const active = i === stripState.active;
        node.classList.toggle('is-active', active);
        if (active) node.setAttribute('aria-current', 'true');
        else node.removeAttribute('aria-current');
      }
    }
  }
  ensureStripWindow(first, last);
}

function ensureStripWindow(first, last) {
  const { total, items, loading, fetched } = stripState;
  for (let start = Math.floor(first / STRIP_CHUNK) * STRIP_CHUNK; start <= last && start < total; start += STRIP_CHUNK) {
    if (loading.has(start) || fetched.has(start)) continue;
    const end = Math.min(total, start + STRIP_CHUNK);
    let complete = true;
    for (let i = start; i < end; i += 1) {
      if (!items.has(i)) {
        complete = false;
        break;
      }
    }
    if (complete) {
      fetched.add(start);
      continue;
    }
    loading.add(start);
    fetchStripChunk(start);
  }
}

async function fetchStripChunk(offset) {
  const session = stripState.session;
  try {
    const res = await invoke('assets_window', {
      filters: state.library.filters,
      offset,
      limit: STRIP_CHUNK,
    });
    if (session !== stripState.session || !state.viewer.open) return;
    stripState.loading.delete(offset);
    stripState.fetched.add(offset);
    (res?.items || []).forEach((item, i) => stripState.items.set(offset + i, item));
    paintStrip(true);
  } catch (error) {
    if (session !== stripState.session) return;
    stripState.loading.delete(offset);
    stripState.fetched.add(offset);
    if (!stripState.warned) {
      stripState.warned = true;
      toast(`胶片条加载失败：${String(error)}`, 'err');
    }
  }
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
  if (!current || looseView) return;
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

/* ---------------- 上一张 / 下一张：贴着画面左右两边 ---------------- */

function clampValue(value, min, max) {
  return Math.min(max, Math.max(min, value));
}

/**
 * 按钮跟着「实际显示的画面」走，而不是钉在舞台边缘：
 * 竖图两边有模糊留白时放在留白里（图片外侧 14px），横图几乎占满舞台时叠在图片内侧 14px；
 * 垂直方向与画面中心对齐，放大后只按舞台内可见的部分算，避免按钮跑出可视区。
 */
function positionViewerNav() {
  if (!state.viewer.open) return;
  const stage = $('viewerStage');
  const video = $('viewerVideo');
  const img = $('viewerImg');
  const media = !video.classList.contains('hidden') ? video : img;
  if (!media || media.classList.contains('hidden')) return;
  const sr = stage.getBoundingClientRect();
  const mr = media.getBoundingClientRect();
  if (sr.width <= 0 || mr.width <= 0 || mr.height <= 0) return;

  const prev = $('viewerPrev');
  const next = $('viewerNext');
  const bw = prev.offsetWidth || 46;
  const bh = prev.offsetHeight || 64;
  const gap = 14;
  const edge = 8;

  // 只取画面在舞台内可见的部分：放大后 <img> 的 rect 会超出舞台
  const relLeft = Math.max(mr.left, sr.left) - sr.left;
  const relRight = Math.min(mr.right, sr.right) - sr.left;
  const relTop = Math.max(mr.top, sr.top) - sr.top;
  const relBottom = Math.min(mr.bottom, sr.bottom) - sr.top;
  if (relRight - relLeft < 32 || relBottom - relTop < 32) return;

  let prevX = relLeft - gap - bw;
  let nextX = relRight + gap;
  const outside = prevX >= edge && nextX + bw <= sr.width - edge;
  if (!outside) {
    prevX = relLeft + gap;
    nextX = relRight - gap - bw;
  }
  const maxX = Math.max(edge, sr.width - bw - edge);
  let y = relTop + (relBottom - relTop) / 2 - bh / 2;
  y = clampValue(y, edge, Math.max(edge, sr.height - bh - edge));

  prev.style.left = `${Math.round(clampValue(prevX, edge, maxX))}px`;
  prev.style.top = `${Math.round(y)}px`;
  next.style.left = `${Math.round(clampValue(nextX, edge, maxX))}px`;
  next.style.top = `${Math.round(y)}px`;
  stage.classList.toggle('is-nav-overlay', !outside);
}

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
  positionViewerNav();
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
  if (event.target.closest?.('.viewer-nav')) return;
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

function onDoubleClick(event) {
  if (event.target.closest?.('.viewer-nav')) return;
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
