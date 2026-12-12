/* core/api.js — 唯一的 IPC 出口
   约定：views / data 层不直接调用 window.__TAURI__，一律从这里取。 */

const tauri = window.__TAURI__ || {};

export const invoke = tauri.core?.invoke;

export const listen = tauri.event?.listen;

const dialog = tauri.dialog || {};

export function hasTauri() {
  return typeof invoke === 'function';
}

/** 通用打开对话框：目录或文件；取消时返回空串 */
export async function openDialog(options) {
  if (!dialog.open) return '';
  const picked = await dialog.open(options);
  return typeof picked === 'string' ? picked : '';
}

export function pickDirectory(title = '选择文件夹') {
  return openDialog({ directory: true, multiple: false, title });
}

export function pickFile(filters, title) {
  return openDialog({ multiple: false, filters, title });
}
