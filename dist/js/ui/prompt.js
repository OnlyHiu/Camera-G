/* ui/prompt.js — 轻量对话框：单行输入 / 选项列表 */

import { esc } from '../core/dom.js';

function overlay() {
  const layer = document.createElement('div');
  layer.className = 'modal';
  layer.innerHTML = `<div class="modal-box" role="dialog" aria-modal="true"></div>`;
  document.body.appendChild(layer);
  return layer;
}

export function promptDialog({ title, label = '', value = '', okText = '确定' }) {
  return new Promise((resolve) => {
    const layer = overlay();
    const box = layer.querySelector('.modal-box');
    box.innerHTML = `
      <h3 class="modal-title">${esc(title)}</h3>
      <label class="field">
        <span>${esc(label)}</span>
        <input type="text" id="promptInput" value="${esc(value)}" />
      </label>
      <div class="modal-foot">
        <button class="pill" data-act="cancel">取消</button>
        <button class="pill pill-primary" data-act="ok">${esc(okText)}</button>
      </div>`;

    const input = box.querySelector('#promptInput');
    const done = (result) => {
      layer.remove();
      document.removeEventListener('keydown', onKey);
      resolve(result);
    };
    const onKey = (event) => {
      if (event.key === 'Escape') done(null);
      if (event.key === 'Enter') done(input.value.trim() || null);
    };

    box.querySelector('[data-act="cancel"]').onclick = () => done(null);
    box.querySelector('[data-act="ok"]').onclick = () => done(input.value.trim() || null);
    layer.addEventListener('click', (event) => {
      if (event.target === layer) done(null);
    });
    document.addEventListener('keydown', onKey);
    input.focus();
    input.select();
  });
}

export function chooseDialog({ title, items, emptyText = '暂无内容' }) {
  return new Promise((resolve) => {
    const layer = overlay();
    const box = layer.querySelector('.modal-box');
    box.innerHTML = `
      <h3 class="modal-title">${esc(title)}</h3>
      <div class="choose-list">
        ${
          items.length
            ? items
                .map(
                  (item) => `<button class="choose-item" data-value="${esc(item.value)}">
                    <span>${esc(item.label)}</span>
                    <span class="choose-meta">${esc(item.meta || '')}</span>
                  </button>`
                )
                .join('')
            : `<p class="muted">${esc(emptyText)}</p>`
        }
      </div>
      <div class="modal-foot">
        <button class="pill" data-act="cancel">取消</button>
      </div>`;

    const done = (value) => {
      layer.remove();
      resolve(value);
    };

    box.querySelectorAll('.choose-item').forEach((node) => {
      node.onclick = () => done(node.dataset.value);
    });
    box.querySelector('[data-act="cancel"]').onclick = () => done(null);
    layer.addEventListener('click', (event) => {
      if (event.target === layer) done(null);
    });
  });
}
