/* main.js — 启动、外壳事件、初始化顺序
 *
 * 初始化原则：每一步独立容错，单点失败不影响其余部分，界面永远能进入。
 */

import { $, esc } from './core/dom.js';
import { hasTauri, invoke, listen } from './core/api.js';
import { setDeskStep, showView } from './core/router.js';
import { toast } from './ui/toast.js';
import { dismissLoader } from './ui/loader.js';
import { refreshHud } from './ui/hud.js';
import { initDesk, loadRules, loadUndo, refreshButtons } from './views/desk.js';
import { initSettings, loadSettings } from './views/settings.js';
import { initGallery } from './views/gallery.js';
import { initViewer, openLooseViewer, openViewer } from './views/viewer.js';
import { initAlbums } from './views/albums.js';
import { initImport } from './views/import.js';
import { initEditor } from './views/editor.js';

let openChain = Promise.resolve();

async function openPathInViewer(path) {
  try {
    const target = await invoke('open_file_path', { path });
    if (!target?.id) return;
    if (target.loose) await openLooseViewer(target.id);
    else await openViewer(target.id);
  } catch (error) {
    toast(`无法打开 ${path}：${String(error)}`, 'err');
  }
}

/** 后端队列里的「外部打开」请求：冷启动参数与单实例转发都走这一条路 */
function pumpOpenRequests() {
  openChain = openChain
    .then(async () => {
      const paths = await invoke('take_open_requests');
      if (!Array.isArray(paths)) return;
      for (const path of paths) await openPathInViewer(path);
    })
    .catch((error) => console.error('open requests', error));
  return openChain;
}

function bindShell() {
  $('nav').addEventListener('click', (event) => {
    const btn = event.target.closest('.nav-item');
    if (btn) showView(btn.dataset.view);
  });

  $('deskRail').addEventListener('click', (event) => {
    const btn = event.target.closest('.desk-step');
    if (btn) setDeskStep(btn.dataset.step);
  });
}

async function boot() {
  bindShell();
  initGallery();
  initViewer();
  initAlbums();
  initImport();
  initEditor();
  initDesk();
  initSettings();

  showView('gallery');
  refreshHud();
  refreshButtons();

  if (hasTauri()) {
    try {
      await listen('open-file', () => {
        pumpOpenRequests();
      });
    } catch (error) {
      console.error('listen open-file', error);
    }
  }

  // 兜底：任何一步卡住都不让幕布挡住界面
  const fallback = window.setTimeout(() => dismissLoader(0), 4000);

  if (!hasTauri()) {
    toast('未检测到应用桥接：请通过 Camera G 应用启动界面。', 'err');
    window.clearTimeout(fallback);
    dismissLoader(0);
    return;
  }

  try {
    const version = await invoke('get_app_version');
    $('aboutVersion').textContent = `v${version}`;
  } catch (e) {
    console.error('get_app_version', e);
  }

  try {
    const vars = await invoke('template_variables');
    $('varBody').innerHTML = vars
      .map((v) => `<tr><td><code>${esc(v.token)}</code></td><td>${esc(v.desc)}</td></tr>`)
      .join('');
  } catch (e) {
    console.error('template_variables', e);
  }

  for (const [label, fn] of [
    ['加载策略', loadRules],
    ['加载设置', loadSettings],
    ['加载撤销记录', loadUndo],
  ]) {
    try {
      await fn();
    } catch (e) {
      console.error(label, e);
      toast(`${label}失败：${e}`, 'err');
    }
  }

  refreshButtons();
  window.clearTimeout(fallback);
  dismissLoader();
  await pumpOpenRequests();
}

window.addEventListener('DOMContentLoaded', boot);
