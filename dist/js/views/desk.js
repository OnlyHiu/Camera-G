/* views/desk.js — 整理台：导入 / 策略 / 计划 / 执行
 *
 * 逻辑与重构前保持一致（三级时间兜底、不覆盖、已就位跳过、撤销 preflight 都在 Rust 侧），
 * 这里只换了外壳：面板、发丝表格、胶囊按钮、1px 进度轨。
 */

import { $, esc } from '../core/dom.js';
import { invoke, listen, pickDirectory, pickFile } from '../core/api.js';
import { DATE_LABEL, bytes, modeText, shortTime } from '../core/format.js';
import { state } from '../core/store.js';
import { setContext, setDeskStep } from '../core/router.js';
import { toast } from '../ui/toast.js';
import { confirmBox } from '../ui/dialog.js';
import { refreshHud } from '../ui/hud.js';
import { refresh as refreshLibrary } from '../data/library.js';

const PREVIEW_ROW_LIMIT = 800;

const MATCH_MODES = [
  ['any', '任意（兜底）'],
  ['extension', '扩展名'],
  ['filenameContains', '文件名包含'],
  ['filenamePrefix', '文件名前缀'],
  ['cameraContains', '相机型号包含'],
];

/* ---------------- 基础设施 ---------------- */

/** 统一错误处理：处理函数直接 throw，由 guard 转成 toast */
function guard(fn) {
  return async (...args) => {
    try {
      return await fn(...args);
    } catch (e) {
      toast(String(e), 'err');
    }
  };
}

/** 任务互斥：执行/撤销/扫描期间禁止再触发破坏性操作 */
async function withBusy(fn) {
  state.busy += 1;
  refreshButtons();
  try {
    return await fn();
  } finally {
    state.busy -= 1;
    refreshButtons();
  }
}

function refreshButtons() {
  const busy = state.busy > 0;
  const actionable = state.previews.some((p) => p.action !== 'Skip' && p.action !== 'Unmatched');

  if ($('btnScan')) $('btnScan').disabled = busy;
  if ($('btnToPreview'))
    $('btnToPreview').disabled = busy || !((state.scanTotal || 0) > 0 || state.photos.length);
  if ($('btnPreview')) $('btnPreview').disabled = busy;
  if ($('btnExecute')) $('btnExecute').disabled = busy || !actionable;
  if ($('btnUndo')) $('btnUndo').disabled = busy || !state.hasUndo;

  renderRunSummary();
}

/** 执行页摘要：待处理 / 涉及大小 / 跳过 / 未命中 / 模式 */
function renderRunSummary() {
  const box = $('runSummary');
  if (!box) return;
  if (!state.previews.length) {
    box.innerHTML = '<span>尚未生成计划 · 请先在「03 计划」计算</span>';
    return;
  }
  const todo = state.previews.filter((p) => p.action !== 'Skip' && p.action !== 'Unmatched');
  const size = todo.reduce((a, p) => a + (p.size || 0), 0);
  const skipped = state.previews.filter((p) => p.action === 'Skip').length;
  const unmatched = state.previews.filter((p) => p.action === 'Unmatched').length;
  box.innerHTML = `
    <span>待处理 <b>${todo.length}</b></span>
    <span>涉及 <b>${esc(bytes(size))}</b></span>
    <span>已就位 <b>${skipped}</b></span>
    <span>未命中 <b>${unmatched}</b></span>
    <span>模式 <b>${esc(modeText(state.mode))}</b></span>`;
}

/* ---------------- 导入 ---------------- */

async function pickDir(fieldId) {
  const picked = await pickDirectory('选择文件夹');
  if (picked) $(fieldId).value = picked;
}

async function runScan() {
  const path = $('sourcePath').value.trim();
  if (!path) throw new Error('请先选择源文件夹');

  const card = $('scanProgressCard');
  card.classList.remove('hidden');
  $('scanBar').style.width = '0%';
  $('scanProgressPct').textContent = '0%';
  $('scanProgressText').textContent = '正在遍历目录…';

  const t0 = performance.now();
  const res = await invoke('scan_folder', {
    path,
    recursive: $('recursive').checked,
    limit: 500,
  });

  state.photos = res.entries;
  state.scanRoot = path;
  state.scanTotal = res.total;
  state.scanTruncated = res.truncated;

  const dt = ((performance.now() - t0) / 1000).toFixed(1);
  renderScanStats(res.stats, dt);
  renderFiles();

  $('scanProgressText').textContent = `完成：${res.total} 个文件，用时 ${dt}s`;
  $('scanBar').style.width = '100%';
  $('scanProgressPct').textContent = '100%';

  refreshHud();
  setContext(`整理台 · 已扫描 ${res.total} 项`, { idle: !res.total });
  refreshButtons();
  refreshLibrary();
  toast(
    res.truncated
      ? `扫描完成：共 ${res.total} 个文件，列表显示前 ${res.entries.length} 项`
      : `扫描完成，共 ${res.total} 个文件`
  );
}

function renderScanStats(stats, dt) {
  const cards = [
    ['文件总数', stats.total, ''],
    ['总大小', bytes(stats.totalSize), ''],
    ['EXIF 时间', stats.exif, ''],
    ['文件名推断', stats.filename, ''],
    ['文件时间', stats.modified, 'warn'],
    ['耗时', `${dt}s`, ''],
  ];

  const box = $('scanStats');
  box.classList.remove('hidden');
  box.innerHTML = cards
    .map(([label, value, cls]) => `<div class="stat ${cls}"><b>${esc(value)}</b><span>${esc(label)}</span></div>`)
    .join('');
}

function renderFiles() {
  const body = $('fileBody');
  const showThumbs = $('showThumbs').checked;
  const q = state.fileFilter.toLowerCase();

  const rows = state.photos.filter((p) => {
    if (!q) return true;
    return (
      p.fileName.toLowerCase().includes(q) ||
      (p.camera || '').toLowerCase().includes(q) ||
      p.path.toLowerCase().includes(q)
    );
  });

  $('fileCount').textContent = (state.scanTotal || state.photos.length)
    ? `${rows.length} / ${state.scanTotal || state.photos.length}`
    : '';

  const note = $('fileNote');
  if (note) {
    note.classList.toggle('hidden', !state.scanTruncated);
    if (state.scanTruncated) {
      note.textContent = `共 ${(state.scanTotal || 0).toLocaleString('en-US')} 项 · 列表只渲染前 ${
        state.photos.length
      } 项；完整浏览请在「相册」中进行`;
    }
  }

  if (!rows.length) {
    body.innerHTML = `<tr class="empty"><td colspan="7">${
      state.photos.length ? '没有匹配的文件' : '尚未扫描'
    }</td></tr>`;
    return;
  }

  body.innerHTML = rows
    .map((p) => {
      const dir = p.path.slice(0, Math.max(0, p.path.length - p.fileName.length)) || '';
      const thumb = !showThumbs
        ? ''
        : p.thumb === false
          ? `<div class="thumb ph">${esc((p.ext || '?').toUpperCase().slice(0, 4))}</div>`
          : `<img class="thumb" data-path="${esc(p.path)}" alt="" />`;
      return `<tr>
        <td class="c-thumb">${thumb}</td>
        <td><span class="trunc" title="${esc(p.path)}">${esc(p.fileName)}</span></td>
        <td class="nowrap">${esc(shortTime(p.shotTime))}</td>
        <td class="c-date"><span class="tag ${esc(p.dateSource)}">${
          DATE_LABEL[p.dateSource] || esc(p.dateSource)
        }</span></td>
        <td class="nowrap">${esc(p.camera || '-')}</td>
        <td class="c-size nowrap">${esc(bytes(p.size))}</td>
        <td><span class="trunc path" title="${esc(dir)}">${esc(dir)}</span></td>
      </tr>`;
    })
    .join('');

  if (showThumbs) lazyThumbs(body);
}

/** 缩略图懒加载：只对视口内的行请求，结果按路径缓存 */
function lazyThumbs(scope) {
  if (state.thumbObserver) state.thumbObserver.disconnect();
  const imgs = [...scope.querySelectorAll('img.thumb')];
  if (!imgs.length) return;

  const io = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        const img = entry.target;
        io.unobserve(img);
        const path = img.dataset.path;
        const hit = state.thumbCache.get(path);
        if (hit) {
          img.src = hit;
          continue;
        }
        invoke('load_image_thumbnail', { path, size: 96 })
          .then((data) => {
            if (state.thumbCache.size > 800) state.thumbCache.clear();
            state.thumbCache.set(path, data);
            if (img.isConnected) img.src = data;
          })
          .catch(() => {
            if (img.isConnected) img.replaceWith(placeholderExt(path));
          });
      }
    },
    { root: null, rootMargin: '200px' }
  );

  state.thumbObserver = io;
  imgs.forEach((img) => io.observe(img));
}

function placeholderExt(path) {
  const ext = (path.split('.').pop() || '?').toUpperCase().slice(0, 4);
  const node = document.createElement('div');
  node.className = 'thumb ph';
  node.textContent = ext;
  return node;
}

/* ---------------- 策略 ---------------- */

function clampPriority(v) {
  const n = Math.trunc(Number(v));
  if (!Number.isFinite(n)) return 1;
  return Math.min(2147483647, Math.max(0, n));
}

/** 启用状态归一：历史数据里 enabled 可能是字符串，统一成布尔 */
function ruleOn(r) {
  return r.enabled === true || r.enabled === 'true';
}

function renderRules() {
  const list = $('ruleList');
  if (!state.rules.length) {
    list.innerHTML = '<div class="panel-note">暂无规则，点击「新增规则」开始配置。</div>';
    return;
  }

  list.innerHTML = state.rules
    .map((r, i) => {
      const on = ruleOn(r);
      const dis = on ? '' : 'disabled';
      const modeOpts = MATCH_MODES.map(
        ([v, label]) =>
          `<option value="${v}" ${r.matchMode === v ? 'selected' : ''}>${label}</option>`
      ).join('');

      return `<div class="rule ${on ? '' : 'disabled'}" data-index="${i}">
        <div class="rule-head">
          <span class="drag" title="拖动排序">⠿</span>
          <span class="rule-name">${esc(r.name || '未命名规则')}</span>
          <span class="prio-badge">优先级 ${esc(r.priority)}</span>
          <span class="prio-badge" data-badge="enabled">${on ? '已启用' : '已禁用'}</span>
          <div class="spacer"></div>
          <button class="pill pill--xs" data-act="toggle">${on ? '禁用' : '启用'}</button>
          <button class="pill pill--xs" data-act="up" ${i === 0 ? 'disabled' : ''}>上移</button>
          <button class="pill pill--xs" data-act="down" ${
            i === state.rules.length - 1 ? 'disabled' : ''
          }>下移</button>
          <button class="pill pill--xs" data-act="copy">复制</button>
          <button class="pill pill--xs pill--danger" data-act="del">删除</button>
        </div>
        <div class="rule-grid">
          <label class="field"><span>规则名</span><input type="text" data-f="name" value="${esc(
            r.name
          )}" ${dis} /></label>
          <label class="field"><span>优先级（越小越先匹配）</span><input type="number" step="1" min="0" max="2147483647" data-f="priority" value="${esc(
            r.priority
          )}" ${dis} /></label>
          <label class="field"><span>匹配方式</span><select data-f="matchMode" ${dis}>${modeOpts}</select></label>
          <label class="field"><span>匹配内容（逗号分隔）</span><input type="text" data-f="pattern" value="${esc(
            r.pattern
          )}" ${dis} /></label>
          <label class="field"><span>目标根目录（可空）</span><input type="text" data-f="targetRoot" value="${esc(
            r.targetRoot
          )}" placeholder="如：整理结果" ${dis} /></label>
          <label class="field"><span>启用</span><select data-f="enabled">
            <option value="true" ${on ? 'selected' : ''}>启用</option>
            <option value="false" ${!on ? 'selected' : ''}>禁用</option>
          </select></label>
          <label class="field full"><span>路径模板</span><input type="text" data-f="template" value="${esc(
            r.template
          )}" placeholder="{Y}/{YM}/{filename}" ${dis} /></label>
        </div>
      </div>`;
    })
    .join('');
}

/**
 * 就地同步某张卡片的启用/禁用视觉与可编辑状态。
 * 不做整表重渲染，避免下拉框/输入框焦点丢失和闪烁。
 */
function applyEnabledToCard(card, r) {
  const on = ruleOn(r);
  card.classList.toggle('disabled', !on);
  card.querySelectorAll('.rule-grid [data-f]').forEach((node) => {
    if (node.dataset.f === 'enabled') return;
    node.disabled = !on;
  });
  const badge = card.querySelector('[data-badge="enabled"]');
  if (badge) badge.textContent = on ? '已启用' : '已禁用';
  const toggle = card.querySelector('button[data-act="toggle"]');
  if (toggle) toggle.textContent = on ? '禁用' : '启用';
  const select = card.querySelector('select[data-f="enabled"]');
  if (select) select.value = on ? 'true' : 'false';
}

/**
 * 结构性变更后统一提交：
 * 顺序即匹配顺序 → 同步重编号 priority = 1..n；并刷新 TOML 编辑器保持一致。
 */
function commitRules() {
  state.rules.forEach((r, i) => {
    r.priority = i + 1;
  });
  renderRules();
  syncTomlEditor();
}

function syncTomlEditor() {
  const editor = $('tomlEditor');
  if (editor) editor.value = tomlOf(state.rules);
}

function bindRuleEvents() {
  const list = $('ruleList');

  list.addEventListener('input', (e) => {
    const card = e.target.closest('.rule');
    if (!card) return;
    const r = state.rules[Number(card.dataset.index)];
    const field = e.target.dataset.f;
    if (!field || !r) return;

    if (field === 'priority') r.priority = clampPriority(e.target.value);
    else if (field === 'enabled') r.enabled = e.target.value === 'true';
    else r[field] = e.target.value;

    if (field === 'enabled') {
      // 就地切换置灰/可编辑状态，不重渲染，避免打断下拉选择与输入焦点
      applyEnabledToCard(card, r);
    } else if (field === 'name') {
      const label = card.querySelector('.rule-name');
      if (label) label.textContent = r.name || '未命名规则';
    }
    syncTomlEditor();
  });

  list.addEventListener('click', (e) => {
    const btn = e.target.closest('button[data-act]');
    if (!btn) return;
    const card = btn.closest('.rule');
    const i = Number(card.dataset.index);
    const r = state.rules[i];
    if (!r) return;

    switch (btn.dataset.act) {
      case 'toggle':
        r.enabled = !ruleOn(r);
        applyEnabledToCard(card, r);
        syncTomlEditor();
        return; // 无结构变化，无需重排 priority / 整表重渲染
      case 'del':
        state.rules.splice(i, 1);
        break;
      case 'copy':
        state.rules.splice(i + 1, 0, { ...r, name: `${r.name} 副本` });
        break;
      case 'up':
        state.rules.splice(i - 1, 0, state.rules.splice(i, 1)[0]);
        break;
      case 'down':
        state.rules.splice(i + 1, 0, state.rules.splice(i, 1)[0]);
        break;
      default:
        return;
    }
    commitRules();
  });

  // 只有按住拖动手柄才允许拖拽，避免在输入框里选中文本时误排序
  list.addEventListener('mousedown', (e) => {
    const card = e.target.closest('.rule');
    if (card) card.draggable = Boolean(e.target.closest('.drag'));
  });

  let dragFrom = null;

  list.addEventListener('dragstart', (e) => {
    const card = e.target.closest('.rule');
    if (!card || !e.target.closest('.drag')) {
      e.preventDefault();
      return;
    }
    dragFrom = Number(card.dataset.index);
    card.classList.add('dragging');
    e.dataTransfer.effectAllowed = 'move';
  });

  list.addEventListener('dragend', () => {
    dragFrom = null;
    document.querySelectorAll('.rule').forEach((r) => r.classList.remove('dragging', 'drop-target'));
  });

  list.addEventListener('dragover', (e) => {
    e.preventDefault();
    const card = e.target.closest('.rule');
    document
      .querySelectorAll('.rule')
      .forEach((r) => r.classList.toggle('drop-target', r === card));
  });

  list.addEventListener('drop', (e) => {
    e.preventDefault();
    const card = e.target.closest('.rule');
    if (!card || dragFrom === null) return;
    const to = Number(card.dataset.index);
    // 先移除再插入时下标会左移：向下拖要扣掉被移除的那位
    const idx = dragFrom < to ? to - 1 : to;
    const [moved] = state.rules.splice(dragFrom, 1);
    state.rules.splice(idx, 0, moved);
    dragFrom = null;
    commitRules();
  });
}

function addRule() {
  state.rules.push({
    name: '新规则',
    enabled: true,
    priority: state.rules.length + 1,
    matchMode: 'any',
    pattern: '',
    targetRoot: '',
    template: '{Y}/{YM}/{filename}',
  });
  commitRules();
}

export async function loadRules() {
  state.rules = await invoke('get_app_rules');
  renderRules();
  syncTomlEditor();
}

async function saveRules() {
  const path = await invoke('save_rules', { rules: state.rules });
  $('rulesPath').textContent = `已保存：${path}`;
  $('aboutRulesPath').textContent = path;
  toast('策略已保存', 'ok');
}

async function importRules() {
  const picked = await pickFile([{ name: 'TOML', extensions: ['toml'] }], '导入策略');
  if (!picked) return;
  state.rules = await invoke('load_rules', { path: picked });
  commitRules();
  toast(`已导入 ${state.rules.length} 条规则`, 'ok');
}

async function exportRules() {
  const picked = await pickDirectory('选择导出目录');
  if (!picked) return;
  const base = String(picked).replace(/[\\/]+$/, '');
  const path = await invoke('save_rules_to', { path: `${base}/rules.toml`, rules: state.rules });
  toast(`已导出到 ${path}`, 'ok');
}

async function resetRules() {
  const ok = await confirmBox(
    '恢复默认策略',
    '当前规则将被内置默认策略覆盖，已保存的规则文件也会被重写。',
    '确认恢复'
  );
  if (!ok) return;
  state.rules = await invoke('get_default_rules');
  commitRules();
  await saveRules();
}

/** 高级编辑器：直接解析用户手写的 TOML 文本 */
async function applyToml() {
  state.rules = await invoke('parse_rules_text', { text: $('tomlEditor').value });
  commitRules();
  await saveRules();
  toast(`TOML 已解析并应用：${state.rules.length} 条规则`, 'ok');
}

function tomlOf(rules) {
  const quote = (value) => {
    let out = '"';
    for (const c of String(value ?? '')) {
      const code = c.codePointAt(0);
      if (c === '"') out += '\\"';
      else if (c === '\\') out += '\\\\';
      else if (c === '\n') out += '\\n';
      else if (c === '\t') out += '\\t';
      else if (c === '\r') out += '\\r';
      else if (code < 0x20 || code === 0x7f) out += `\\u${code.toString(16).toUpperCase().padStart(4, '0')}`;
      else out += c;
    }
    return `${out}"`;
  };

  const out = ['# Camera G 策略配置', ''];
  if (!rules.length) out.push('# 当前没有配置任何规则');
  for (const r of rules) {
    out.push(
      '[[rule]]',
      `name = ${quote(r.name)}`,
      `enabled = ${ruleOn(r) ? 'true' : 'false'}`,
      `priority = ${clampPriority(r.priority)}`,
      `matchMode = ${quote(r.matchMode)}`,
      `pattern = ${quote(r.pattern)}`,
      `targetRoot = ${quote(r.targetRoot)}`,
      `template = ${quote(r.template)}`,
      ''
    );
  }
  return out.join('\n');
}

/* ---------------- 计划 ---------------- */

async function runPreview() {
  const baseDir = $('targetPath').value.trim();
  if (!baseDir) throw new Error('请先在「03 计划」里选择目标根目录');
  state.mode = $('opMode').value;

  // 整库/整目录：让后端直接从索引算，两万条不用经 IPC 来回搬。
  const res = await invoke('preview_library', {
    root: state.scanRoot || $('sourcePath').value.trim(),
    rules: state.rules,
    baseDir,
    mode: state.mode,
  });

  state.previews = res.previews;
  state.stats = res.stats;
  renderPreviewStats(res.stats);
  renderPreviews();
  refreshHud();
  refreshButtons();
  toast(`预览完成：${res.stats.matched} 项待处理`, 'ok');
}

function renderPreviewStats(stats) {
  const cards = [
    ['扫描文件', stats.total, ''],
    ['待处理', stats.matched, ''],
    ['已就位跳过', stats.skipped, ''],
    ['未命中规则', stats.unmatched, stats.unmatched ? 'warn' : ''],
    ['涉及大小', bytes(stats.totalSize), ''],
  ];

  const box = $('previewStats');
  box.classList.remove('hidden');
  box.innerHTML =
    cards.map(([l, v, c]) => `<div class="stat ${c}"><b>${esc(v)}</b><span>${esc(l)}</span></div>`).join('') +
    Object.entries(stats.byRule || {})
      .map(([k, v]) => `<div class="stat"><b>${esc(v)}</b><span>${esc(k)}</span></div>`)
      .join('');
}

function renderPreviews() {
  const body = $('previewBody');
  const q = state.previewFilter.toLowerCase();

  const rows = state.previews.filter((p) => {
    if (!q) return true;
    return (
      p.sourceName.toLowerCase().includes(q) ||
      p.targetRel.toLowerCase().includes(q) ||
      p.ruleName.toLowerCase().includes(q)
    );
  });

  const shown = Math.min(rows.length, PREVIEW_ROW_LIMIT);
  $('previewCount').textContent = state.previews.length
    ? rows.length > shown
      ? `显示前 ${shown} 行 / 匹配 ${rows.length} 条（共 ${state.previews.length}）`
      : `${rows.length} / ${state.previews.length}`
    : '';

  if (!rows.length) {
    body.innerHTML = '<tr class="empty"><td colspan="5">没有匹配的计划</td></tr>';
    return;
  }

  body.innerHTML = rows
    .slice(0, PREVIEW_ROW_LIMIT)
    .map(
      (p) => `<tr class="${p.action === 'Skip' || p.action === 'Unmatched' ? 'dim' : ''}">
        <td><span class="trunc" title="${esc(p.source)}">${esc(p.sourceName)}</span></td>
        <td class="arrow">→</td>
        <td><span class="path" title="${esc(p.target)}">${esc(p.targetRel || '-')}</span></td>
        <td class="nowrap">${esc(p.ruleName || '-')}</td>
        <td class="c-act"><span class="tag ${esc(p.action)}" title="${esc(p.reason || '')}">${esc(
          p.action
        )}${p.reason ? ' · ' + esc(p.reason) : ''}</span></td>
      </tr>`
    )
    .join('');
}

/** 预览计划已失效（磁盘状态变化后必须重算） */
function invalidatePreview(message) {
  state.previews = [];
  state.stats = null;
  $('previewStats').classList.add('hidden');
  $('previewCount').textContent = '';
  $('previewBody').innerHTML = `<tr class="empty"><td colspan="5">${esc(message)}</td></tr>`;
  refreshButtons();
}

/* ---------------- 执行 / 撤销 ---------------- */

async function executeSort() {
  const baseDir = $('targetPath').value.trim();
  const todo = state.previews.filter((p) => p.action !== 'Skip' && p.action !== 'Unmatched');
  if (!todo.length) throw new Error('没有可执行的操作');

  const size = todo.reduce((a, p) => a + p.size, 0);
  const roots = [
    ...new Set(todo.map((p) => String(p.target).split(/[\\/]/).slice(0, 2).join('\\'))),
  ]
    .filter((r) => r.toLowerCase() !== baseDir.toLowerCase())
    .slice(0, 8);

  const ok = await confirmBox(
    '确认执行整理',
    `<p>即将对 <b>${todo.length}</b> 个文件执行 <b>${esc(state.mode)}</b> 操作，总大小 <b>${esc(
      bytes(size)
    )}</b>。</p>
     <ul><li>目标根目录：<code>${esc(baseDir)}</code></li>${roots
       .map((r) => `<li>涉及目录：<code>${esc(r)}</code></li>`)
       .join('')}</ul>
     <p>操作记录将写入撤销日志，可随时撤销本次整理。</p>`,
    `确认${esc(modeText(state.mode))}`
  );
  if (!ok) return;

  $('execProgressCard').classList.remove('hidden');
  try {
    const res = await invoke('execute_sort', {
      previews: state.previews,
      mode: state.mode,
      baseDir,
    });

    invalidatePreview('整理已完成，请重新扫描并生成新的预览');

    await confirmBox(
      '执行完成',
      `<p>成功 <b>${res.processed}</b> 项，失败 <b>${res.failed}</b> 项，用时 <b>${esc(
        res.elapsedMs
      )}ms</b>。</p>
       ${res.messages.length ? `<ul>${res.messages.slice(0, 10).map((m) => `<li>${esc(m)}</li>`).join('')}</ul>` : ''}
       ${res.undoId ? `<p>批次 ID：<code>${esc(res.undoId)}</code></p>` : ''}`,
      '知道了'
    );

    await loadUndo();
    await runScan();
  } finally {
    $('execProgressCard').classList.add('hidden');
  }
}

async function doUndo() {
  const ok = await confirmBox(
    '撤销上一次整理',
    '将把上一次的移动文件放回原位置，并删除复制/硬链接产生的副本。',
    '确认撤销'
  );
  if (!ok) return;

  const res = await invoke('undo_last');
  const parts = [];
  if (res.restored) parts.push(`已还原 ${res.restored} 个文件`);
  if (res.removed) parts.push(`已删除 ${res.removed} 个副本`);
  if (res.dropped) parts.push(`${res.dropped} 项无法自动回滚，请手动处理`);
  if (res.failed) parts.push(`${res.failed} 项冲突待重试`);

  toast(parts.length ? parts.join('，') : res.messages.join('；'), res.failed || res.dropped ? 'err' : 'ok');

  if (res.messages.length && (res.failed || res.dropped)) {
    await confirmBox(
      '撤销结果',
      `<ul>${res.messages.slice(0, 12).map((m) => `<li>${esc(m)}</li>`).join('')}</ul>`,
      '知道了'
    );
  }

  // 撤销改变了磁盘状态，旧计划必然失效
  invalidatePreview('已撤销，请重新计算预览');
  await loadUndo();
  await runScan();
}

export async function loadUndo() {
  const batches = await invoke('list_undo_batches');
  const body = $('undoBody');
  state.hasUndo = batches.length > 0;
  refreshButtons();

  if (!batches.length) {
    body.innerHTML = '<tr class="empty"><td colspan="4">暂无记录</td></tr>';
    return;
  }

  body.innerHTML = batches
    .slice()
    .reverse()
    .map(
      (b) => `<tr>
        <td><code>${esc(b.id)}</code></td>
        <td class="nowrap">${esc(shortTime(b.time))}</td>
        <td><span class="tag ${esc(b.mode)}">${esc(b.mode)}</span></td>
        <td class="c-act">${esc(b.count)}</td>
      </tr>`
    )
    .join('');
}

/* ---------------- 事件绑定 ---------------- */

function bind() {
  $('pickSource').onclick = guard(() => pickDir('sourcePath'));
  $('pickTarget').onclick = guard(() => pickDir('targetPath'));

  $('btnScan').onclick = guard(() => withBusy(runScan));
  $('btnToPreview').onclick = guard(async () => {
    setDeskStep('plan');
    await withBusy(runPreview);
  });

  $('showThumbs').onchange = renderFiles;
  $('recursive').onchange = () => {
    $('setRecursive').checked = $('recursive').checked;
  };

  let filterTimer;
  $('fileFilter').oninput = (e) => {
    state.fileFilter = e.target.value;
    clearTimeout(filterTimer);
    filterTimer = setTimeout(renderFiles, 120);
  };

  $('previewFilter').oninput = (e) => {
    state.previewFilter = e.target.value;
    renderPreviews();
  };

  $('btnAddRule').onclick = addRule;
  $('btnSaveRules').onclick = guard(saveRules);
  $('btnImportRules').onclick = guard(importRules);
  $('btnExportRules').onclick = guard(exportRules);
  $('btnResetRules').onclick = guard(resetRules);
  $('btnApplyToml').onclick = guard(applyToml);

  $('btnPreview').onclick = guard(() => withBusy(runPreview));
  $('btnExecute').onclick = guard(() => withBusy(executeSort));
  $('btnUndo').onclick = guard(() => withBusy(doUndo));

  $('opMode').onchange = (e) => {
    state.mode = e.target.value;
    refreshHud();
    // 模式影响计划内容，旧预览不再可信
    if (state.previews.length) invalidatePreview('操作模式已变更，请重新计算预览');
  };

  bindRuleEvents();
}

/** 前台事件：扫描 / 执行进度 */
function bindProgress() {
  if (!listen) return;

  listen('scan-progress', (event) => {
    const { current, total, currentFile } = event.payload;
    const pct = total ? Math.round((current / total) * 100) : 0;
    $('scanBar').style.width = `${pct}%`;
    $('scanProgressPct').textContent = `${pct}%`;
    $('scanProgressText').textContent = total
      ? `解析中 ${current}/${total}${currentFile ? ' · ' + currentFile : ''}`
      : '未发现图片文件';
  }).catch((e) => console.error('listen scan-progress', e));

  listen('execute-progress', (event) => {
    const { current, total, fileName, target } = event.payload;
    const pct = total ? Math.min(100, Math.round((current / total) * 100)) : 0;
    $('execBar').style.width = `${pct}%`;
    $('execProgressPct').textContent = `${pct}%`;
    $('execProgressText').textContent = fileName
      ? `${current}/${total} · ${fileName} → ${target}`
      : `${current}/${total}`;
  }).catch((e) => console.error('listen execute-progress', e));
}

export function initDesk() {
  bind();
  bindProgress();
  renderRunSummary();
}

export { runScan, refreshButtons };
