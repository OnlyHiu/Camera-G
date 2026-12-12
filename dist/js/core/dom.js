/* core/dom.js — 极小的 DOM 助手 */

export const $ = (id) => document.getElementById(id);

export const $$ = (sel, root = document) => Array.from(root.querySelectorAll(sel));

/** HTML 转义：所有插入模板的用户数据都必须经过它 */
export function esc(s) {
  return String(s ?? '').replace(/[&<>"']/g, (c) => (
    { '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' }[c]
  ));
}

/** 创建一个元素（避免为简单节点写一屏 innerHTML） */
export function el(tag, props = {}, children = []) {
  const node = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k === 'class') node.className = v;
    else if (k === 'text') node.textContent = v;
    else if (k === 'html') node.innerHTML = v;
    else if (k.startsWith('on')) node.addEventListener(k.slice(2), v);
    else node.setAttribute(k, v);
  }
  for (const c of children) node.append(c);
  return node;
}
