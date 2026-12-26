/* views/settings.js — 行为偏好、缓存、关于
 *
 * 设置项同时是导入页的默认值，所以这里会回写到整理台的输入框。
 */

import { $, esc } from '../core/dom.js';
import { invoke } from '../core/api.js';
import { state } from '../core/store.js';
import { bytes } from '../core/format.js';
import { toast } from '../ui/toast.js';
import { confirmBox } from '../ui/dialog.js';
import { refreshHud } from '../ui/hud.js';
import { refresh as refreshLibrary } from '../data/library.js';
import { THEMES, applyTheme, currentTheme, themeById } from '../core/theme.js';

function guard(fn) {
  return async (...args) => {
    try {
      return await fn(...args);
    } catch (e) {
      toast(String(e), 'err');
    }
  };
}

/** 只改一部分设置，其余字段原样保留（导入页的文件夹列表走这里） */
export async function saveSettingsPartial(patch) {
  const current = await invoke('get_settings');
  const next = { ...current, ...patch };
  await invoke('save_settings', { settings: next });
  state.settings = next;
  return next;
}

export async function loadSettings() {
  const settings = await invoke('get_settings');
  state.settings = settings;
  state.importPaths = Array.isArray(settings.importPaths) ? settings.importPaths.slice() : [];

  // 主题以 settings 为准；没有就用首帧 localStorage 里的
  const theme = settings.theme || currentTheme() || 'dark';
  applyTheme(theme);
  renderThemes(theme);

  $('recursive').checked = Boolean(settings.recursive);
  $('showThumbs').checked = Boolean(settings.thumbnails);
  $('setRecursive').checked = Boolean(settings.recursive);
  $('setThumbs').checked = Boolean(settings.thumbnails);

  if (settings.lastSource) $('sourcePath').value = settings.lastSource;
  if (settings.lastTarget) $('targetPath').value = settings.lastTarget;
  if (settings.lastMode) $('opMode').value = settings.lastMode;
  state.mode = $('opMode').value;
  state.scanRoot = settings.lastSource || '';

  const paths = await invoke('app_paths');
  $('dataDir').textContent = paths.dataDir || '-';
  $('aboutCatalog').textContent = paths.catalogPath || '-';
  $('aboutThumbs').textContent = paths.thumbDir || '-';
  $('aboutRulesPath').textContent = paths.rulesPath || '-';
  $('rulesPath').textContent = paths.rulesPath || '';

  await Promise.all([loadRoots(), loadCacheStats()]);
  refreshHud();
}

async function loadRoots() {
  const box = $('rootsList');
  if (!box) return;
  try {
    const roots = await invoke('library_roots');
    if (!roots.length) {
      box.innerHTML =
        '<div class="panel-note">还没有库根。去整理台「01 导入」扫描一个文件夹即可。</div>';
      return;
    }
    box.innerHTML = roots
      .map(
        (root) => `<div class="root-row">
          <span class="root-path" title="${esc(root.path)}">${esc(root.path)}</span>
          <span class="root-count">${root.count} 项</span>
          <button class="link-btn" data-remove="${root.id}">移除</button>
        </div>`
      )
      .join('');
  } catch (error) {
    box.innerHTML = `<div class="panel-note">${esc(String(error))}</div>`;
  }
}

async function loadCacheStats() {
  const box = $('cacheSummary');
  if (!box) return;
  try {
    const [count, size] = await invoke('thumb_stats');
    box.innerHTML = `<span>缩略图 <b>${count}</b> 个</span><span>占用 <b>${esc(bytes(size))}</b></span>`;
  } catch {
    box.innerHTML = '<span>缓存统计不可用</span>';
  }
}

async function saveSettings() {
  const next = await saveSettingsPartial({
    lastSource: $('sourcePath').value.trim(),
    lastTarget: $('targetPath').value.trim(),
    lastMode: $('opMode').value,
    recursive: $('recursive').checked,
    thumbnails: $('showThumbs').checked,
  });

  $('setRecursive').checked = next.recursive;
  $('setThumbs').checked = next.thumbnails;
  toast('设置已保存', 'ok');
}

function bind() {
  $('btnSaveSettings').onclick = guard(saveSettings);

  $('btnDefaultApps').onclick = guard(async () => {
    await invoke('open_default_apps_settings');
  });

  $('btnClearCache').onclick = guard(async () => {
    const removed = await invoke('clear_cache');
    state.thumbCache.clear();
    await loadCacheStats();
    toast(`已清空 ${removed} 个缩略图缓存文件`, 'ok');
  });

  $('btnGcThumbs').onclick = guard(async () => {
    const removed = await invoke('thumb_gc', { maxBytes: 2 * 1024 * 1024 * 1024 });
    await loadCacheStats();
    toast(removed ? `已清理 ${removed} 个缓存文件` : '缓存未超过 2 GB', 'ok');
  });

  $('rootsList').addEventListener('click', async (event) => {
    const btn = event.target.closest('[data-remove]');
    if (!btn) return;
    const ok = await confirmBox(
      '移除库根',
      '只删除这个目录的索引（收藏与相册成员会一并消失），不会动磁盘上的文件。',
      '确认移除'
    );
    if (!ok) return;
    try {
      await invoke('library_remove_root', { id: Number(btn.dataset.remove) });
      await loadRoots();
      await refreshLibrary();
      toast('库根已移除', 'ok');
    } catch (error) {
      toast(String(error), 'err');
    }
  });

  $('setRecursive').onchange = () => {
    $('recursive').checked = $('setRecursive').checked;
  };

  $('setThumbs').onchange = () => {
    $('showThumbs').checked = $('setThumbs').checked;
  };
}

export function initSettings() {
  renderThemes(currentTheme());
  bind();
}

function renderThemes(activeId = 'dark') {
  const box = $('themeGrid');
  if (!box) return;
  const active = themeById(activeId);
  box.innerHTML = THEMES.map(
    (theme) => `<button class="theme-card ${theme.id === active.id ? 'is-active' : ''}" data-theme-id="${theme.id}">
      <span class="theme-swatch">${theme.swatches
        .map((color) => `<i style="background:${color}"></i>`)
        .join('')}</span>
      <span class="theme-meta">
        <span class="theme-name">${theme.name}</span>
        <span class="theme-desc">${theme.desc}</span>
      </span>
    </button>`
  ).join('');

  box.onclick = async (event) => {
    const btn = event.target.closest('[data-theme-id]');
    if (!btn) return;
    const id = btn.dataset.themeId;
    const theme = applyTheme(id);
    renderThemes(id);
    toast(`已切换到「${theme.name}」`, 'ok');
    try {
      await saveSettingsPartial({ theme: id });
    } catch (error) {
      toast(String(error), 'err');
    }
  };
}
