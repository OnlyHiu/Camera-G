/* data/library.js — 时间流数据层
 *
 * 只负责取数、分页与筛选，不碰 DOM。视图订阅 'library' 事件后自行渲染。
 */

import { invoke } from '../core/api.js';
import { emit } from '../core/emitter.js';
import { state } from '../core/store.js';

const PAGE_SIZE = 200;

/** 递增的请求代号：快速切换筛选时丢弃过期响应 */
let generation = 0;

export function filters() {
  return state.library.filters;
}

export function snapshot() {
  return state.library;
}

export function setFilter(patch, { silent = false } = {}) {
  Object.assign(state.library.filters, patch);
  if (!silent) reset();
}

export function clearLibrary() {
  state.library.index = null;
  state.library.items = [];
  state.library.cursor = null;
  state.library.done = true;
  state.library.loading = false;
  state.library.error = '';
  emit('library', { reason: 'clear' });
}

export async function refresh({ keepItems = false } = {}) {
  const lib = state.library;
  const gen = ++generation;

  lib.loading = true;
  lib.error = '';
  emit('library', { reason: 'loading' });

  try {
    const index = await invoke('timeline_index', { filters: lib.filters });
    const page = await invoke('assets_page', {
      filters: lib.filters,
      cursor: null,
      limit: PAGE_SIZE,
    });

    if (gen !== generation) return;

    lib.index = index;
    if (!keepItems) {
      lib.items = [];
      lib.cursor = null;
      lib.done = false;
    } else {
      lib.items = [];
      lib.cursor = null;
    }

    mergePage(page);
    emit('library', { reason: 'loaded' });
  } catch (error) {
    if (gen !== generation) return;
    lib.error = String(error);
    emit('library', { reason: 'error' });
  } finally {
    if (gen === generation) {
      lib.loading = false;
      emit('library', { reason: 'idle' });
    }
  }
}

export async function loadMore() {
  const lib = state.library;
  if (lib.loading || lib.done || !lib.cursor) return;

  const gen = generation;
  lib.loading = true;
  emit('library', { reason: 'loading' });

  try {
    const page = await invoke('assets_page', {
      filters: lib.filters,
      cursor: lib.cursor,
      limit: PAGE_SIZE,
    });
    if (gen !== generation) return;
    mergePage(page);
    emit('library', { reason: 'appended' });
  } catch (error) {
    if (gen !== generation) return;
    lib.error = String(error);
    emit('library', { reason: 'error' });
  } finally {
    if (gen === generation) {
      lib.loading = false;
      emit('library', { reason: 'idle' });
    }
  }
}

function mergePage(page) {
  const lib = state.library;
  const seen = new Set(lib.items.map((item) => item.id));
  for (const item of page.items) {
    if (!seen.has(item.id)) {
      lib.items.push(item);
      seen.add(item.id);
    }
  }
  lib.cursor = page.nextCursor || null;
  lib.done = !page.nextCursor;
  lib.total = page.total;
}

export function reset() {
  state.library.items = [];
  state.library.cursor = null;
  state.library.done = false;
  state.library.index = null;
  return refresh();
}

/** 列表里的位置（用于查看器上一张/下一张） */
export function indexOf(id) {
  return state.library.items.findIndex((item) => item.id === id);
}
