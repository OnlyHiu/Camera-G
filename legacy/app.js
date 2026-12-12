/* PhotoSorter 前端逻辑：纯原生 JS，无任何外部请求 */
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const dialog = window.__TAURI__.dialog;

const $ = (id) => document.getElementById(id);

const state = {
  photos: [],
  previews: [],
  stats: null,
  rules: [],
  mode: 'Move',
  busy: 0,
  hasUndo: false,
  fileFilter: '',
  previewFilter: '',
  thumbObserver: null,
  thumbCache: new Map(),
};

const DATE_LABEL = { exif: 'EXIF', filename: '文件名', modified: '文件时间', none: '未知' };
const MODE_LABEL = { Move: '移动', Copy: '复制', Hardlink: '硬链接', DryRun: '干跑预览' };
const PREVIEW_ROW_LIMIT = 3000;

function modeText(mode) {
  return MODE_LABEL[mode] || mode;
}

/* ---------------- 工具 ---------------- */
function bytes(n) {
  if (!n) return '0 B';
  const u = ['B', 'KB', 'MB', 'GB', 'TB'];
  let i = 0;
  while (n >= 1024 && i < u.length - 1) {
    n /= 1024;
    i++;
  }
  return `${n.toFixed(i === 0 ? 0 : 1)} ${u[i]}`;
}

function shortTime(iso) {
  if (!iso) return '-';
  return String(iso).replace('T', ' ').slice(0, 19);
}

function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]));
}

let toastTimer;
function toast(msg, kind = '') {
  const el = $('toast');
  el.textContent = msg;
  el.className = `toast ${kind}`;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => el.classList.add('hidden'), kind === 'err' ? 5200 : 2600);
}

/** 统一错误处理：让处理函数直接 throw，由 guard 转成 toast */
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
  $('btnScan').disabled = busy;
  $('btnToPreview').disabled = busy || !state.photos.length;
  $('btnPreview').disabled = busy;
  $('btnExecute').disabled = busy || !actionable;
  $('btnUndo').disabled = busy || !state.hasUndo;
}

let confirmState = null;
function confirmBox(title, html, okText = '确认执行') {
  return new Promise((resolve) => {
    // 重复打开时让上一个对话框以“取消”收场，避免 Promise 永不 settle
    if (confirmState) confirmState(false);
    $('confirmTitle').textContent = title;
    $('confirmBody').innerHTML = html;
    $('confirmOk').textContent = okText;
    $('confirmModal').classList.remove('hidden');
    const done = (v) => {
      $('confirmModal').classList.add('hidden');
      $('confirmOk').onclick = null;
      $('confirmCancel').onclick = null;
      confirmState = null;
      resolve(v);
    };
    confirmState = done;
    $('confirmOk').onclick = () => done(true);
    $('confirmCancel').onclick = () => done(false);
  });
}

/* ---------------- 视图切换 ---------------- */
function showView(name) {
  document.querySelectorAll('.nav-item').forEach((b) => b.classList.toggle('active', b.dataset.view === name));
  document.querySelectorAll('.view').forEach((v) => v.classList.toggle('active', v.id === `view-${name}`));
  $('modeBadge').textContent = `当前模式：${modeText(state.mode)}`;
}

/* ---------------- 扫描 ---------------- */
async function pickDir(fieldId) {
  const picked = await dialog.open({ directory: true, multiple: false, title: '选择文件夹' });
  if (typeof picked === 'string') $(fieldId).value = picked;
}

async function runScan() {
  const path = $('sourcePath').value.trim();
  if (!path) throw new Error('请先选择源文件夹');
  $('scanProgressCard').classList.remove('hidden');
  $('scanBar').style.width = '0%';
  $('scanProgressPct').textContent = '0%';
  $('scanProgressText').textContent = '正在遍历目录…';
  const t0 = performance.now();

  const photos = await invoke('scan_folder', { path, recursive: $('recursive').checked });
  state.photos = photos;
  const dt = ((performance.now() - t0) / 1000).toFixed(1);
  renderScanStats(photos, dt);
  renderFiles();
  $('scanProgressText').textContent = `完成：${photos.length} 个文件，用时 ${dt}s`;
  $('scanBar').style.width = '100%';
  $('scanProgressPct').textContent = '100%';
  refreshButtons();
  toast(`扫描完成，共 ${photos.length} 个文件`);
}

function renderScanStats(photos, dt) {
  const totalSize = photos.reduce((a, p) => a + (p.size || 0), 0);
  const bySource = { exif: 0, filename: 0, modified: 0, none: 0 };
  photos.forEach((p) => {
    bySource[p.dateSource] = (bySource[p.dateSource] || 0) + 1;
  });
  const cards = [
    ['文件总数', photos.length, ''],
    ['总大小', bytes(totalSize), ''],
    ['EXIF 时间', bySource.exif || 0, 'ok'],
    ['文件名推断', bySource.filename || 0, ''],
    ['文件修改时间', bySource.modified || 0, 'warn'],
    ['扫描耗时', `${dt}s`, ''],
  ];
  $('scanStats').classList.remove('hidden');
  $('scanStats').innerHTML = cards
    .map(([label, val, cls]) => `<div class="stat ${cls}"><b>${esc(val)}</b><span>${esc(label)}</span></div>`)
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

  $('fileCount').textContent = state.photos.length ? `${rows.length} / ${state.photos.length}` : '';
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

/* 缩略图懒加载：只对视口内可见行请求，结果按路径缓存 */
function lazyThumbs(scope) {
  if (state.thumbObserver) state.thumbObserver.disconnect();
  const imgs = [...scope.querySelectorAll('img.thumb')];
  if (!imgs.length) return;

  const io = new IntersectionObserver(
    (entries) => {
      for (const e of entries) {
        if (!e.isIntersecting) continue;
        const img = e.target;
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
  imgs.forEach((i) => io.observe(i));
}

function placeholderExt(path) {
  const ext = (path.split('.').pop() || '?').toUpperCase().slice(0, 4);
  const el = document.createElement('div');
  el.className = 'thumb ph';
  el.textContent = ext;
  return el;
}

/* ---------------- 策略 ---------------- */
const MATCH_MODES = [
  ['any', '任意（兜底）'],
  ['extension', '扩展名'],
  ['filenameContains', '文件名包含'],
  ['filenamePrefix', '文件名前缀'],
  ['cameraContains', '相机型号包含'],
];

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
    list.innerHTML = '<div class="card muted">暂无规则，点击“新增规则”开始配置。</div>';
    return;
  }
  list.innerHTML = state.rules
    .map((r, i) => {
      const on = ruleOn(r);
      const dis = on ? '' : 'disabled';
      const modeOpts = MATCH_MODES.map(
        ([v, label]) => `<option value="${v}" ${r.matchMode === v ? 'selected' : ''}>${label}</option>`
      ).join('');
      return `<div class="rule ${on ? '' : 'disabled'}" data-index="${i}">
        <div class="rule-head">
          <span class="drag" title="拖动排序">⠿</span>
          <span class="rule-name">${esc(r.name || '未命名规则')}</span>
          <span class="prio-badge">优先级 ${esc(r.priority)}</span>
          <span class="prio-badge" data-badge="enabled">${on ? '已启用' : '已禁用'}</span>
          <div class="spacer"></div>
          <button class="btn tiny" data-act="toggle">${on ? '禁用' : '启用'}</button>
          <button class="btn tiny" data-act="up" ${i === 0 ? 'disabled' : ''}>上移</button>
          <button class="btn tiny" data-act="down" ${i === state.rules.length - 1 ? 'disabled' : ''}>下移</button>
          <button class="btn tiny" data-act="copy">复制</button>
          <button class="btn tiny danger" data-act="del">删除</button>
        </div>
        <div class="rule-grid">
          <label class="field"><span>规则名</span><input type="text" data-f="name" value="${esc(r.name)}" ${dis} /></label>
          <label class="field"><span>优先级（越小越先匹配）</span><input type="number" step="1" min="0" max="2147483647" data-f="priority" value="${esc(r.priority)}" ${dis} /></label>
          <label class="field"><span>匹配方式</span><select data-f="matchMode" ${dis}>${modeOpts}</select></label>
          <label class="field"><span>匹配内容（逗号分隔）</span><input type="text" data-f="pattern" value="${esc(r.pattern)}" ${dis} /></label>
          <label class="field"><span>目标根目录（可空）</span><input type="text" data-f="targetRoot" value="${esc(r.targetRoot)}" placeholder="如：整理结果" ${dis} /></label>
          <label class="field"><span>启用</span><select data-f="enabled"><option value="true" ${on ? 'selected' : ''}>启用</option><option value="false" ${!on ? 'selected' : ''}>禁用</option></select></label>
          <label class="field full"><span>路径模板</span><input type="text" data-f="template" value="${esc(r.template)}" placeholder="{Y}/{YM}/{filename}" ${dis} /></label>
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
  card.querySelectorAll('.rule-grid [data-f]').forEach((el) => {
    if (el.dataset.f === 'enabled') return;
    el.disabled = !on;
  });
  const badge = card.querySelector('[data-badge="enabled"]');
  if (badge) badge.textContent = on ? '已启用' : '已禁用';
  const toggle = card.querySelector('button[data-act="toggle"]');
  if (toggle) toggle.textContent = on ? '禁用' : '启用';
  const sel = card.querySelector('select[data-f="enabled"]');
  if (sel) sel.value = on ? 'true' : 'false';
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
  $('tomlEditor').value = tomlOf(state.rules);
}

function syncTomlEditor() {
  $('tomlEditor').value = tomlOf(state.rules);
}

function bindRuleEvents() {
  const list = $('ruleList');

  list.addEventListener('input', (e) => {
    const card = e.target.closest('.rule');
    if (!card) return;
    const r = state.rules[Number(card.dataset.index)];
    const f = e.target.dataset.f;
    if (!f || !r) return;
    if (f === 'priority') r.priority = clampPriority(e.target.value);
    else if (f === 'enabled') r.enabled = e.target.value === 'true';
    else r[f] = e.target.value;

    if (f === 'enabled') {
      // 就地切换置灰/可编辑状态，不重渲染，避免打断下拉选择与输入焦点
      applyEnabledToCard(card, r);
    } else if (f === 'name') {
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
    if (card) card.draggable = !!e.target.closest('.drag');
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
    document.querySelectorAll('.rule').forEach((r) => r.classList.toggle('drop-target', r === card));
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

async function loadRules() {
  state.rules = await invoke('get_app_rules');
  renderRules();
  $('tomlEditor').value = tomlOf(state.rules);
}

async function saveRules() {
  const path = await invoke('save_rules', { rules: state.rules });
  $('rulesPath').textContent = `已保存：${path}`;
  $('aboutRulesPath').textContent = path;
  toast('策略已保存', 'ok');
}

async function importRules() {
  const picked = await dialog.open({ multiple: false, filters: [{ name: 'TOML', extensions: ['toml'] }] });
  if (typeof picked !== 'string') return;
  try {
    state.rules = await invoke('load_rules', { path: picked });
    commitRules();
    toast(`已导入 ${state.rules.length} 条规则`, 'ok');
  } catch (e) {
    toast(String(e), 'err');
  }
}

async function exportRules() {
  const picked = await dialog.open({ directory: true, multiple: false, title: '选择导出目录' });
  if (typeof picked !== 'string') return;
  const base = String(picked).replace(/[\\/]+$/, '');
  const path = await invoke('save_rules_to', { path: `${base}/rules.toml`, rules: state.rules });
  toast(`已导出到 ${path}`, 'ok');
}

async function resetRules() {
  if (!(await confirmBox('恢复默认策略', '当前规则将被内置默认策略覆盖，已保存的规则文件也会被重写。', '确认恢复'))) return;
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
  const q = (s) => {
    let out = '"';
    for (const c of String(s ?? '')) {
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
  const out = ['# PhotoSorter 策略配置', ''];
  if (!rules.length) out.push('# 当前没有配置任何规则');
  for (const r of rules) {
    out.push(
      '[[rule]]',
      `name = ${q(r.name)}`,
      `enabled = ${ruleOn(r) ? 'true' : 'false'}`,
      `priority = ${clampPriority(r.priority)}`,
      `matchMode = ${q(r.matchMode)}`,
      `pattern = ${q(r.pattern)}`,
      `targetRoot = ${q(r.targetRoot)}`,
      `template = ${q(r.template)}`,
      ''
    );
  }
  return out.join('\n');
}

/* ---------------- 预览 ---------------- */
async function runPreview() {
  const baseDir = $('targetPath').value.trim();
  if (!baseDir) throw new Error('请先选择目标根目录');
  if (!state.photos.length) throw new Error('请先扫描源目录');
  state.mode = $('opMode').value;

  const res = await invoke('preview_sort', {
    photos: state.photos,
    rules: state.rules,
    baseDir,
    mode: state.mode,
  });
  state.previews = res.previews;
  state.stats = res.stats;
  renderPreviewStats(res.stats);
  renderPreviews();
  $('modeBadge').textContent = `当前模式：${modeText(state.mode)}`;
  refreshButtons();
  toast(`预览完成：${res.stats.matched} 项待处理`, 'ok');
}

function renderPreviewStats(s) {
  const cards = [
    ['扫描文件', s.total, ''],
    ['待处理', s.matched, 'ok'],
    ['已就位跳过', s.skipped, ''],
    ['未命中规则', s.unmatched, s.unmatched ? 'warn' : ''],
    ['涉及大小', bytes(s.totalSize), ''],
  ];
  $('previewStats').classList.remove('hidden');
  $('previewStats').innerHTML =
    cards.map(([l, v, c]) => `<div class="stat ${c}"><b>${esc(v)}</b><span>${esc(l)}</span></div>`).join('') +
    Object.entries(s.byRule || {})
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
      <td class="c-act"><span class="tag ${esc(p.action)}" title="${esc(p.reason || '')}">${esc(p.action)}${
        p.reason ? ' · ' + esc(p.reason) : ''
      }</span></td>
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

async function executeSort() {
  const baseDir = $('targetPath').value.trim();
  const todo = state.previews.filter((p) => p.action !== 'Skip' && p.action !== 'Unmatched');
  if (!todo.length) throw new Error('没有可执行的操作');
  const size = todo.reduce((a, p) => a + p.size, 0);
  const roots = [...new Set(todo.map((p) => String(p.target).split(/[\\/]/).slice(0, 2).join('\\')))].slice(0, 8);

  const ok = await confirmBox(
    '确认执行整理',
    `<p>即将对 <b>${todo.length}</b> 个文件执行 <b>${esc(state.mode)}</b> 操作，总大小 <b>${esc(bytes(size))}</b>。</p>
     <ul><li>目标根目录：<code>${esc(baseDir)}</code></li>${roots
       .map((r) => `<li><code>${esc(r)}</code></li>`)
       .join('')}</ul>
     <p>操作记录将写入撤销日志，可随时撤销本次整理。</p>`,
    `确认${esc(modeText(state.mode))}`
  );
  if (!ok) return;

  $('execProgressCard').classList.remove('hidden');
  try {
    const res = await invoke('execute_sort', { previews: state.previews, mode: state.mode, baseDir });
    invalidatePreview('整理已完成，请重新扫描并生成新的预览');
    await confirmBox(
      '执行完成',
      `<p>成功 <b>${res.processed}</b> 项，失败 <b>${res.failed}</b> 项，用时 <b>${esc(res.elapsedMs)}ms</b>。</p>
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
  if (!(await confirmBox('撤销上一次整理', '将把上一次的移动文件放回原位置，并删除复制/硬链接产生的副本。', '确认撤销'))) return;
  const res = await invoke('undo_last');
  const parts = [];
  if (res.restored) parts.push(`已还原 ${res.restored} 个文件`);
  if (res.removed) parts.push(`已删除 ${res.removed} 个副本`);
  if (res.dropped) parts.push(`${res.dropped} 项无法自动回滚，请手动处理`);
  if (res.failed) parts.push(`${res.failed} 项冲突待重试`);
  toast(parts.length ? parts.join('，') : res.messages.join('；'), res.failed || res.dropped ? 'err' : 'ok');
  if (res.messages.length && (res.failed || res.dropped)) {
    await confirmBox('撤销结果', `<ul>${res.messages.slice(0, 12).map((m) => `<li>${esc(m)}</li>`).join('')}</ul>`, '知道了');
  }
  // 撤销改变了磁盘状态，旧计划必然失效
  invalidatePreview('已撤销，请重新计算预览');
  await loadUndo();
  await runScan();
}

async function loadUndo() {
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

/* ---------------- 设置 ---------------- */
async function loadSettings() {
  const s = await invoke('get_settings');
  // 设置项即扫描页的默认值：两边保持同步
  $('recursive').checked = !!s.recursive;
  $('showThumbs').checked = !!s.thumbnails;
  $('setRecursive').checked = !!s.recursive;
  $('setThumbs').checked = !!s.thumbnails;

  if (s.lastSource) $('sourcePath').value = s.lastSource;
  if (s.lastTarget) $('targetPath').value = s.lastTarget;
  if (s.lastMode) $('opMode').value = s.lastMode;
  state.mode = $('opMode').value;

  const paths = await invoke('app_paths');
  $('dataDir').textContent = paths.dataDir || '-';
  $('aboutRulesPath').textContent = paths.rulesPath || '-';
  $('rulesPath').textContent = paths.rulesPath || '';
}

async function saveSettings() {
  const settings = {
    lastSource: $('sourcePath').value.trim(),
    lastTarget: $('targetPath').value.trim(),
    lastMode: $('opMode').value,
    recursive: $('recursive').checked,
    thumbnails: $('showThumbs').checked,
  };
  await invoke('save_settings', { settings });
  $('setRecursive').checked = settings.recursive;
  $('setThumbs').checked = settings.thumbnails;
  toast('设置已保存', 'ok');
}

/* ---------------- 事件绑定 ---------------- */
function bind() {
  $('nav').addEventListener('click', (e) => {
    const b = e.target.closest('.nav-item');
    if (b) showView(b.dataset.view);
  });

  $('pickSource').onclick = guard(() => pickDir('sourcePath'));
  $('pickTarget').onclick = guard(() => pickDir('targetPath'));
  $('btnScan').onclick = guard(() => withBusy(runScan));
  $('btnToPreview').onclick = guard(async () => {
    showView('preview');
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
    $('modeBadge').textContent = `当前模式：${modeText(state.mode)}`;
    // 模式影响计划内容，旧预览不再可信
    if (state.previews.length) {
      invalidatePreview('操作模式已变更，请重新计算预览');
    }
  };

  $('btnSaveSettings').onclick = guard(saveSettings);
  $('btnClearCache').onclick = guard(async () => {
    await invoke('clear_cache');
    state.thumbCache.clear();
    toast('元数据缓存已清空，下次扫描将重新解析', 'ok');
  });
  $('setRecursive').onchange = () => {
    $('recursive').checked = $('setRecursive').checked;
  };
  $('setThumbs').onchange = () => {
    $('showThumbs').checked = $('setThumbs').checked;
    renderFiles();
  };

  bindRuleEvents();
}

async function init() {
  bind();
  try {
    const version = await invoke('get_app_version');
    $('appVersion').textContent = `v${version}`;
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

  // 每一步独立容错：单点失败不影响其余初始化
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
}

listen('scan-progress', (e) => {
  const { current, total, currentFile } = e.payload;
  const pct = total ? Math.round((current / total) * 100) : 0;
  $('scanBar').style.width = `${pct}%`;
  $('scanProgressPct').textContent = `${pct}%`;
  $('scanProgressText').textContent = total
    ? `解析中 ${current}/${total}${currentFile ? ' · ' + currentFile : ''}`
    : '未发现图片文件';
}).catch((e) => console.error('listen scan-progress', e));

listen('execute-progress', (e) => {
  const { current, total, fileName, target } = e.payload;
  const pct = total ? Math.min(100, Math.round((current / total) * 100)) : 0;
  $('execBar').style.width = `${pct}%`;
  $('execProgressPct').textContent = `${pct}%`;
  $('execProgressText').textContent = fileName
    ? `${current}/${total} · ${fileName} → ${target}`
    : `${current}/${total}`;
}).catch((e) => console.error('listen execute-progress', e));

window.addEventListener('DOMContentLoaded', init);
