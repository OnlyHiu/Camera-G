/* core/router.js — 视图与整理台步骤切换 */

import { state } from './store.js';
import { $, $$ } from './dom.js';

export const VIEWS = ['gallery', 'albums', 'import', 'desk', 'editor', 'settings'];

export const STEPS = { import: '源目录', rules: '策略', plan: '计划', run: '执行' };

const VIEW_LABEL = {
  gallery: '相册',
  albums: '相册集',
  import: '导入',
  desk: '整理台',
  editor: '编辑',
  settings: '设置',
};

/** 左下角的上下文行：一句话说明「现在在哪、有多少」 */
export function setContext(text, { idle = false } = {}) {
  const ctx = $('ctxText');
  if (ctx) ctx.textContent = text;
  const dot = $('ctxDot');
  if (dot) dot.classList.toggle('dot--idle', Boolean(idle));
}

function defaultContext(name) {
  if (name === 'desk') return `整理台 · ${STEPS[state.deskStep] || ''}`;
  if (name === 'gallery') {
    const total = state.library?.index?.total;
    if (typeof total === 'number') return `相册 · ${total} 项`;
    return state.photos.length ? `相册 · ${state.photos.length} 项已扫描` : '相册 · 等待索引';
  }
  return VIEW_LABEL[name] || name;
}

export function showView(name) {
  const target = VIEWS.includes(name) ? name : 'gallery';
  state.view = target;
  $$('.nav-item').forEach((b) => b.classList.toggle('is-active', b.dataset.view === target));
  $$('.view').forEach((v) => v.classList.toggle('is-active', v.dataset.view === target));
  setContext(defaultContext(target), { idle: target === 'gallery' && !state.photos.length });
  document.dispatchEvent(new CustomEvent('viewchange', { detail: { view: target } }));
}

export function setDeskStep(step) {
  if (!STEPS[step]) return;
  state.deskStep = step;
  $$('.desk-step').forEach((b) => b.classList.toggle('is-active', b.dataset.step === step));
  $$('.desk-panel').forEach((p) => p.classList.toggle('is-active', p.dataset.step === step));
  if (state.view !== 'desk') showView('desk');
  else setContext(defaultContext('desk'), { idle: false });
  const body = $('deskBody');
  if (body) body.scrollTop = 0;
}
