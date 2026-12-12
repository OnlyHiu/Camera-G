/* ui/dialog.js — 确认框（Promise 化；重复打开时上一个以「取消」收场） */

import { $ } from '../core/dom.js';

let pending = null;

export function confirmBox(title, html, okText = '确认执行') {
  return new Promise((resolve) => {
    if (pending) pending(false);

    const modal = $('confirmModal');
    $('confirmTitle').textContent = title;
    $('confirmBody').innerHTML = html;
    $('confirmOk').textContent = okText;
    modal.classList.remove('hidden');

    const done = (value) => {
      modal.classList.add('hidden');
      $('confirmOk').onclick = null;
      $('confirmCancel').onclick = null;
      pending = null;
      resolve(Boolean(value));
    };

    pending = done;
    $('confirmOk').onclick = () => done(true);
    $('confirmCancel').onclick = () => done(false);
  });
}
