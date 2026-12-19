/* views/gallery.js — 时间流：等高行 + 窗口化渲染 + 选择 + 筛选 */

import { $, esc } from '../core/dom.js';
import { state } from '../core/store.js';
import { on } from '../core/emitter.js';
import * as library from '../data/library.js';
import { buildLayout, visibleRange } from '../data/layout.js';
import { createTile } from '../ui/tile.js';
import { thumbUrl, previewUrl } from '../data/thumbs.js';
import { toast } from '../ui/toast.js';
import { chooseDialog, promptDialog } from '../ui/prompt.js';
import { openViewer } from './viewer.js';
import { setContext, showView } from '../core/router.js';
import { refreshHud } from '../ui/hud.js';
import { invoke } from '../core/api.js';

const DENSITY = { compact: 132, normal: 176, large: 220 };
const POOL_LIMIT = 420;

let layout = { blocks: [], total: 0, width: 0, baseH: 176, key: '' };
let rendered = { start: -1, end: -1 };
const pool = new Map();
let scrollEl = null;
let rafId = 0;

/* ---------------- 初始化 ---------------- */

export function initGallery() {
  scrollEl = $('galleryScroll');
  if (!scrollEl) return;

  scrollEl.addEventListener('scroll', onScroll, { passive: true });
  scrollEl.addEventListener('click', onTileClick);
  scrollEl.addEventListener('dblclick', onTileDoubleClick);
  scrollEl.addEventListener('pointerover', onTileHoverOver);
  scrollEl.addEventListener('pointerout', onTileHoverOut);

  $('filterChips').addEventListener('click', onChipClick);
  $('densityGroup').addEventListener('click', onDensityClick);
  $('selbar').addEventListener('click', onSelectionAction);
  $('galleryEmptyAction').addEventListener('click', onEmptyAction);

  const search = $('gallerySearch');
  let timer = 0;
  search.addEventListener('input', () => {
    clearTimeout(timer);
    timer = window.setTimeout(() => {
      library.setFilter({ q: search.value.trim() });
    }, 260);
  });

  on('library', onLibrary);

  document.addEventListener('viewchange', (event) => {
    if (event?.detail?.view === 'gallery') {
      if (!state.library.items.length && !state.library.loading) library.refresh();
      scheduleRender(true);
    }
  });

  new ResizeObserver(() => {
    if (!scrollEl) return;
    ensureLayout(true);
    renderWindow(true);
  }).observe(scrollEl);
}

/* ---------------- 悬停预取 2560 预览 ---------------- */

let hoverTimer = 0;
let hoverId = '';
const hoverPreloads = new Map();

function onTileHoverOver(event) {
  const tile = event.target.closest?.('.tile');
  if (!tile || tile.dataset.id === hoverId) return;
  hoverId = tile.dataset.id;
  clearTimeout(hoverTimer);
  hoverTimer = window.setTimeout(() => {
    const asset = state.library.items.find((item) => item.id === hoverId);
    if (!asset || asset.kind === 'video') return;
    const url = previewUrl(asset, 2560);
    if (hoverPreloads.has(url)) return;
    const image = new Image();
    image.decoding = 'async';
    image.src = url;
    hoverPreloads.set(url, image);
    if (hoverPreloads.size > 16) hoverPreloads.delete(hoverPreloads.keys().next().value);
  }, 140);
}

function onTileHoverOut(event) {
  const tile = event.target.closest?.('.tile');
  if (!tile || tile.contains(event.relatedTarget)) return;
  if (tile.dataset.id === hoverId) {
    clearTimeout(hoverTimer);
    hoverId = '';
  }
}

/* ---------------- 数据 ---------------- */

function onLibrary({ reason }) {
  if (reason === 'loading') {
    setContext('相册 · 读取索引…');
    return;
  }
  if (reason === 'error') {
    toast(state.library.error || '读取相册失败', 'err');
    return;
  }
  if (reason === 'loaded' || reason === 'appended' || reason === 'clear') {
    // `loaded` 是整批换数据（例如编辑后返回）：池里的旧瓦片还带着旧的 editHash/URL，必须丢掉重建
    if (reason === 'loaded' || reason === 'clear') pool.clear();
    ensureLayout(true);
    renderWindow(true);
    renderChips();
    renderYearIndex();
    updateTitle();
    renderSelection();
    refreshHud();
    if (reason === 'loaded') setContext(`相册 · ${state.library.total} 项`);
  }
  if (reason === 'idle' && !state.library.items.length) {
    renderEmpty();
  }
}

function baseHeight() {
  return DENSITY[state.density] || DENSITY.normal;
}

function ensureLayout(force = false) {
  const width = Math.max(240, scrollEl.clientWidth - 8);
  const height = baseHeight();
  const items = state.library.items;
  const key = `${items.length}:${width}:${height}`;
  if (!force && layout.key === key) return;

  layout = { ...buildLayout(items, width, height), width, baseH: height, key };
  rendered = { start: -1, end: -1 };
}

/* ---------------- 渲染 ---------------- */

function scheduleRender(force = false) {
  if (rafId) return;
  rafId = requestAnimationFrame(() => {
    rafId = 0;
    renderWindow(force);
  });
}

function renderWindow(force = false) {
  if (!scrollEl) return;
  const scrollTop = scrollEl.scrollTop;
  const viewport = scrollEl.clientHeight;
  const range = visibleRange(layout.blocks, scrollTop, viewport);

  if (!force && range.start === rendered.start && range.end === rendered.end) return;
  rendered = range;

  const timeline = $('timeline');
  const frag = document.createDocumentFragment();

  const first = layout.blocks[range.start];
  const last = layout.blocks[range.end - 1];

  const topSpacer = document.createElement('div');
  topSpacer.className = 'tl-spacer';
  topSpacer.style.height = `${first ? first.top : 0}px`;
  frag.appendChild(topSpacer);

  const live = new Set();
  for (let i = range.start; i < range.end; i += 1) {
    frag.appendChild(blockNode(layout.blocks[i], live));
  }

  const bottomSpacer = document.createElement('div');
  bottomSpacer.className = 'tl-spacer';
  bottomSpacer.style.height = `${Math.max(
    0,
    layout.total - (last ? last.top + last.height : 0)
  )}px`;
  frag.appendChild(bottomSpacer);

  timeline.replaceChildren(frag);
  prunePool(live);
  renderSelection();
  prefetchAhead(range);

  const empty = !state.library.items.length;
  $('galleryEmpty').classList.toggle('hidden', !empty);
  $('timeline').classList.toggle('hidden', empty);
  if (empty) renderEmpty();
}

function blockNode(block, live) {
  if (block.type === 'month') {
    // 分页只加载了一部分时，用索引里的真实月计数，并标出已加载数量
    const bucket = state.library.index?.buckets?.find(
      (b) => `${b.year}-${b.month}` === block.key
    );
    const total = bucket?.count ?? block.count;
    const videos = bucket?.videos ?? block.videos;
    const partial = total > block.count;

    const node = document.createElement('div');
    node.className = 'tl-month';
    node.dataset.year = block.year;
    node.innerHTML = `
      <div class="tl-month-title">
        <span>${esc(block.label)}</span>
        <span class="tl-year">${esc(block.year)}</span>
      </div>
      <span class="tl-month-count">${total} 项${
        videos ? ` · ${videos} 视频` : ''
      }${partial ? ` · 已载入 ${block.count}` : ''}</span>`;
    return node;
  }

  if (block.type === 'day') {
    const node = document.createElement('div');
    node.className = 'tl-day';
    node.dataset.day = block.key;
    node.innerHTML = `
      <span class="tl-day-num">${esc(block.day)}</span>
      <span class="tl-day-week">${esc(weekdayOf(block.key))}</span>
      <span class="tl-day-line"></span>
      <span class="tl-day-count">${block.count}</span>`;
    return node;
  }

  const row = document.createElement('div');
  row.className = 'tl-row';
  row.style.height = `${block.height - 8}px`;

  for (const item of block.items) {
    live.add(item.asset.id);
    const tile = pool.get(item.asset.id) || createTile(item.asset);
    pool.delete(item.asset.id);
    pool.set(item.asset.id, tile);
    tile.style.width = `${item.width}px`;
    tile.style.height = `${block.height - 8}px`;
    tile.classList.toggle('is-selected', state.selection.has(item.asset.id));
    row.appendChild(tile);
  }

  return row;
}

function prunePool(live) {
  if (pool.size <= POOL_LIMIT) return;
  for (const key of pool.keys()) {
    if (pool.size <= POOL_LIMIT) break;
    if (!live.has(key)) pool.delete(key);
  }
}

/** 预取再往下一屏的缩略图，滚动时少一次「空窗」 */
let prefetchImages = [];
function prefetchAhead(range) {
  const assets = [];
  for (let i = range.end; i < layout.blocks.length && assets.length < 12; i += 1) {
    const block = layout.blocks[i];
    if (block.type !== 'row') continue;
    for (const item of block.items) {
      if (!item.asset.editHash) assets.push(item.asset);
      if (assets.length >= 12) break;
    }
    if (assets.length >= 12) break;
  }
  prefetchImages = assets.map((asset) => {
    const image = new Image();
    image.decoding = 'async';
    image.src = thumbUrl(asset);
    return image;
  });
}

function weekdayOf(key) {
  const date = new Date(`${key}T00:00:00`);
  if (Number.isNaN(date.getTime())) return '';
  return ['周日', '周一', '周二', '周三', '周四', '周五', '周六'][date.getDay()] || '';
}

/* ---------------- 工具栏 ---------------- */

function renderChips() {
  const box = $('filterChips');
  const index = state.library.index;
  const f = state.library.filters;
  const chips = [];

  if (state.albumView) {
    chips.push({ key: 'album', label: `‹ ${state.albumView.name}`, active: true });
  }

  chips.push({
    key: 'all',
    label: '全部',
    active: !state.albumView && !f.kind && !f.favorites && !f.year,
  });
  chips.push({ key: 'photo', label: '照片', active: f.kind === 'photo' });
  chips.push({ key: 'video', label: '视频', active: f.kind === 'video' });
  chips.push({ key: 'raw', label: 'RAW', active: f.kind === 'raw' });
  chips.push({ key: 'fav', label: '收藏', active: f.favorites });
  chips.push({ key: 'pano', label: '全景', active: f.kind === 'pano' });

  if (f.year) {
    chips.push({ key: `year:${f.year}`, label: f.year, active: true });
  }

  if (index?.devices?.length) {
    for (const device of index.devices.slice(0, 3)) {
      chips.push({
        key: `device:${device.key}`,
        label: deviceLabel(device.key),
        active: f.device === device.key,
      });
    }
  }

  box.innerHTML = chips
    .map(
      (chip) =>
        `<button class="chip ${chip.active ? 'is-active' : ''}" data-key="${esc(chip.key)}">${esc(
          chip.label
        )}</button>`
    )
    .join('');
}

function deviceLabel(key) {
  return (
    {
      dji: '大疆',
      apple: 'Apple',
      gopro: 'GoPro',
      insta360: 'Insta360',
      camera: '相机',
    }[key] || key
  );
}

function onChipClick(event) {
  const chip = event.target.closest('.chip');
  if (!chip) return;
  const key = chip.dataset.key;

  if (key === 'album') {
    exitAlbum();
    return;
  }
  if (key === 'all') {
    if (state.albumView) {
      exitAlbum();
      return;
    }
    scrollEl.scrollTop = 0;
    library.setFilter({
      kind: null,
      favorites: false,
      device: null,
      year: null,
      month: null,
    });
    return;
  }
  if (key.startsWith('year:')) {
    scrollEl.scrollTop = 0;
    library.setFilter({ year: null, month: null });
    return;
  }
  if (key.startsWith('device:')) {
    const device = key.slice(7);
    library.setFilter({
      device: state.library.filters.device === device ? null : device,
    });
    return;
  }

  const map = {
    photo: { kind: 'photo', favorites: false },
    video: { kind: 'video', favorites: false },
    raw: { kind: 'raw', favorites: false },
    pano: { kind: 'pano', favorites: false },
    fav: { kind: null, favorites: true },
  };
  if (map[key]) library.setFilter({ ...map[key], year: null, month: null });
}

function onDensityClick(event) {
  const btn = event.target.closest('[data-density]');
  if (!btn) return;
  state.density = btn.dataset.density;
  $('densityGroup')
    .querySelectorAll('button')
    .forEach((node) => node.classList.toggle('is-active', node === btn));
  ensureLayout(true);
  renderWindow(true);
}

function updateTitle() {
  const f = state.library.filters;
  const index = state.library.index;
  const name = $('galleryName');
  const kicker = $('galleryKicker');
  if (!name) return;

  if (state.albumView) {
    name.textContent = state.albumView.name;
    kicker.textContent = 'Album';
    return;
  }

  const parts = [];
  if (f.year) parts.push(`${f.year} 年`);
  if (f.favorites) parts.push('收藏');
  if (f.kind === 'photo') parts.push('照片');
  if (f.kind === 'video') parts.push('视频');
  if (f.kind === 'raw') parts.push('RAW');
  if (f.kind === 'pano') parts.push('全景');
  if (f.device) parts.push(deviceLabel(f.device));
  if (f.q) parts.push(`“${f.q}”`);

  name.textContent = parts.length ? parts.join(' · ') : '全部照片';
  kicker.textContent = index ? `${index.total} 项 · ${index.videos} 视频` : 'Timeline';
}

function renderYearIndex() {
  const box = $('yearIndex');
  const years = state.library.index?.years || [];
  if (years.length < 2) {
    box.innerHTML = '';
    box.classList.add('hidden');
    return;
  }
  box.classList.remove('hidden');
  box.innerHTML = years
    .map((year) => `<button data-year="${esc(year)}" title="只看 ${esc(year)} 年">${esc(year)}</button>`)
    .join('');

  box.onclick = (event) => {
    const btn = event.target.closest('[data-year]');
    if (!btn) return;
    const year = btn.dataset.year;
    const active = state.library.filters.year === year;
    // 年份是筛选而不是滚动锚点：已经加载的只有 200 条，滚动锚点在老年份上根本不存在
    scrollEl.scrollTop = 0;
    library.setFilter({ year: active ? null : year, month: null });
  };

  updateActiveYear();
}

function updateActiveYear() {
  const box = $('yearIndex');
  if (!box || box.classList.contains('hidden')) return;

  const filtered = state.library.filters.year;
  let active = filtered || '';

  if (!filtered) {
    const y = scrollEl.scrollTop + 40;
    for (const block of layout.blocks) {
      if (block.top <= y && block.type === 'month') active = block.year;
      if (block.top > y) break;
    }
  }

  box.querySelectorAll('button').forEach((btn) => {
    btn.classList.toggle('is-active', btn.dataset.year === active);
  });
}

/* ---------------- 滚动 / 加载更多 ---------------- */

function onScroll() {
  scheduleRender();
  updateActiveYear();
  if (scrollEl.scrollTop + scrollEl.clientHeight > scrollEl.scrollHeight - 900) {
    library.loadMore();
  }
}

/* ---------------- 选择 ---------------- */

function onTileClick(event) {
  const tile = event.target.closest('.tile');
  if (!tile) return;
  const id = tile.dataset.id;
  const additive = event.ctrlKey || event.metaKey;
  const range = event.shiftKey;

  if (range && state.selectionAnchor) {
    const items = state.library.items;
    const from = items.findIndex((item) => item.id === state.selectionAnchor);
    const to = items.findIndex((item) => item.id === id);
    if (from >= 0 && to >= 0) {
      const [a, b] = from < to ? [from, to] : [to, from];
      for (let i = a; i <= b; i += 1) state.selection.add(items[i].id);
      renderSelection();
      return;
    }
  }

  if (additive) {
    if (state.selection.has(id)) state.selection.delete(id);
    else state.selection.add(id);
    state.selectionAnchor = id;
  } else if (state.selection.size === 1 && state.selection.has(id)) {
    state.selection.clear();
  } else {
    state.selection = new Set([id]);
    state.selectionAnchor = id;
  }

  renderSelection();
}

function onTileDoubleClick(event) {
  const tile = event.target.closest('.tile');
  if (tile) openViewer(tile.dataset.id);
}

function renderSelection() {
  const count = state.selection.size;
  const bar = $('selbar');
  bar.classList.toggle('hidden', count === 0);
  $('selCount').textContent = `已选 ${count} 项`;

  for (const [id, tile] of pool) {
    tile.classList.toggle('is-selected', state.selection.has(id));
  }
  document.querySelectorAll('#timeline .tile').forEach((tile) => {
    tile.classList.toggle('is-selected', state.selection.has(tile.dataset.id));
  });
}

function selectedAssets() {
  return state.library.items.filter((item) => state.selection.has(item.id));
}

async function onSelectionAction(event) {
  const btn = event.target.closest('[data-act]');
  if (!btn) return;
  const ids = [...state.selection];
  if (!ids.length) return;

  if (btn.dataset.act === 'clear') {
    state.selection.clear();
    renderSelection();
    return;
  }

  if (btn.dataset.act === 'fav') {
    try {
      await invoke('set_flag', { ids, flag: 'favorite', on: true });
      for (const item of state.library.items) {
        if (state.selection.has(item.id)) item.flags = (Number(item.flags) || 0) | 1;
      }
      renderWindow(true);
      toast(`已收藏 ${ids.length} 项`, 'ok');
    } catch (error) {
      toast(String(error), 'err');
    }
    return;
  }

  if (btn.dataset.act === 'album') {
    try {
      const albums = await invoke('albums_list');
      const choices = albums.map((album) => ({
        value: album.id,
        label: album.name,
        meta: `${album.count} 项`,
      }));
      choices.push({ value: '__new__', label: '新建相册…', meta: '' });
      const picked = await chooseDialog({ title: '加入相册', items: choices });
      if (!picked) return;

      let albumId = picked;
      if (picked === '__new__') {
        const name = await promptDialog({ title: '新建相册', label: '相册名' });
        if (!name) return;
        const album = await invoke('album_create', { name });
        albumId = album.id;
      }
      await invoke('album_add', { albumId, ids });
      toast(`已加入相册（${ids.length} 项）`, 'ok');
      document.dispatchEvent(new CustomEvent('albums-changed'));
    } catch (error) {
      toast(String(error), 'err');
    }
    return;
  }

  if (btn.dataset.act === 'reveal') {
    const first = selectedAssets()[0];
    if (first) invoke('reveal_path', { path: first.path }).catch((e) => toast(String(e), 'err'));
  }
}

/* ---------------- 相册模式 ---------------- */

export function openAlbum(album) {
  state.albumView = album;
  state.selection.clear();
  library.setFilter(
    {
      albumId: album.id,
      kind: null,
      favorites: false,
      device: null,
      year: null,
      month: null,
      q: '',
    },
    { silent: true }
  );
  showView('gallery');
  library.refresh();
}

export function exitAlbum() {
  state.albumView = null;
  library.setFilter(
    { albumId: null, kind: null, favorites: false, device: null, year: null, month: null, q: '' },
    { silent: true }
  );
  library.refresh();
}

/* ---------------- 空状态 ---------------- */

function renderEmpty() {
  const hasAny = (state.library.index?.total || 0) > 0;
  const filtering =
    state.library.filters.kind ||
    state.library.filters.favorites ||
    state.library.filters.device ||
    state.library.filters.year ||
    state.library.filters.q ||
    state.albumView;

  const title = $('galleryEmptyTitle');
  const body = $('galleryEmptyBody');
  const kicker = $('galleryEmptyKicker');
  const action = $('galleryEmptyAction');

  if (filtering) {
    kicker.textContent = 'Filter';
    title.textContent = '没有匹配';
    body.textContent = '换一个筛选条件，或清空搜索再看一次。';
    action.textContent = '清除筛选';
    action.dataset.action = 'clear';
  } else if (hasAny) {
    kicker.textContent = 'Empty';
    title.textContent = '这个范围里没有照片';
    body.textContent = '试试切换年份或设备。';
    action.textContent = '回到全部';
    action.dataset.action = 'all';
  } else {
    kicker.textContent = 'Timeline';
    title.textContent = '尚无照片';
    body.textContent =
      '相册会按拍摄时间把照片与视频排成时间流。先到「导入」页把一个或多个文件夹加入索引——解析全部在本机完成。';
    action.textContent = '去导入文件夹';
    action.dataset.action = 'import';
  }
}

function onEmptyAction(event) {
  const action = event.currentTarget.dataset.action;
  if (action === 'import') {
    showView('import');
  } else if (action === 'clear' || action === 'all') {
    state.albumView = null;
    $('gallerySearch').value = '';
    library.setFilter({
      albumId: null,
      kind: null,
      favorites: false,
      device: null,
      year: null,
      month: null,
      q: '',
    });
  }
}

/* 供外部（整理台扫描完 / 整理完）刷新 */
export function refreshGallery() {
  library.refresh();
}
