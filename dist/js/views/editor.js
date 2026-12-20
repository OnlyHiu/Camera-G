/* views/editor.js — 图片编辑页：左侧工具 / 中央画布 / 右侧参数 */

import { $, esc } from '../core/dom.js';
import { invoke, pickDirectory } from '../core/api.js';
import { state } from '../core/store.js';
import { toast } from '../ui/toast.js';
import { showView, setContext } from '../core/router.js';
import { refresh as refreshLibrary } from '../data/library.js';
import { EditorGL } from '../editor/gl.js';
import { CurveEditor } from '../editor/curves.js';
import { editUrl, thumbUrl, fetchImage } from '../data/thumbs.js';
import {
  defaultParams,
  cloneParams,
  applyPreset,
  normalizeCurve,
  HSL_LABELS,
  hslCss,
} from '../editor/params.js';
import { PRESETS, GROUPS, GROUP_LABELS, presetById } from '../editor/presets.js';
import { computeHistogram, drawHistogram, histogramAt } from '../editor/histogram.js';

const ed = {
  assetId: '',
  asset: null,
  params: defaultParams(),
  gl: null,
  image: null,
  curve: null,
  tab: 'presets',
  tool: '',
  compare: 'off',
  slider: 0.5,
  holdingOriginal: false,
  holdSource: '',
  holdPointerId: null,
  compareMenuOpen: false,
  cropBox: null,
  cropActive: false,
  history: [],
  historyIndex: -1,
  saveTimer: null,
  saving: false,
  dirty: false,
  exporting: false,
  presetCache: null,
  initialParams: null,
  initialHash: '',
  closing: false,
};

const COMPARE_MODES = ['off', 'side', 'stack', 'wipe'];
const COMPARE_LABELS = {
  off: '仅看调整后',
  side: '左右并排',
  stack: '上下并排',
  wipe: '滑动分割线',
};

const TAB_LIST = [
  ['presets', '预设'],
  ['basic', '基础'],
  ['color', '颜色'],
  ['curves', '曲线'],
  ['hsl', 'HSL'],
  ['effects', '效果'],
  ['geometry', '几何'],
  ['history', '历史'],
];

const SLIDERS = {
  basic: [
    ['exposure', '曝光', -5, 5, 0.01],
    ['contrast', '对比', -100, 100, 1],
    ['highlights', '高光', -100, 100, 1],
    ['shadows', '阴影', -100, 100, 1],
    ['whites', '白色', -100, 100, 1],
    ['blacks', '黑色', -100, 100, 1],
    ['brightness', '亮度', -100, 100, 1],
  ],
  color: [
    ['saturation', '饱和度', -100, 100, 1],
    ['vibrance', '自然饱和度', -100, 100, 1],
    ['temperature', '色温', -100, 100, 1],
    ['tint', '色调', -100, 100, 1],
    ['hue', '色相旋转', -180, 180, 1],
  ],
  effects: [
    ['dehaze', '去雾', -100, 100, 1],
    ['clarity', '清晰度', -100, 100, 1],
    ['sharpen', '锐化', 0, 100, 1],
    ['noiseReduction', '降噪', 0, 100, 1],
    ['grain', '颗粒', 0, 100, 1],
    ['vignette', '暗角', -100, 100, 1],
    ['halation', '光晕', 0, 100, 1],
  ],
};

let bound = false;

export function initEditor() {
  if (bound) return;
  bound = true;

  $('editorBack').onclick = () => closeEditor();
  $('editorUndo').onclick = () => undo();
  $('editorRedo').onclick = () => redo();
  $('editorReset').onclick = () => {
    const geometry = cloneParams(ed.params.geometry);
    ed.params = defaultParams();
    ed.params.geometry = geometry;
    pushHistory('重置参数');
    markDirty(null);
    renderTab();
  };
  $('editorExport').onclick = () => exportImage();
  $('editorPickDir').onclick = async () => {
    const dir = await pickDirectory('选择导出目录');
    if (dir) $('editorDir').value = dir;
  };

  buildTools();
  buildTabs();
  bindHoldOriginal();
  bindCompare();
  bindSliderDrag();
  bindCropDrag();

  window.addEventListener('resize', () => {
    if (state.view === 'editor') {
      render();
      ed.curve?.draw();
      updateToolHint();
    }
  });

  // 切主题后重画曲线（颜色来自主题，不重建 DOM）
  document.addEventListener('themechange', () => {
    if (state.view === 'editor') ed.curve?.draw();
  });

  document.addEventListener('keydown', (e) => {
    if (state.view !== 'editor') return;

    if (e.key === 'Escape' && ed.cropActive) {
      e.preventDefault();
      cancelCrop();
      return;
    }
    if (e.key === 'Enter' && ed.cropActive) {
      e.preventDefault();
      applyCrop();
      return;
    }
    if (e.key === 'Escape' && ed.compareMenuOpen) {
      e.preventDefault();
      closeCompareMenu();
      return;
    }

    const mod = e.ctrlKey || e.metaKey;
    if (mod && e.code === 'KeyZ' && !e.shiftKey) {
      e.preventDefault();
      undo();
      return;
    }
    if (mod && (e.code === 'KeyY' || (e.code === 'KeyZ' && e.shiftKey))) {
      e.preventDefault();
      redo();
      return;
    }
    if (mod) return;

    if (e.code === 'KeyY' && !ed.cropActive && !isTypingTarget(e.target)) {
      // 与 Lightroom Classic 一致：Y 左右 / Alt+Y 上下 / Shift+Y 分割线
      e.preventDefault();
      if (e.shiftKey && !e.altKey) setCompare(ed.compare === 'wipe' ? 'off' : 'wipe');
      else if (e.altKey && !e.shiftKey) setCompare(ed.compare === 'stack' ? 'off' : 'stack');
      else if (!e.altKey && !e.shiftKey) setCompare(ed.compare === 'side' ? 'off' : 'side');
      return;
    }

    if (e.code === 'Backslash' && !e.altKey && !e.cropActive && !isTypingTarget(e.target)) {
      e.preventDefault();
      if (!e.repeat) startHoldOriginal('key');
      return;
    }

    if (e.key === 'Escape') {
      if (ed.compare !== 'off') {
        e.preventDefault();
        setCompare('off');
        return;
      }
      releaseOriginal();
      closeEditor();
    }
  });

  document.addEventListener('keyup', (e) => {
    if (state.view !== 'editor') return;
    if (e.code === 'Backslash' && ed.holdSource === 'key') releaseOriginal('key');
  });

  window.addEventListener('blur', () => {
    if (state.view !== 'editor') return;
    releaseOriginal();
    closeCompareMenu();
  });
  document.addEventListener('visibilitychange', () => {
    if (document.hidden) releaseOriginal();
  });
}

function buildTools() {
  const box = $('editorTools');
  const tools = [
    ['crop', '裁剪'],
    ['rotate', '旋转'],
    ['compare', '对比'],
  ];
  box.innerHTML = tools
    .map(
      ([key, label]) =>
        key === 'compare'
          ? `<button class="editor-tool" data-tool="compare" title="对比视图" aria-haspopup="menu" aria-expanded="false"><span>${label}</span></button>`
          : `<button class="editor-tool" data-tool="${key}" title="${label}"><span>${label}</span></button>`
    )
    .join('');
  box.onclick = (event) => {
    const btn = event.target.closest('[data-tool]');
    if (!btn) return;
    const tool = btn.dataset.tool;
    // 与 Photoshop 一致：裁剪中切换工具 = 应用裁剪；Esc 才是取消
    if (tool !== 'crop' && ed.cropActive) applyCrop();
    if (tool === 'crop') toggleCrop();
    else if (tool === 'rotate') {
      ed.tab = 'geometry';
      renderTabs();
      renderTab();
    } else if (tool === 'compare') toggleCompareMenu();
  };
}

function isTypingTarget(target) {
  const el = target instanceof Element ? target : null;
  if (!el) return false;
  const field = el.closest('input, textarea, select, [contenteditable="true"]');
  if (!field) return false;
  if (field.tagName === 'INPUT') {
    if (field.readOnly || field.disabled) return false;
    const type = (field.getAttribute('type') || 'text').toLowerCase();
    return !['range', 'checkbox', 'radio', 'button', 'submit', 'reset'].includes(type);
  }
  return !field.disabled;
}

function updateToolHint() {
  const hint = $('editorHint');
  let text = '按住图片看原图';
  if (ed.cropActive) text = '拖动四角裁剪；Enter 应用，Esc 取消';
  else if (ed.holdingOriginal) text = '原图 · 松开回到调整后';
  else if (ed.compare === 'side') text = '原图在左，调整后在右 · Esc 退出对比';
  else if (ed.compare === 'stack') text = '原图在上，调整后在下 · Esc 退出对比';
  else if (ed.compare === 'wipe') text = '拖动分割线 · Esc 退出对比';
  hint.textContent = text;
  hint.classList.toggle('is-emphasis', ed.holdingOriginal);
  const stage = $('editorStage');
  stage.classList.toggle('is-cropping', ed.cropActive);
  // 裁剪条会随窗口宽度换行，提示语要按它的实际高度让位
  if (ed.cropActive) {
    const bar = $('cropBar');
    if (bar) stage.style.setProperty('--crop-bar-h', `${bar.offsetHeight}px`);
  }
}

function buildTabs() {
  $('editorTabs').innerHTML = TAB_LIST.map(
    ([key, label]) => `<button class="editor-tab" data-tab="${key}">${label}</button>`
  ).join('');
  $('editorTabs').onclick = (event) => {
    const btn = event.target.closest('[data-tab]');
    if (!btn) return;
    ed.tab = btn.dataset.tab;
    renderTabs();
    renderTab();
  };
  renderTabs();
}

function renderTabs() {
  $('editorTabs').querySelectorAll('[data-tab]').forEach((btn) => {
    btn.classList.toggle('is-active', btn.dataset.tab === ed.tab);
  });
}

export async function openEditor(asset) {
  if (!asset) return;
  ed.asset = asset;
  ed.assetId = asset.id;
  ed.tab = 'presets';
  resetCompareState();
  ed.cropActive = false;
  ed.cropBox = null;
  ed.history = [];
  ed.historyIndex = -1;
  ed.presetCache = null;
  $('editorCrop').classList.add('hidden');
  $('cropBar')?.remove();
  $('editorStage').classList.remove('is-cropping');
  $('editorName').textContent = asset.fileName;
  $('editorDir').value = '';
  $('editorState').textContent = '载入中';

  setContext(`编辑 · ${asset.fileName}`);
  showView('editor');

  try {
    const res = await invoke('edit_get', { id: asset.id });
    ed.params = normalizeIncoming(res.params);
    ed.savedHash = res.hash || '';
    ed.initialParams = cloneParams(ed.params);
    ed.initialHash = res.hash || '';
    ed.closing = false;

    if (!ed.gl) ed.gl = new EditorGL($('editorCanvas'));

    await loadImage();
    pushHistory('打开');
    render();
    renderTab();
    renderTabs();
    updateToolHint();
    updateTopState();
    updateCompare();
  } catch (error) {
    toast(String(error), 'err');
    $('editorState').textContent = '载入失败';
  }
}

function normalizeIncoming(params) {
  const base = defaultParams();
  if (!params || typeof params !== 'object') return base;
  return {
    ...base,
    ...params,
    geometry: { ...base.geometry, ...(params.geometry || {}) },
    basic: { ...base.basic, ...(params.basic || {}) },
    color: {
      ...base.color,
      ...(params.color || {}),
      balance: { ...base.color.balance, ...(params.color?.balance || {}) },
    },
    curves: { ...base.curves, ...(params.curves || {}) },
    hsl: { ...base.hsl, ...(params.hsl || {}) },
    effects: { ...base.effects, ...(params.effects || {}) },
    preset: { ...base.preset, ...(params.preset || {}) },
  };
}

async function loadImage() {
  const url = editUrl(ed.asset, { raw: true, version: `${ed.asset.mtime || 0}` });

  let loaded;
  try {
    loaded = await fetchImage(url);
  } catch {
    // 2560 不可用时退回 1600 缩略图，至少保证能进编辑页
    loaded = await fetchImage(thumbUrl(ed.asset, 1600));
    toast('2560 预览不可用，已退回 1600 预览', 'warn');
  }

  if (ed.originalUrl) URL.revokeObjectURL(ed.originalUrl);
  ed.originalUrl = loaded.objectUrl;
  ed.image = loaded.bitmap;
  ed.gl.setImage(loaded.bitmap);
  $('editorOriginal').src = loaded.objectUrl;
}

function render() {
  if (!ed.gl) return;
  try {
    ed.gl.render(ed.params);
  } catch (error) {
    toast(String(error), 'err');
    return;
  }
  const { w, h } = ed.gl.outSize ? { w: ed.gl.outSize[0], h: ed.gl.outSize[1] } : { w: 0, h: 0 };
  $('editorDims').textContent = `${w} × ${h} · 预览`;
  positionStage();
}

function positionStage() {
  const stage = $('editorStage');
  const canvas = $('editorCanvas');
  if (!canvas.width) return;
  const aspect = canvas.width / canvas.height;
  const rect = stage.getBoundingClientRect();
  const pad = 48;
  const gap = 28;
  const mode = ed.compare;
  let maxW = Math.max(120, rect.width - pad);
  let maxH = Math.max(120, rect.height - pad);
  // 并排对比时每张各占一半，中间留出间隙；卷帘仍用整张图的尺寸
  if (mode === 'side') maxW = Math.max(80, (maxW - gap) / 2);
  else if (mode === 'stack') maxH = Math.max(80, (maxH - gap) / 2);
  let w = maxW;
  let h = w / aspect;
  if (h > maxH) {
    h = maxH;
    w = h * aspect;
  }
  w = Math.max(1, Math.round(w));
  h = Math.max(1, Math.round(h));
  const dx = mode === 'side' ? (w + gap) / 2 : 0;
  const dy = mode === 'stack' ? (h + gap) / 2 : 0;
  canvas.style.width = `${w}px`;
  canvas.style.height = `${h}px`;
  canvas.style.transform = dx ? `translateX(${dx}px)` : dy ? `translateY(${dy}px)` : 'none';
  const img = $('editorOriginal');
  img.style.width = `${w}px`;
  img.style.height = `${h}px`;
  img.style.transform = dx ? `translateX(${-dx}px)` : dy ? `translateY(${-dy}px)` : 'none';
  const crop = $('editorCrop');
  crop.style.width = `${w}px`;
  crop.style.height = `${h}px`;
  layoutCompare();
}

function getPath(obj, path) {
  return path.split('.').reduce((acc, key) => (acc == null ? acc : acc[key]), obj);
}

function setPath(obj, path, value) {
  const keys = path.split('.');
  let cur = obj;
  for (let i = 0; i < keys.length - 1; i += 1) {
    cur = cur[keys[i]];
  }
  cur[keys[keys.length - 1]] = value;
}

let renderFrame = 0;

function scheduleRender() {
  if (renderFrame) return;
  renderFrame = requestAnimationFrame(() => {
    renderFrame = 0;
    render();
  });
}

function markDirty(label, preview = false) {
  if (label) pushHistory(label);
  if (preview) scheduleRender();
  else render();
  if (!preview) scheduleSave();
  updateTopState();
}

function updateTopState() {
  $('editorState').textContent = ed.saving ? '保存中…' : ed.dirty ? '未保存' : '已保存';
  $('editorUndo').disabled = ed.historyIndex <= 0;
  $('editorRedo').disabled = ed.historyIndex >= ed.history.length - 1;
}

function pushHistory(label) {
  const snapshot = { label, params: cloneParams(ed.params) };
  const last = ed.history[ed.historyIndex];
  if (last && JSON.stringify(last.params) === JSON.stringify(snapshot.params)) return;
  ed.history = ed.history.slice(0, ed.historyIndex + 1);
  ed.history.push(snapshot);
  if (ed.history.length > 80) ed.history.shift();
  ed.historyIndex = ed.history.length - 1;
  updateTopState();
}

function undo() {
  if (ed.historyIndex <= 0) return;
  ed.historyIndex -= 1;
  ed.params = cloneParams(ed.history[ed.historyIndex].params);
  render();
  renderTab();
  ed.dirty = true;
  scheduleSave();
  updateTopState();
}

function redo() {
  if (ed.historyIndex >= ed.history.length - 1) return;
  ed.historyIndex += 1;
  ed.params = cloneParams(ed.history[ed.historyIndex].params);
  render();
  renderTab();
  ed.dirty = true;
  scheduleSave();
  updateTopState();
}

function scheduleSave() {
  ed.dirty = true;
  clearTimeout(ed.saveTimer);
  ed.saveTimer = setTimeout(() => saveNow(), 500);
}

async function saveNow() {
  if (!ed.assetId || ed.saving) return;
  ed.saving = true;
  updateTopState();
  try {
    const hash = await invoke('edit_save', { id: ed.assetId, params: cloneParams(ed.params) });
    ed.savedHash = hash;
    ed.dirty = false;
    if (ed.asset) ed.asset.editHash = hash;
  } catch (error) {
    toast(String(error), 'err');
  } finally {
    ed.saving = false;
    updateTopState();
  }
}

async function closeEditor() {
  if (ed.closing) return;
  ed.closing = true;
  try {
    clearTimeout(ed.saveTimer);
    if (ed.dirty) await saveNow();

    if (changedSinceOpen()) {
      const choice = await askSaveExit();
      if (choice === 'cancel') return;

      if (choice === 'save') {
        const dir = await pickDirectory('选择保存位置');
        if (!dir) return;
        try {
          await saveNow();
          const res = await invoke('edit_export', {
            id: ed.assetId,
            params: cloneParams(ed.params),
            options: { format: 'jpg', quality: 92, dir, suffix: '_edit' },
          });
          toast(`已保存副本：${res.path}`, 'ok');
        } catch (error) {
          toast(String(error), 'err');
          return;
        }
      } else {
        // 不保存：清空本次调整，恢复打开时的状态
        if (ed.initialHash) {
          ed.params = cloneParams(ed.initialParams);
          await saveNow();
        } else {
          await invoke('edit_reset', { id: ed.assetId });
          ed.params = defaultParams();
          ed.savedHash = '';
          if (ed.asset) ed.asset.editHash = '';
        }
        toast('已放弃本次调整', 'ok');
      }
    }

    if (ed.asset) ed.asset.editHash = ed.savedHash || '';
    if (ed.originalUrl) {
      URL.revokeObjectURL(ed.originalUrl);
      ed.originalUrl = '';
    }
    resetCompareState();
    await refreshLibrary();
    showView('gallery');
    setContext('相册');
  } finally {
    ed.closing = false;
  }
}

function changedSinceOpen() {
  if (!ed.initialParams) return false;
  return JSON.stringify(ed.params) !== JSON.stringify(ed.initialParams);
}

/** 退出确认：保存（导出副本，选择路径）/ 不保存（清空调整）/ 取消 */
function askSaveExit() {
  return new Promise((resolve) => {
    const layer = document.createElement('div');
    layer.className = 'modal';
    layer.innerHTML = `
      <div class="modal-box" role="dialog" aria-modal="true" aria-labelledby="exitSaveTitle">
        <h3 class="modal-title" id="exitSaveTitle">保存这次调整？</h3>
        <div class="modal-body">
          <p>「保存」会导出副本，并让你选择保存位置；「不保存」会清空本次调整，照片回到编辑前的状态。</p>
        </div>
        <div class="modal-foot">
          <button class="pill" data-act="cancel">取消</button>
          <button class="pill" data-act="discard">不保存</button>
          <button class="pill pill-primary" data-act="save">保存…</button>
        </div>
      </div>`;
    document.body.appendChild(layer);

    const done = (value) => {
      layer.remove();
      document.removeEventListener('keydown', onKey);
      resolve(value);
    };
    const onKey = (event) => {
      if (event.key === 'Escape') done('cancel');
    };
    layer.addEventListener('click', (event) => {
      if (event.target === layer) done('cancel');
    });
    layer.querySelector('[data-act="cancel"]').onclick = () => done('cancel');
    layer.querySelector('[data-act="discard"]').onclick = () => done('discard');
    layer.querySelector('[data-act="save"]').onclick = () => done('save');
    document.addEventListener('keydown', onKey);
  });
}

function renderTab() {
  const box = $('editorPanels');
  box.innerHTML = '';
  if (ed.tab === 'presets') renderPresets(box);
  else if (ed.tab === 'basic' || ed.tab === 'color' || ed.tab === 'effects') {
    renderSliders(box, SLIDERS[ed.tab], ed.tab);
  } else if (ed.tab === 'curves') renderCurves(box);
  else if (ed.tab === 'hsl') renderHsl(box);
  else if (ed.tab === 'geometry') renderGeometry(box);
  else if (ed.tab === 'history') renderHistory(box);
  renderTabs();
}

function sliderRow(parent, label, path, min, max, step) {
  const wrap = document.createElement('div');
  wrap.className = 'slider-row';
  const value = getPath(ed.params, path);
  wrap.innerHTML = `
    <div class="slider-head">
      <span class="slider-label">${esc(label)}</span>
      <span class="slider-value">${formatValue(value, step)}</span>
    </div>
    <input class="slider" type="range" min="${min}" max="${max}" step="${step}" value="${value}" />`;

  const range = wrap.querySelector('.slider');
  const number = wrap.querySelector('.slider-value');
  range.oninput = () => {
    const v = Number(range.value);
    number.textContent = formatValue(v, step);
    setPath(ed.params, path, v);
    markDirty(null, true);
  };
  range.onchange = () => {
    setPath(ed.params, path, Number(range.value));
    pushHistory(label);
    scheduleSave();
  };
  wrap.addEventListener('dblclick', () => {
    range.value = 0;
    number.textContent = formatValue(0, step);
    setPath(ed.params, path, 0);
    pushHistory(`${label} 归零`);
    markDirty(null);
  });
  parent.appendChild(wrap);
}

function formatValue(value, step) {
  const v = Number(value) || 0;
  return step < 1 ? v.toFixed(2) : String(Math.round(v));
}

function renderSliders(box, defs, group) {
  defs.forEach(([key, label, min, max, step]) => {
    sliderRow(box, label, `${group}.${key}`, min, max, step);
  });
  if (group === 'color') renderBalance(box);
}

function renderBalance(box) {
  const title = document.createElement('p');
  title.className = 'panel-subtitle';
  title.textContent = '分离色调';
  box.appendChild(title);
  const zones = [
    ['shadows', '阴影'],
    ['midtones', '中间调'],
    ['highlights', '高光'],
  ];
  zones.forEach(([key, label]) => {
    const row = document.createElement('div');
    row.className = 'balance-row';
    row.innerHTML = `<span class="slider-label">${label}</span>`;
    ['R', 'G', 'B'].forEach((ch, i) => {
      const input = document.createElement('input');
      input.type = 'range';
      input.min = -100;
      input.max = 100;
      input.value = ed.params.color.balance[key][i];
      input.className = 'slider slider--mini';
      input.oninput = () => {
        ed.params.color.balance[key][i] = Number(input.value);
        markDirty(null, true);
      };
      input.onchange = () => {
        pushHistory(`分离色调 ${label} ${ch}`);
        scheduleSave();
      };
      row.appendChild(input);
    });
    box.appendChild(row);
  });
}

function renderCurves(box) {
  box.innerHTML = `
    <div class="curve-channels">
      <button data-ch="rgb" class="is-active">RGB</button>
      <button data-ch="r">R</button>
      <button data-ch="g">G</button>
      <button data-ch="b">B</button>
    </div>
    <canvas id="curvesCanvas" class="curves-canvas"></canvas>
    <p class="panel-note">拖动控制点；空白处点击加点；双击或右键删点。</p>`;
  const canvas = $('curvesCanvas');
  ed.curve = new CurveEditor(canvas, {
    getPoints: (channel) => ed.params.curves[channel] || [],
    onChange: (points, final) => {
      ed.params.curves[ed.curve.channel] = normalizeCurve(points);
      markDirty(final ? '调整曲线' : null, !final);
    },
  });
  ed.curve.setChannel('rgb');
  box.querySelectorAll('[data-ch]').forEach((btn) => {
    btn.onclick = () => {
      box.querySelectorAll('[data-ch]').forEach((b) => b.classList.toggle('is-active', b === btn));
      ed.curve.setChannel(btn.dataset.ch);
    };
  });
}

function renderHsl(box) {
  HSL_LABELS.forEach((label, index) => {
    const row = document.createElement('details');
    row.className = 'hsl-row';
    row.innerHTML = `<summary><span class="hsl-dot" style="background: hsl(${hslCss(index)})"></span>${label}</summary>`;
    ['色相', '饱和度', '明度'].forEach((name, i) => {
      const wrap = document.createElement('div');
      wrap.className = 'slider-row';
      const value = ed.params.hsl.bands[index][i];
      wrap.innerHTML = `
        <div class="slider-head"><span class="slider-label">${name}</span>
        <span class="slider-value">${Math.round(value)}</span></div>
        <input class="slider" type="range" min="-100" max="100" value="${value}" />`;
      const range = wrap.querySelector('.slider');
      const readout = wrap.querySelector('.slider-value');
      range.oninput = () => {
        readout.textContent = String(Math.round(Number(range.value)));
        ed.params.hsl.bands[index][i] = Number(range.value);
        markDirty(null, true);
      };
      range.onchange = () => {
        pushHistory(`HSL ${label}`);
        scheduleSave();
      };
      row.appendChild(wrap);
    });
    box.appendChild(row);
  });
}

function renderGeometry(box) {
  box.innerHTML = `
    <div class="geometry-actions">
      <button class="pill" data-rot="-90">左转 90°</button>
      <button class="pill" data-rot="90">右转 90°</button>
      <button class="pill" data-flip="h">水平翻转</button>
      <button class="pill" data-flip="v">垂直翻转</button>
    </div>`;
  box.querySelector('[data-rot="-90"]').onclick = () => {
    ed.params.geometry.rotate90 = (ed.params.geometry.rotate90 + 3) % 4;
    pushHistory('旋转 90°');
    markDirty(null);
  };
  box.querySelector('[data-rot="90"]').onclick = () => {
    ed.params.geometry.rotate90 = (ed.params.geometry.rotate90 + 1) % 4;
    pushHistory('旋转 90°');
    markDirty(null);
  };
  box.querySelector('[data-flip="h"]').onclick = () => {
    ed.params.geometry.flipH = !ed.params.geometry.flipH;
    pushHistory('水平翻转');
    markDirty(null);
  };
  box.querySelector('[data-flip="v"]').onclick = () => {
    ed.params.geometry.flipV = !ed.params.geometry.flipV;
    pushHistory('垂直翻转');
    markDirty(null);
  };

  sliderRow(box, '任意角', 'geometry.angle', -45, 45, 0.1);
  sliderRow(box, '水平透视', 'geometry.perspectiveH', -0.8, 0.8, 0.01);
  sliderRow(box, '垂直透视', 'geometry.perspectiveV', -0.8, 0.8, 0.01);

  const reset = document.createElement('button');
  reset.className = 'pill';
  reset.textContent = '重置裁剪';
  reset.onclick = () => {
    ed.params.geometry.crop = null;
    ed.cropBox = null;
    pushHistory('重置裁剪');
    markDirty(null);
    positionStage();
  };
  box.appendChild(reset);
}

function renderHistory(box) {
  box.innerHTML = ed.history
    .map(
      (item, i) =>
        `<button class="history-item ${i === ed.historyIndex ? 'is-active' : ''}" data-i="${i}">
          <span class="history-no">${String(i + 1).padStart(2, '0')}</span>
          <span>${esc(item.label || '调整')}</span>
        </button>`
    )
    .join('');
  box.onclick = (event) => {
    const btn = event.target.closest('[data-i]');
    if (!btn) return;
    ed.historyIndex = Number(btn.dataset.i);
    ed.params = cloneParams(ed.history[ed.historyIndex].params);
    render();
    renderTab();
    scheduleSave();
    updateTopState();
  };
}

function renderPresets(box) {
  const head = document.createElement('div');
  head.className = 'preset-head';
  head.innerHTML = `
    <label class="field grow"><span>强度</span>
      <input class="slider" id="presetIntensity" type="range" min="0" max="100" value="${Math.round(
        (ed.params.preset?.intensity || 0) * 100
      )}" /></label>
    <button class="pill" id="presetClear">取消预设</button>`;
  box.appendChild(head);

  const intensity = head.querySelector('#presetIntensity');
  intensity.oninput = () => {
    const preset = presetById(ed.params.preset?.id);
    if (!preset) return;
    const next = applyPreset(ed.params, preset, Number(intensity.value) / 100);
    ed.params = next;
    markDirty(null, true);
  };
  intensity.onchange = () => {
    pushHistory('预设强度');
    scheduleSave();
  };
  head.querySelector('#presetClear').onclick = () => {
    const preset = presetById(ed.params.preset?.id);
    if (!preset) return;
    // 取消预设 = 强度归零：回到恒等调色，几何保持不变
    ed.params = applyPreset(ed.params, preset, 0);
    ed.params.preset = { id: '', intensity: 0 };
    pushHistory('取消预设');
    updatePresetPanel(box);
    markDirty(null);
  };

  GROUPS.forEach((group) => {
    const title = document.createElement('p');
    title.className = 'panel-subtitle';
    title.textContent = GROUP_LABELS[group];
    box.appendChild(title);

    const grid = document.createElement('div');
    grid.className = 'preset-grid';
    PRESETS.filter((p) => p.group === group).forEach((preset) => {
      const btn = document.createElement('button');
      btn.className = `preset-card ${ed.params.preset?.id === preset.id ? 'is-active' : ''}`;
      btn.dataset.preset = preset.id;
      btn.innerHTML = `<span class="preset-thumb"></span><span class="preset-name">${esc(preset.name)}</span>`;
      btn.onclick = () => {
        ed.params = applyPreset(ed.params, preset, 1);
        pushHistory(`预设 ${preset.name}`);
        // 不重建面板：只切换选中态与强度回显，缩略图不重画，不会闪
        updatePresetPanel(box);
        markDirty(null);
      };
      grid.appendChild(btn);
    });
    box.appendChild(grid);
  });

  document.dispatchEvent(new CustomEvent('editor-presets'));
  requestThumbs();
}

let thumbTimer = null;

/** 原地更新预设面板的选中态与强度，不重建 DOM（避免整组缩略图闪一下） */
function updatePresetPanel(box) {
  const activeId = ed.params.preset?.id || '';
  box.querySelectorAll('.preset-card').forEach((card) => {
    card.classList.toggle('is-active', card.dataset.preset === activeId);
  });
  const slider = box.querySelector('#presetIntensity');
  if (slider) slider.value = String(Math.round((ed.params.preset?.intensity || 0) * 100));
}

function requestThumbs() {
  clearTimeout(thumbTimer);
  thumbTimer = setTimeout(() => {
    if (!ed.gl) return;
    // 缩略图只跟“图片 + 几何”有关，同一张图重复进预设页直接复用，不重渲
    const key = `${ed.assetId}|${JSON.stringify(ed.params.geometry)}`;
    if (!ed.presetCache || ed.presetCache.key !== key) {
      ed.presetCache = { key, items: new Map() };
    }

    const cards = [...document.querySelectorAll('.preset-card')];
    cards.forEach((card, index) => {
      const preset = PRESETS[index];
      if (!preset) return;
      let canvas = ed.presetCache.items.get(preset.id);
      if (!canvas) {
        try {
          canvas = ed.gl.renderCanvas(applyPreset(ed.params, preset, 1), 150);
          ed.presetCache.items.set(preset.id, canvas);
        } catch {
          return;
        }
      }
      const box = card.querySelector('.preset-thumb');
      if (!box || box.firstChild === canvas) return;
      box.innerHTML = '';
      canvas.style.width = '100%';
      canvas.style.height = '100%';
      box.appendChild(canvas);
    });
  }, 120);
}

/* ---------------- 对比 ---------------- */

function resetCompareState() {
  ed.compare = 'off';
  ed.slider = 0.5;
  ed.holdingOriginal = false;
  ed.holdSource = '';
  ed.holdPointerId = null;
  ed.compareMenuOpen = false;
  const menu = $('compareMenu');
  menu?.classList.add('hidden');
  $('editorStage')?.classList.remove('is-holding');
  $('editorSlider')?.classList.add('hidden');
  $('editorCompareTags')?.classList.add('hidden');
  $('editorOriginal')?.classList.add('hidden');
  const canvas = $('editorCanvas');
  if (canvas) {
    canvas.style.clipPath = 'none';
    canvas.style.opacity = '';
  }
  const label = $('editorCompareLabel');
  if (label) label.textContent = COMPARE_LABELS.off;
  syncCompareMenu();
  updateToolButtons();
}

function syncCompareMenu() {
  const menu = $('compareMenu');
  if (!menu) return;
  menu.querySelectorAll('[data-compare]').forEach((btn) => {
    const on = btn.dataset.compare === ed.compare;
    btn.classList.toggle('is-active', on);
    btn.setAttribute('aria-checked', String(on));
  });
  const trigger = $('editorTools')?.querySelector('[data-tool="compare"]');
  if (trigger) {
    trigger.classList.toggle('is-active', ed.compare !== 'off');
    trigger.setAttribute('aria-expanded', String(ed.compareMenuOpen));
  }
}

function updateToolButtons() {
  $('editorTools')
    .querySelectorAll('.editor-tool')
    .forEach((el) => {
      const active =
        el.dataset.tool === 'crop' ? ed.cropActive : el.dataset.tool === 'compare' ? ed.compare !== 'off' : false;
      el.classList.toggle('is-active', active);
    });
}

function setCompare(mode) {
  if (!COMPARE_MODES.includes(mode)) return;
  if (ed.compare === mode) {
    closeCompareMenu();
    return;
  }
  releaseOriginal();
  ed.compare = mode;
  if (mode === 'wipe') ed.slider = 0.5;
  closeCompareMenu();
  updateCompare();
}

function toggleCompareMenu(force) {
  const open = typeof force === 'boolean' ? force : !ed.compareMenuOpen;
  if (open === ed.compareMenuOpen) return;
  if (open) openCompareMenu();
  else closeCompareMenu();
}

function openCompareMenu() {
  const menu = $('compareMenu');
  const trigger = $('editorTools').querySelector('[data-tool="compare"]');
  ed.compareMenuOpen = true;
  menu.classList.remove('hidden');
  trigger.classList.add('is-open');
  trigger.setAttribute('aria-expanded', 'true');
  // 先归零再量尺寸，避免上次的位置影响防溢出计算
  menu.style.left = '0px';
  menu.style.top = '0px';
  const host = menu.parentElement.getBoundingClientRect();
  const anchor = trigger.getBoundingClientRect();
  const box = menu.getBoundingClientRect();
  const left = Math.min(Math.max(12, anchor.right - host.left + 10), Math.max(12, host.width - box.width - 12));
  const top = Math.min(Math.max(12, anchor.top - host.top - 8), Math.max(12, host.height - box.height - 12));
  menu.style.left = `${left}px`;
  menu.style.top = `${top}px`;
  syncCompareMenu();
  menu.querySelector('.compare-option.is-active')?.focus({ preventScroll: true });
}

function closeCompareMenu(restoreFocus = true) {
  if (!ed.compareMenuOpen) return;
  const menu = $('compareMenu');
  const hadFocus = menu.contains(document.activeElement);
  ed.compareMenuOpen = false;
  menu.classList.add('hidden');
  const trigger = $('editorTools').querySelector('[data-tool="compare"]');
  trigger.classList.remove('is-open');
  trigger.setAttribute('aria-expanded', 'false');
  if (restoreFocus && hadFocus) trigger.focus({ preventScroll: true });
}

function bindCompare() {
  const menu = $('compareMenu');
  menu.addEventListener('click', (e) => {
    const option = e.target.closest('[data-compare]');
    if (!option) return;
    setCompare(option.dataset.compare);
  });
  menu.addEventListener('keydown', (e) => {
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp') return;
    e.preventDefault();
    e.stopPropagation();
    const items = [...menu.querySelectorAll('[data-compare]')];
    const index = items.indexOf(document.activeElement);
    items[(index + (e.key === 'ArrowDown' ? 1 : items.length - 1)) % items.length]?.focus();
  });
  document.addEventListener(
    'pointerdown',
    (e) => {
      if (!ed.compareMenuOpen) return;
      if (menu.contains(e.target)) return;
      if (e.target.closest?.('[data-tool="compare"]')) return;
      closeCompareMenu(false);
    },
    true
  );
}

/** 原图预览是临时状态：没有勾选、没有常驻模式，松开就回到调整后 */
function startHoldOriginal(source) {
  if (ed.holdingOriginal || ed.compare !== 'off' || ed.cropActive) return false;
  ed.holdingOriginal = true;
  ed.holdSource = source;
  updateCompare();
  return true;
}

function releaseOriginal(source) {
  if (!ed.holdingOriginal) return;
  if (source && ed.holdSource !== source) return;
  ed.holdingOriginal = false;
  ed.holdSource = '';
  ed.holdPointerId = null;
  updateCompare();
}

function bindHoldOriginal() {
  const canvas = $('editorCanvas');
  canvas.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    if (e.isPrimary === false) return;
    if (!startHoldOriginal('pointer')) return;
    ed.holdPointerId = e.pointerId;
    try {
      canvas.setPointerCapture(e.pointerId);
    } catch {
      /* 合成事件没有真实指针，靠 window 上的 pointerup 兜底 */
    }
  });
  const endPointer = (e) => {
    if (ed.holdSource !== 'pointer') return;
    if (e && e.pointerId !== undefined && ed.holdPointerId !== null && e.pointerId !== ed.holdPointerId) return;
    releaseOriginal('pointer');
  };
  canvas.addEventListener('pointerup', endPointer);
  canvas.addEventListener('pointercancel', endPointer);
  canvas.addEventListener('lostpointercapture', endPointer);
  window.addEventListener('pointerup', endPointer);
  window.addEventListener('pointercancel', endPointer);
  canvas.addEventListener('contextmenu', (e) => {
    if (ed.holdingOriginal) e.preventDefault();
  });
}

function updateCompare() {
  const mode = ed.compare;
  const original = $('editorOriginal');
  const slider = $('editorSlider');
  const canvas = $('editorCanvas');
  $('editorCompareLabel').textContent = ed.holdingOriginal ? '原图' : COMPARE_LABELS[mode] || COMPARE_LABELS.off;
  $('editorStage').classList.toggle('is-holding', ed.holdingOriginal);
  original.classList.toggle('hidden', mode === 'off' && !ed.holdingOriginal);
  slider.classList.toggle('hidden', mode !== 'wipe');
  canvas.style.clipPath = 'none';
  syncCompareMenu();
  updateToolButtons();
  updateToolHint();
  if (canvas.width) positionStage();
}

/** 对比视图的几何：卷帘线贴着画布边缘，并排标签跟着两张图的位置走 */
function layoutCompare() {
  const stage = $('editorStage');
  const canvas = $('editorCanvas');
  const original = $('editorOriginal');
  const slider = $('editorSlider');
  const tags = $('editorCompareTags');
  if (!canvas.width) return;
  const mode = ed.compare;
  const sRect = stage.getBoundingClientRect();
  const cRect = canvas.getBoundingClientRect();
  canvas.style.clipPath = mode === 'wipe' ? `inset(0 0 0 ${ed.slider * 100}%)` : 'none';

  if (mode === 'wipe') {
    slider.style.left = `${cRect.left - sRect.left + cRect.width * ed.slider}px`;
    slider.style.top = `${cRect.top - sRect.top}px`;
    slider.style.height = `${cRect.height}px`;
    slider.style.width = '28px';
    slider.setAttribute('aria-valuenow', String(Math.round(ed.slider * 100)));
  }

  const twoUp = mode === 'side' || mode === 'stack';
  tags.classList.toggle('hidden', !twoUp);
  if (twoUp) {
    const oRect = original.getBoundingClientRect();
    const tagOriginal = $('editorTagOriginal');
    const tagEdited = $('editorTagEdited');
    tagOriginal.style.left = `${oRect.left - sRect.left + 10}px`;
    tagOriginal.style.top = `${oRect.top - sRect.top + 10}px`;
    tagEdited.style.left = `${cRect.left - sRect.left + 10}px`;
    tagEdited.style.top = `${cRect.top - sRect.top + 10}px`;
  }
}

function bindSliderDrag() {
  const slider = $('editorSlider');
  let dragging = false;
  const sync = (clientX) => {
    const rect = $('editorCanvas').getBoundingClientRect();
    if (!rect.width) return;
    ed.slider = Math.min(1, Math.max(0, (clientX - rect.left) / rect.width));
    updateCompare();
  };
  slider.addEventListener('pointerdown', (e) => {
    if (e.pointerType === 'mouse' && e.button !== 0) return;
    dragging = true;
    try {
      slider.setPointerCapture(e.pointerId);
    } catch {
      /* 同上 */
    }
    e.preventDefault();
  });
  slider.addEventListener('pointermove', (e) => {
    if (dragging) sync(e.clientX);
  });
  const stop = () => {
    dragging = false;
  };
  slider.addEventListener('pointerup', stop);
  slider.addEventListener('pointercancel', stop);
  slider.addEventListener('lostpointercapture', stop);
  slider.addEventListener('keydown', (e) => {
    if (ed.compare !== 'wipe') return;
    const step = e.shiftKey ? 0.1 : 0.02;
    let next = null;
    if (e.key === 'ArrowLeft' || e.key === 'ArrowDown') next = ed.slider - step;
    else if (e.key === 'ArrowRight' || e.key === 'ArrowUp') next = ed.slider + step;
    else if (e.key === 'Home') next = 0;
    else if (e.key === 'End') next = 1;
    if (next === null) return;
    e.preventDefault();
    e.stopPropagation();
    ed.slider = Math.min(1, Math.max(0, next));
    updateCompare();
  });
}

/* ---------------- 裁剪 ---------------- */

function toggleCrop() {
  if (ed.cropActive) cancelCrop();
  else startCrop();
}

function startCrop() {
  closeCompareMenu(false);
  if (ed.compare !== 'off') setCompare('off');
  ed.cropActive = true;
  $('editorCrop').classList.remove('hidden');
  ed.cropBox = { x: 0, y: 0, w: 1, h: 1 };
  drawCrop();
  updateToolButtons();
  updateToolHint();
}

function cancelCrop() {
  ed.cropActive = false;
  $('editorCrop').classList.add('hidden');
  $('cropBar')?.remove();
  updateToolButtons();
  updateToolHint();
}

function drawCrop() {
  const overlay = $('editorCrop');
  if (!ed.cropBox) return;
  const box = ed.cropBox;
  overlay.innerHTML = `
    <div class="crop-box" style="left:${box.x * 100}%;top:${box.y * 100}%;width:${box.w * 100}%;height:${box.h * 100}%">
      <span class="crop-handle" data-h="nw"></span><span class="crop-handle" data-h="ne"></span>
      <span class="crop-handle" data-h="sw"></span><span class="crop-handle" data-h="se"></span>
      <span class="crop-handle crop-handle--edge" data-h="n"></span>
      <span class="crop-handle crop-handle--edge" data-h="e"></span>
      <span class="crop-handle crop-handle--edge" data-h="s"></span>
      <span class="crop-handle crop-handle--edge" data-h="w"></span>
    </div>`;

  // 操作条固定在舞台底部，不再跟着裁剪框跑（否则会跑到可视区外）
  let bar = $('cropBar');
  if (!bar) {
    bar = document.createElement('div');
    bar.id = 'cropBar';
    bar.className = 'crop-bar';
    $('editorStage').appendChild(bar);
  }
  bar.innerHTML = `
    <button class="pill pill--xs" data-ratio="free">自由</button>
    <button class="pill pill--xs" data-ratio="1:1">1:1</button>
    <button class="pill pill--xs" data-ratio="4:3">4:3</button>
    <button class="pill pill--xs" data-ratio="16:9">16:9</button>
    <button class="pill pill--xs" data-ratio="3:2">3:2</button>
    <button class="pill pill--xs" data-ratio="9:16">9:16</button>
    <span class="spacer"></span>
    <button class="pill pill--xs" data-crop="reset">重置</button>
    <button class="pill pill--xs" data-crop="cancel">取消</button>
    <button class="pill pill--xs pill-primary" data-crop="apply">应用裁剪</button>`;

  bar.querySelectorAll('[data-ratio]').forEach((btn) => {
    btn.onclick = () => {
      const ratio = btn.dataset.ratio;
      if (ratio === 'free') return;
      const [rw, rh] = ratio.split(':').map(Number);
      const target = rw / rh;
      // 用图像本身的比例算，不能拿带 padding 的舞台比例
      const canvas = $('editorCanvas');
      const imageAspect = canvas.width / Math.max(1, canvas.height);
      let w = 1;
      let h = 1;
      if (imageAspect > target) w = target / imageAspect;
      else h = imageAspect / target;
      ed.cropBox = { x: (1 - w) / 2, y: (1 - h) / 2, w, h };
      drawCrop();
    };
  });
  bar.querySelector('[data-crop="cancel"]').onclick = toggleCrop;
  bar.querySelector('[data-crop="reset"]').onclick = () => {
    ed.cropBox = { x: 0, y: 0, w: 1, h: 1 };
    drawCrop();
  };
  bar.querySelector('[data-crop="apply"]').onclick = applyCrop;
}

function applyCrop() {
  const box = ed.cropBox;
  if (!box) return;
  const old = ed.params.geometry.crop || [0, 0, 1, 1];
  ed.params.geometry.crop = [
    old[0] + box.x * old[2],
    old[1] + box.y * old[3],
    box.w * old[2],
    box.h * old[3],
  ];
  pushHistory('裁剪');
  cancelCrop();
  markDirty(null);
}

function bindCropDrag() {
  const overlay = $('editorCrop');
  let drag = null;
  overlay.addEventListener('pointerdown', (e) => {
    const handle = e.target.closest('[data-h]');
    const boxEl = e.target.closest('.crop-box');
    if (!handle && !boxEl) return;
    const rect = overlay.getBoundingClientRect();
    drag = {
      handle: handle?.dataset.h || 'move',
      startX: e.clientX,
      startY: e.clientY,
      box: { ...ed.cropBox },
      rect,
    };
    try {
      overlay.setPointerCapture(e.pointerId);
    } catch {
      /* 合成事件没有真实指针，忽略 */
    }
  });  overlay.addEventListener('pointermove', (e) => {
    if (!drag) return;
    const dx = (e.clientX - drag.startX) / drag.rect.width;
    const dy = (e.clientY - drag.startY) / drag.rect.height;
    const b = { ...drag.box };
    const min = 0.04;
    if (drag.handle === 'move') {
      b.x = Math.min(1 - b.w, Math.max(0, b.x + dx));
      b.y = Math.min(1 - b.h, Math.max(0, b.y + dy));
    } else {
      if (drag.handle.includes('w')) {
        const nx = Math.min(b.x + b.w - min, Math.max(0, b.x + dx));
        b.w = b.x + b.w - nx;
        b.x = nx;
      }
      if (drag.handle.includes('e')) b.w = Math.min(1 - b.x, Math.max(min, b.w + dx));
      if (drag.handle.includes('n')) {
        const ny = Math.min(b.y + b.h - min, Math.max(0, b.y + dy));
        b.h = b.y + b.h - ny;
        b.y = ny;
      }
      if (drag.handle.includes('s')) b.h = Math.min(1 - b.y, Math.max(min, b.h + dy));
    }
    ed.cropBox = b;
    const boxEl2 = overlay.querySelector('.crop-box');
    boxEl2.style.left = `${b.x * 100}%`;
    boxEl2.style.top = `${b.y * 100}%`;
    boxEl2.style.width = `${b.w * 100}%`;
    boxEl2.style.height = `${b.h * 100}%`;
  });
  overlay.addEventListener('pointerup', () => {
    drag = null;
  });
}

/* ---------------- 导出 ---------------- */

async function exportImage() {
  if (ed.exporting) return;
  ed.exporting = true;
  $('editorExport').disabled = true;
  try {
    await saveNow();
    const format = $('editorFormat').value;
    const quality = Number($('editorQuality').value) || 92;
    const dir = $('editorDir').value.trim();
    const res = await invoke('edit_export', {
      id: ed.assetId,
      params: cloneParams(ed.params),
      options: { format, quality, dir, suffix: '_edit' },
    });
    toast(`已导出副本：${res.path}`, 'ok');
    await refreshLibrary();
  } catch (error) {
    toast(String(error), 'err');
  } finally {
    ed.exporting = false;
    $('editorExport').disabled = false;
  }
}

/* ---------------- 直方图（编辑页可选展示） ---------------- */

export function editorHistogram() {
  if (!ed.gl) return null;
  try {
    const canvas = ed.gl.renderCanvas(ed.params, 320);
    return { canvas, hist: computeHistogram(canvas) };
  } catch {
    return null;
  }
}

export { drawHistogram, histogramAt };
