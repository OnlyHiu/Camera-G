/* views/import.js — 独立导入页：多文件夹入库
 *
 * 只建索引、不动文件。与整理台的源目录完全独立（那边用 sourcePath，这里用文件夹列表）。
 */

import { $, esc } from '../core/dom.js';
import { invoke, listen, pickDirectory } from '../core/api.js';
import { state } from '../core/store.js';
import { toast } from '../ui/toast.js';
import { confirmBox } from '../ui/dialog.js';
import { refreshHud } from '../ui/hud.js';
import { setContext } from '../core/router.js';
import { refresh as refreshLibrary } from '../data/library.js';
import { saveSettingsPartial } from './settings.js';

let busy = false;

export function initImport() {
  $('btnImportAdd').onclick = guard(addFolder);
  $('btnImportStart').onclick = guard(startImport);
  $('importList').addEventListener('click', guard(onListClick));

  document.addEventListener('viewchange', (event) => {
    if (event.detail.view === 'import') loadImport();
  });

  bindProgress();
}

function guard(fn) {
  return async (...args) => {
    try {
      return await fn(...args);
    } catch (error) {
      toast(String(error), 'err');
    }
  };
}

export async function loadImport() {
  try {
    const settings = await invoke('get_settings');
    state.settings = settings;
    state.importPaths = Array.isArray(settings.importPaths) ? settings.importPaths.slice() : [];
    state.importRoots = await invoke('library_roots');
    render();
  } catch (error) {
    toast(String(error), 'err');
  }
}

function paths() {
  const rows = [];
  const seen = new Set();

  for (const root of state.importRoots || []) {
    const key = normalize(root.path);
    if (seen.has(key)) continue;
    seen.add(key);
    rows.push({ path: root.path, rootId: root.id, count: root.count, pending: false });
  }

  for (const path of state.importPaths || []) {
    const key = normalize(path);
    if (seen.has(key)) continue;
    seen.add(key);
    rows.push({ path, rootId: null, count: 0, pending: true });
  }

  return rows;
}

function normalize(path) {
  return String(path || '').replace(/[\\/]+$/, '').toLowerCase();
}

function render() {
  const box = $('importList');
  const rows = paths();

  if (!rows.length) {
    box.innerHTML =
      '<div class="panel-note">还没有文件夹。点「添加文件夹」加入一个或多个目录，再开始导入。</div>';
  } else {
    box.innerHTML = rows
      .map(
        (row) => `<div class="import-row" data-path="${esc(row.path)}">
          <span class="import-path" title="${esc(row.path)}">${esc(row.path)}</span>
          <span class="import-state ${row.pending ? 'is-pending' : ''}">${
            row.pending ? '待导入' : `已入库 ${row.count} 项`
          }</span>
          <button class="link-btn" data-remove="${esc(row.path)}">移除</button>
        </div>`
      )
      .join('');
  }

  const total = (state.importRoots || []).reduce((sum, root) => sum + root.count, 0);
  const summary = $('importSummary');
  if (!busy) {
    summary.textContent = state.importRoots?.length
      ? `相册库现有 ${state.importRoots.length} 个文件夹，共 ${total.toLocaleString('en-US')} 项`
      : '相册库还是空的';
  }

  refreshButtons();
}

function refreshButtons() {
  $('btnImportAdd').disabled = busy;
  $('btnImportStart').disabled = busy || paths().length === 0;
}

async function addFolder() {
  const picked = await pickDirectory('选择要导入的文件夹');
  if (!picked) return;

  const key = normalize(picked);
  if (paths().some((row) => normalize(row.path) === key)) {
    toast('这个文件夹已经在列表里了');
    return;
  }

  state.importPaths = [...(state.importPaths || []), picked];
  await persist();
  render();
  toast('已加入导入列表');
}

async function onListClick(event) {
  const btn = event.target.closest('[data-remove]');
  if (!btn || busy) return;
  const path = btn.dataset.remove;
  const row = paths().find((entry) => normalize(entry.path) === normalize(path));
  if (!row) return;

  if (row.rootId) {
    const ok = await confirmBox(
      '从相册库移除',
      `「${esc(path)}」的索引会被删除（收藏与相册成员会一并消失），磁盘上的文件不受影响。`,
      '确认移除'
    );
    if (!ok) return;
    await invoke('library_remove_root', { id: row.rootId });
    await refreshLibrary();
  }

  state.importPaths = (state.importPaths || []).filter(
    (entry) => normalize(entry) !== normalize(path)
  );
  await persist();
  state.importRoots = await invoke('library_roots');
  render();
  refreshHud();
  toast('已从列表移除', 'ok');
}

async function startImport() {
  const rows = paths();
  if (!rows.length) throw new Error('先添加至少一个文件夹');

  busy = true;
  refreshButtons();

  const recursive = $('importRecursive').checked;
  const card = $('importProgressCard');
  card.classList.remove('hidden');
  $('importBar').style.width = '0%';
  $('importProgressPct').textContent = '0%';

  let scanned = 0;
  let folders = 0;

  try {
    for (let i = 0; i < rows.length; i += 1) {
      const path = rows[i].path;
      $('importProgressText').textContent = `正在导入 ${i + 1}/${rows.length} · ${path}`;
      const res = await invoke('scan_folder', { path, recursive, limit: 1 });
      scanned += res.total;
      folders += 1;
      $('importBar').style.width = `${Math.round(((i + 1) / rows.length) * 100)}%`;
      $('importProgressPct').textContent = `${Math.round(((i + 1) / rows.length) * 100)}%`;
    }

    $('importProgressText').textContent = `完成：${folders} 个文件夹，共 ${scanned} 项`;
    $('importSummary').textContent = `本次导入 ${folders} 个文件夹 · 共扫描 ${scanned.toLocaleString(
      'en-US'
    )} 项`;

    state.importPaths = [];
    await persist();
    await refreshLibrary();
    state.importRoots = await invoke('library_roots');
    refreshHud();
    render();
    setContext(`导入 · ${state.importRoots.length} 个文件夹`);
    toast(`导入完成：${folders} 个文件夹`, 'ok');
  } finally {
    busy = false;
    refreshButtons();
    setTimeout(() => card.classList.add('hidden'), 1200);
  }
}

async function persist() {
  try {
    const settings = await saveSettingsPartial({ importPaths: state.importPaths || [] });
    state.settings = settings;
  } catch (error) {
    toast(String(error), 'err');
  }
}

function bindProgress() {
  if (!listen) return;
  listen('scan-progress', (event) => {
    if (state.view !== 'import' || !busy) return;
    const { current, total, currentFile } = event.payload;
    const pct = total ? Math.round((current / total) * 100) : 0;
    $('importProgressPct').textContent = `${pct}%`;
    $('importProgressText').textContent = total
      ? `解析中 ${current}/${total}${currentFile ? ' · ' + currentFile : ''}`
      : '未发现文件';
  }).catch((e) => console.error('listen scan-progress (import)', e));
}
