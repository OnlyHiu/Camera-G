/* ui/digits.js — 滚动数字：每一位是一条 0–9 的遮罩竖条，0.6s 滑到新值 */

const cache = new WeakMap();

function buildDigit() {
  const box = document.createElement('span');
  box.className = 'digit';
  const rail = document.createElement('span');
  rail.className = 'rail';
  for (let d = 0; d <= 9; d += 1) {
    const cell = document.createElement('span');
    cell.textContent = String(d);
    rail.appendChild(cell);
  }
  box.appendChild(rail);
  return { box, rail };
}

export function setNumber(el, value, { group = true } = {}) {
  if (!el) return;
  const n = Math.max(0, Math.trunc(Number(value) || 0));
  const text = group ? n.toLocaleString('en-US') : String(n);
  const shape = text.replace(/\d/g, '0');

  let entry = cache.get(el);
  if (!entry || entry.shape !== shape) {
    el.textContent = '';
    const digits = [];
    for (const ch of text) {
      if (ch >= '0' && ch <= '9') {
        const { box, rail } = buildDigit();
        el.appendChild(box);
        digits.push(rail);
      } else {
        const sep = document.createElement('span');
        sep.className = 'sep';
        sep.textContent = ch;
        el.appendChild(sep);
      }
    }
    entry = { digits, shape, text: '' };
    cache.set(el, entry);
  }

  if (entry.text === text) return;
  entry.text = text;

  let i = 0;
  for (const ch of text) {
    if (ch >= '0' && ch <= '9') {
      entry.digits[i].style.transform = `translateY(-${Number(ch)}em)`;
      i += 1;
    }
  }
}
