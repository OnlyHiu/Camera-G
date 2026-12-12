/* ui/toast.js — 左下角提示：一句话 + 一条 albumen 竖线 */

import { $ } from '../core/dom.js';

let timer = 0;

export function toast(message, kind = '') {
  const box = $('toast');
  if (!box) return;
  box.textContent = message;
  box.className = `toast ${kind}`.trim();
  clearTimeout(timer);
  timer = window.setTimeout(
    () => box.classList.add('hidden'),
    kind === 'err' ? 5200 : 2600
  );
}
