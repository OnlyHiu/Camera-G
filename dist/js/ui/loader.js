/* ui/loader.js — 幕布：上下两半滑开，随后 HUD 元素上移淡入 */

export function dismissLoader(delay = 420) {
  const loader = document.getElementById('loader');
  if (!loader) return;
  window.setTimeout(() => {
    loader.classList.add('is-out');
    window.setTimeout(() => loader.remove(), 1100);
  }, delay);
}
