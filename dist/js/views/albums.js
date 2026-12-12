/* views/albums.js — 相册集：手动相册 + 智能筛选 */

import { $, esc } from '../core/dom.js';
import { state } from '../core/store.js';
import { invoke } from '../core/api.js';
import * as library from '../data/library.js';
import { thumbUrl } from '../data/thumbs.js';
import { promptDialog } from '../ui/prompt.js';
import { confirmBox } from '../ui/dialog.js';
import { toast } from '../ui/toast.js';
import { showView } from '../core/router.js';
import { openAlbum } from './gallery.js';

const SMART = [
  {
    key: 'fav',
    label: '收藏',
    hint: '在查看器或选中后按 F 收藏',
    filters: { favorites: true, kind: null, device: null },
  },
  {
    key: 'video',
    label: '视频',
    hint: '所有视频片段',
    filters: { favorites: false, kind: 'video', device: null },
  },
  {
    key: 'pano',
    label: '全景',
    hint: '宽幅接片与球面素材',
    filters: { favorites: false, kind: 'pano', device: null },
  },
  {
    key: 'raw',
    label: 'RAW',
    hint: '相机与大疆原始文件',
    filters: { favorites: false, kind: 'raw', device: null },
  },
];

export function initAlbums() {
  $('albumsNew').onclick = createAlbum;
  $('albumsGrid').addEventListener('click', onAlbumClick);
  $('smartGrid').addEventListener('click', onSmartClick);
  document.addEventListener('albums-changed', loadAlbums);
  document.addEventListener('viewchange', (event) => {
    if (event.detail.view === 'albums') loadAlbums();
  });
}

export async function loadAlbums() {
  try {
    state.albums = await invoke('albums_list');
    render();
  } catch (error) {
    toast(String(error), 'err');
  }
}

function render() {
  const grid = $('albumsGrid');
  const albums = state.albums || [];

  $('smartGrid').innerHTML = SMART.map(
    (item) => `<button class="album-card album-card--smart" data-smart="${item.key}">
      <span class="album-name">${esc(item.label)}</span>
      <span class="album-hint">${esc(item.hint)}</span>
    </button>`
  ).join('');

  if (!albums.length) {
    grid.innerHTML = `<div class="panel-note">还没有相册。选中照片后「加入相册」，或点右上角新建。</div>`;
    return;
  }

  grid.innerHTML = albums
    .map((album) => {
      const cover = album.coverId
        ? `<img src="${thumbUrl({ id: album.coverId, ext: 'jpg', fingerprint: album.coverId }, 320)}" alt="" loading="lazy">`
        : `<span class="album-cover-empty label label-lat">Album</span>`;
      return `<div class="album-card" data-id="${esc(album.id)}">
        <button class="album-cover" data-open="${esc(album.id)}">${cover}</button>
        <div class="album-foot">
          <span class="album-name">${esc(album.name)}</span>
          <span class="album-count">${album.count} 项</span>
          <button class="link-btn" data-del="${esc(album.id)}">删除</button>
        </div>
      </div>`;
    })
    .join('');
}

async function onAlbumClick(event) {
  const del = event.target.closest('[data-del]');
  if (del) {
    const album = state.albums.find((entry) => entry.id === del.dataset.del);
    if (!album) return;
    const ok = await confirmBox(
      '删除相册',
      `「${esc(album.name)}」会被删除，照片本身不受影响。`,
      '确认删除'
    );
    if (!ok) return;
    try {
      await invoke('album_delete', { id: album.id });
      if (state.albumView?.id === album.id) {
        state.albumView = null;
        library.setFilter({ albumId: null }, { silent: true });
      }
      await loadAlbums();
      toast('相册已删除', 'ok');
    } catch (error) {
      toast(String(error), 'err');
    }
    return;
  }

  const open = event.target.closest('[data-open]');
  if (open) {
    const album = state.albums.find((entry) => entry.id === open.dataset.open);
    if (album) openAlbum(album);
  }
}

function onSmartClick(event) {
  const card = event.target.closest('[data-smart]');
  if (!card) return;
  const smart = SMART.find((item) => item.key === card.dataset.smart);
  if (!smart) return;

  state.albumView = null;
  library.setFilter({
    albumId: null,
    year: null,
    month: null,
    q: '',
    device: null,
    ...smart.filters,
  });
  showView('gallery');
}

async function createAlbum() {
  const name = await promptDialog({
    title: '新建相册',
    label: '相册名',
    value: '',
    okText: '创建',
  });
  if (!name) return;
  try {
    await invoke('album_create', { name });
    await loadAlbums();
    toast(`已创建「${name}」`, 'ok');
  } catch (error) {
    toast(String(error), 'err');
  }
}
