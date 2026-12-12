/* ui/hud.js — 顶栏计数 */

import { $ } from '../core/dom.js';
import { setNumber } from './digits.js';
import { state } from '../core/store.js';

export function refreshHud() {
  const total = state.library.index?.total ?? state.photos.length;
  setNumber($('hudCount'), total);
}
