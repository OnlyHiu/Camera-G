/* core/theme.js — 四套界面主题（来自 样式表.txt / 2 / 3 / 4） */

export const THEMES = [
  {
    id: 'dark',
    name: '展厅',
    desc: '深色 · 暖骨白 · 黄铜',
    swatches: ['#0b0a09', '#15130f', '#ece4d6', '#c99a5b'],
  },
  {
    id: 'stone',
    name: '暖石',
    desc: '日光 · 纸白 · 赤陶',
    swatches: ['#f5f3ef', '#ffffff', '#1c1917', '#d95d39'],
  },
  {
    id: 'garden',
    name: '桉树',
    desc: '晨光 · 奶油 · 苔绿',
    swatches: ['#ddede6', '#fffdf4', '#1f342b', '#6f8f58'],
  },
  {
    id: 'tea',
    name: '茶纸',
    desc: '纸色 · 橄榄 · 黏土',
    swatches: ['#f4edde', '#eae0c9', '#2f2a22', '#b26840'],
  },
];

const STORAGE_KEY = 'camerag.theme';

/** 曲线 / 直方图配色：深色主题用亮线，浅色主题必须换成深色线，否则看不见 */
const CHARTS = {
  dark: { rgb: '#ece4d6', r: '#e06a5c', g: '#7fc07f', b: '#7096d8', l: '#ece4d6' },
  stone: { rgb: '#1c1917', r: '#b8433a', g: '#3f7a49', b: '#3a5f96', l: '#57534e' },
  garden: { rgb: '#1f342b', r: '#b05145', g: '#3f6f4a', b: '#3d6180', l: '#4b6455' },
  tea: { rgb: '#2f2a22', r: '#a8473a', g: '#5d7148', b: '#3f5f7e', l: '#6b6254' },
};

export function chartColors() {
  return CHARTS[currentTheme()] || CHARTS.dark;
}

/** #rrggbb → rgba()，给直方图填充用 */
export function withAlpha(hex, alpha) {
  const raw = String(hex || '').replace('#', '');
  if (raw.length !== 6) return hex;
  const r = parseInt(raw.slice(0, 2), 16);
  const g = parseInt(raw.slice(2, 4), 16);
  const b = parseInt(raw.slice(4, 6), 16);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

/** 画布里的网格线颜色（直接读 token，跟随主题） */
export function hairlineColors() {
  const style = getComputedStyle(document.documentElement);
  return {
    line: style.getPropertyValue('--hairline').trim() || 'rgba(236,228,214,0.14)',
    soft: style.getPropertyValue('--hairline-soft').trim() || 'rgba(236,228,214,0.06)',
    accent: style.getPropertyValue('--albumen').trim() || '#c99a5b',
  };
}

export function themeById(id) {
  return THEMES.find((theme) => theme.id === id) || THEMES[0];
}

export function currentTheme() {
  return document.documentElement.dataset.theme || 'dark';
}

/** 立即换主题；同时写入 localStorage，供下次首帧生效 */
export function applyTheme(id) {
  const theme = themeById(id);
  document.documentElement.dataset.theme = theme.id;
  try {
    localStorage.setItem(STORAGE_KEY, theme.id);
  } catch {
    /* 隐私模式下写不了就算了 */
  }
  document.dispatchEvent(new CustomEvent('themechange', { detail: theme }));
  return theme;
}
