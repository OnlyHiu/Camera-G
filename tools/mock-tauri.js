/* 仅用于本地视觉预览：模拟 Tauri 桥接与示例相册数据。
   不会被打进 dist，也不会被应用加载。 */
(() => {
  window.__CAMERAG_MOCK_THUMBS__ = true;

  const TEMPLATES = [
    ['DJI_0042.JPG', 'jpg', 'image', 5280, 3956, 'DJI Mavic 3', 'dji', null],
    ['DJI_0043.DNG', 'dng', 'raw', 5280, 3956, 'DJI Mavic 3', 'dji', null],
    ['DJI_0044.MP4', 'mp4', 'video', 5120, 2700, 'DJI Mavic 3', 'dji', 23000],
    ['IMG_2140.HEIC', 'heic', 'image', 4032, 3024, 'Apple iPhone 15 Pro', 'apple', null],
    ['IMG_2141.MOV', 'mov', 'video', 1920, 1080, 'Apple iPhone 15 Pro', 'apple', 12000],
    ['DSC02199.ARW', 'arw', 'raw', 7008, 4672, 'SONY ILCE-7M4', 'camera', null],
    ['Screenshot_2024-03-10.png', 'png', 'image', 2560, 1440, null, '', null],
    ['GX010042.GPR', 'gpr', 'raw', 5568, 4176, 'GoPro HERO12', 'gopro', null],
    ['VID_20240110_01.INSV', 'insv', 'video', 6080, 3040, 'Insta360 X3', 'insta360', 45000],
    ['PANO_0001.JPG', 'jpg', 'image', 8192, 2048, 'DJI Mavic 3', 'dji', null],
    ['PORTRAIT_8.jpg', 'jpg', 'image', 3024, 4032, 'SONY ILCE-7M4', 'camera', null],
    ['CLIP_4K.MP4', 'mp4', 'video', 3840, 2160, 'DJI Air 3', 'dji', 9800],
  ];

  const PLAN = [
    ['2024-03', 17],
    ['2024-02', 15],
    ['2024-01', 13],
    ['2023-12', 9],
  ];

  const ASSETS = [];
  let seq = 0;
  for (const [month, count] of PLAN) {
    for (let i = 0; i < count; i += 1) {
      const [template, ext, kind, w, h, camera, device, duration] = TEMPLATES[seq % TEMPLATES.length];
      const day = 1 + ((i * 3 + seq) % 28);
      const hh = String((i * 5 + 7) % 24).padStart(2, '0');
      const mm = String((i * 13) % 60).padStart(2, '0');
      const id = `a${String(seq).padStart(3, '0')}`;
      const stem = template.replace(/\.[^.]+$/, '');
      const fileName = `${stem}_${String(seq).padStart(3, '0')}.${ext}`;
      const isPano = template.includes('PANO');
      const flags =
        (seq % 9 === 0 ? 1 : 0) | (isPano ? 16 : 0) | (kind === 'video' && device === 'apple' ? 32 : 0);

      ASSETS.push({
        id,
        rootId: 1,
        path: `D:\\Photos\\${month.slice(0, 4)}\\${fileName}`,
        fileName,
        stem,
        relDir: month.slice(0, 4),
        kind,
        ext,
        size: 1024 * (240 + ((seq * 977) % 40000)),
        mtime: 1700000000 + seq * 3600,
        fingerprint: `fp${id}`,
        takenAt: `${month}-${String(day).padStart(2, '0')}T${hh}:${mm}:00`,
        takenSrc: seq % 7 === 0 ? 'filename' : seq % 11 === 0 ? 'modified' : 'exif',
        width: w,
        height: h,
        durationMs: duration ? Number(duration) : null,
        codec: kind === 'video' ? (seq % 2 ? 'hevc' : 'h264') : null,
        camera: camera || null,
        device,
        flags,
        thumbState: 'ok',
        stackId: null,
        missing: 0,
        hasExif: Boolean(camera),
      });
      seq += 1;
    }
  }

  /* 性能压测：?big=1 生成两万条，用来量前端在真实规模下的长任务 */
  const BIG = (() => {
    try {
      return new URLSearchParams(location.search).get('big') === '1';
    } catch {
      return false;
    }
  })();

  if (BIG) {
    const months = [
      '2024-03',
      '2024-02',
      '2024-01',
      '2023-12',
      '2023-08',
      '2023-03',
      '2022-10',
      '2022-04',
      '2021-09',
      '2020-06',
    ];
    let n = ASSETS.length;
    while (ASSETS.length < 20000) {
      const [template, ext, kind, w, h, camera, device, duration] = TEMPLATES[n % TEMPLATES.length];
      const month = months[n % months.length];
      const day = 1 + (n % 28);
      const hh = String((n * 7) % 24).padStart(2, '0');
      const mm = String((n * 11) % 60).padStart(2, '0');
      const id = `b${String(n).padStart(5, '0')}`;
      const stem = template.replace(/\.[^.]+$/, '');
      ASSETS.push({
        id,
        rootId: 1,
        path: `D:\\Photos\\${month.slice(0, 4)}\\${stem}_${n}.${ext}`,
        fileName: `${stem}_${n}.${ext}`,
        stem,
        relDir: month.slice(0, 4),
        kind,
        ext,
        size: 1024 * (240 + ((n * 977) % 40000)),
        mtime: 1600000000 + n * 60,
        fingerprint: `fp-${id}`,
        takenAt: `${month}-${String(day).padStart(2, '0')}T${hh}:${mm}:00`,
        takenSrc: 'exif',
        width: w,
        height: h,
        durationMs: duration ? Number(duration) : null,
        codec: kind === 'video' ? 'h264' : null,
        camera: camera || null,
        device,
        flags: (n % 17 === 0 ? 1 : 0) | (template.includes('PANO') ? 16 : 0),
        thumbState: 'ok',
        stackId: null,
        missing: 0,
        hasExif: Boolean(camera),
      });
      n += 1;
    }
  }

  const ALBUMS = [    {
      id: 'al_iceland',
      name: '冰岛 2024',
      kind: 'manual',
      coverId: ASSETS[2].id,
      queryJson: null,
      createdAt: '2024-03-12T09:00:00',
      count: 6,
    },
    {
      id: 'al_todo',
      name: '待整理',
      kind: 'manual',
      coverId: null,
      queryJson: null,
      createdAt: '2024-03-01T09:00:00',
      count: 0,
    },
  ];

  const ALBUM_ITEMS = {
    al_iceland: [ASSETS[1].id, ASSETS[2].id, ASSETS[3].id, ASSETS[4].id, ASSETS[5].id, ASSETS[9].id],
    al_todo: [],
  };

  const RULES = [
    { name: '截图归档', enabled: true, priority: 1, matchMode: 'filenameContains', pattern: 'screenshot,截图', targetRoot: '', template: '{Y}/{YM}/截图/{Y}{M}{D}-{filename}' },
    { name: '视频归档', enabled: true, priority: 2, matchMode: 'extension', pattern: 'mp4,mov,m4v,mkv', targetRoot: '', template: '{Y}/{YM}/视频/{filename}' },
    { name: '大疆素材', enabled: false, priority: 3, matchMode: 'cameraContains', pattern: 'dji', targetRoot: '无人机', template: '{Y}/{YM}/{camera}/{filename}' },
    { name: '按年月归档', enabled: true, priority: 4, matchMode: 'any', pattern: '', targetRoot: '', template: '{Y}/{YM}/{filename}' },
  ];

  function photoEntry(asset) {
    return {
      id: asset.id,
      path: asset.path,
      fileName: asset.fileName,
      stem: asset.stem,
      ext: asset.ext,
      size: asset.size,
      modified: asset.takenAt,
      shotTime: asset.takenAt,
      dateSource: asset.takenSrc,
      camera: asset.camera,
      width: asset.width,
      height: asset.height,
      hasExif: asset.hasExif,
      thumb:
        asset.kind !== 'video' && !['dng', 'arw', 'gpr', 'insv'].includes(asset.ext),
    };
  }

  const PHOTOS = ASSETS.slice(0, 10).map(photoEntry);

  const PREVIEWS = PHOTOS.map((photo, i) => {
    const [y, m] = (photo.shotTime || '').split('-');
    const video = ['mp4', 'mov', 'insv'].includes(photo.ext);
    const unmatched = i === 8;
    return {
      photoId: photo.id,
      source: photo.path,
      sourceName: photo.fileName,
      sourceDir: photo.path.slice(0, photo.path.lastIndexOf('\\')),
      target: unmatched ? '' : `D:\\Sorted\\${y}\\${y}${m}\\${video ? '视频\\' : ''}${photo.fileName}`,
      targetRel: unmatched ? '' : `${y}/${y}${m}/${video ? '视频/' : ''}${photo.fileName}`,
      ruleName: unmatched ? '' : video ? '视频归档' : '按年月归档',
      dateSource: photo.dateSource,
      shotTime: photo.shotTime,
      size: photo.size,
      action: unmatched ? 'Unmatched' : 'Move',
      reason: unmatched ? '未命中任何启用规则' : '',
    };
  });

  const THUMB_URI =
    "data:image/svg+xml,%3Csvg xmlns='http://www.w3.org/2000/svg' width='80' height='80'%3E%3Crect width='80' height='80' fill='%23241f19'/%3E%3Cpath d='M14 60 L34 30 L50 48 L62 36 L70 60 Z' fill='%233d342a'/%3E%3C/svg%3E";

  /* ---------- 查询 ---------- */

  function filtered(filters = {}) {
    let items = ASSETS.filter((asset) => (asset.flags & 2) === 0);

    if (filters.albumId) {
      const ids = ALBUM_ITEMS[filters.albumId] || [];
      items = items.filter((asset) => ids.includes(asset.id));
    }
    if (filters.favorites) items = items.filter((asset) => asset.flags & 1);
    if (filters.kind === 'video') items = items.filter((asset) => asset.kind === 'video');
    if (filters.kind === 'raw') items = items.filter((asset) => asset.kind === 'raw');
    if (filters.kind === 'photo') items = items.filter((asset) => asset.kind !== 'video');
    if (filters.kind === 'pano') items = items.filter((asset) => asset.flags & 16);
    if (filters.device) items = items.filter((asset) => asset.device === filters.device);
    if (filters.year) items = items.filter((asset) => asset.takenAt.slice(0, 4) === filters.year);

    const q = (filters.q || '').trim().toLowerCase();
    if (q && !q.includes(':')) {
      items = items.filter(
        (asset) =>
          asset.fileName.toLowerCase().includes(q) ||
          asset.path.toLowerCase().includes(q) ||
          String(asset.camera || '').toLowerCase().includes(q)
      );
    }

    if (filters.sort === 'takenAsc') {
      items = items.slice().sort((a, b) => a.takenAt.localeCompare(b.takenAt));
    } else if (filters.sort === 'nameAsc') {
      items = items.slice().sort((a, b) => a.fileName.localeCompare(b.fileName));
    } else {
      items = items.slice().sort((a, b) => b.takenAt.localeCompare(a.takenAt));
    }
    return items;
  }

  function buckets(items) {
    const map = new Map();
    for (const asset of items) {
      const key = asset.takenAt.slice(0, 7);
      const entry = map.get(key) || { year: key.slice(0, 4), month: key.slice(5, 7), count: 0, videos: 0 };
      entry.count += 1;
      if (asset.kind === 'video') entry.videos += 1;
      map.set(key, entry);
    }
    return [...map.values()].sort((a, b) => `${b.year}${b.month}`.localeCompare(`${a.year}${a.month}`));
  }

  const handlers = {
    get_app_version: () => '0.2.0',
    template_variables: () => [
      { token: '{Y} / {y}', desc: '年，4 位 / 2 位' },
      { token: '{M} / {m}', desc: '月，补零 / 不补零' },
      { token: '{YM} / {YMD}', desc: '202403 / 20240309' },
      { token: '{camera}', desc: '相机型号，无 EXIF 时为 unknown' },
      { token: '{filename} / {stem} / {ext}', desc: '文件名 / 主名 / 扩展名' },
    ],
    get_app_rules: () => structuredClone(RULES),
    get_default_rules: () => structuredClone(RULES),
    get_settings: () => ({
      lastSource: 'D:\\Photos',
      lastTarget: 'D:\\Sorted',
      lastMode: 'Move',
      recursive: true,
      thumbnails: true,
    }),
    app_paths: () => ({
      dataDir: 'C:\\Users\\Administrator\\AppData\\Roaming\\com.photosorter.desktop',
      rulesPath: '…\\rules.toml',
      settingsPath: '…\\settings.json',
      undoPath: '…\\undo_log.json',
      catalogPath: '…\\catalog.db',
      thumbDir: '…\\thumbs',
    }),
    list_undo_batches: () => [
      { id: 'b_20240310_1512', time: '2024-03-10T15:12:44', mode: 'Move', count: 128 },
      { id: 'b_20240309_0930', time: '2024-03-09T09:30:02', mode: 'Copy', count: 42 },
    ],
    scan_folder: (args) => {
      const limit = Number(args?.limit) || 500;
      const entries = ASSETS.slice(0, limit).map((asset) => photoEntry(asset));
      const stats = {
        total: ASSETS.length,
        totalSize: ASSETS.reduce((sum, asset) => sum + asset.size, 0),
        exif: ASSETS.filter((a) => a.takenSrc === 'exif').length,
        filename: ASSETS.filter((a) => a.takenSrc === 'filename').length,
        modified: ASSETS.filter((a) => a.takenSrc === 'modified').length,
      };
      return {
        entries,
        total: ASSETS.length,
        truncated: ASSETS.length > limit,
        stats,
      };
    },
    preview_library: () => ({
      previews: structuredClone(PREVIEWS),
      stats: {
        total: PREVIEWS.length,
        matched: PREVIEWS.filter((p) => p.action === 'Move').length,
        skipped: 1,
        unmatched: PREVIEWS.filter((p) => p.action === 'Unmatched').length,
        totalSize: PREVIEWS.reduce((a, p) => a + p.size, 0),
        byRule: { 按年月归档: 5, 视频归档: 3, 截图归档: 1 },
      },
    }),
    preview_sort: () => ({
      previews: structuredClone(PREVIEWS),
      stats: {
        total: PREVIEWS.length,
        matched: PREVIEWS.filter((p) => p.action === 'Move').length,
        skipped: 1,
        unmatched: PREVIEWS.filter((p) => p.action === 'Unmatched').length,
        totalSize: PREVIEWS.reduce((a, p) => a + p.size, 0),
        byRule: { 按年月归档: 5, 视频归档: 3, 截图归档: 1 },
      },
    }),
    load_image_thumbnail: () => THUMB_URI,
    save_settings: () => null,
    save_rules: () => 'C:\\mock\\rules.toml',
    save_rules_to: () => 'D:\\mock\\rules.toml',
    clear_cache: () => 128,
    undo_last: () => ({ restored: 0, removed: 0, dropped: 0, failed: 0, messages: [] }),
    reveal_path: () => null,
    open_external: () => null,

    edit_get: () => ({ params: {}, hash: '', edited: false }),
    edit_save: () => 'mockhash',
    edit_reset: () => null,
    edit_export: (args) => ({
      path: `D:/Photos/preview${args?.options?.suffix || '_edit'}.jpg`,
      bytes: 48213,
      assetId: 'mock-export',
    }),

    library_roots: () => [
      { id: 1, path: 'D:\\Photos', addedAt: '2024-03-01T09:00:00', enabled: true, count: ASSETS.length },
    ],
    library_add_root: () => 1,
    library_remove_root: () => null,

    timeline_index: (args) => {
      const items = filtered(args?.filters);
      // 年份入口不跟随筛选，和后端行为保持一致
      const years = [...new Set(ASSETS.map((asset) => asset.takenAt.slice(0, 4)))].sort().reverse();
      const deviceMap = new Map();
      for (const asset of items) {
        if (!asset.device) continue;
        deviceMap.set(asset.device, (deviceMap.get(asset.device) || 0) + 1);
      }
      return {
        buckets: buckets(items),
        total: items.length,
        videos: items.filter((a) => a.kind === 'video').length,
        photos: items.filter((a) => a.kind !== 'video').length,
        raw: items.filter((a) => a.kind === 'raw').length,
        devices: [...deviceMap].map(([key, count]) => ({ key, count })),
        years,
      };
    },

    assets_page: (args) => {
      const items = filtered(args?.filters);
      const offset = Number(String(args?.cursor || 'offset:0').replace('offset:', '')) || 0;
      const limit = args?.limit || 200;
      const slice = items.slice(offset, offset + limit);
      const next = offset + limit < items.length ? `offset:${offset + limit}` : null;
      return { items: structuredClone(slice), nextCursor: next, total: items.length };
    },

    asset_detail: (args) => {
      const asset = ASSETS.find((entry) => entry.id === args.id);
      if (!asset) throw new Error('资产不存在');
      return structuredClone(asset);
    },

    asset_neighbors: (args) => {
      const items = filtered(args?.filters);
      const index = items.findIndex((entry) => entry.id === args.id);
      return {
        prev: index > 0 ? items[index - 1].id : null,
        next: index >= 0 && index < items.length - 1 ? items[index + 1].id : null,
        position: index + 1,
        total: items.length,
      };
    },

    assets_window: (args) => {
      const items = filtered(args?.filters);
      const total = items.length;
      const offset = Math.min(total, Math.max(0, Number(args?.offset) || 0));
      const limit = Math.min(500, Math.max(1, Number(args?.limit) || 80));
      return { items: structuredClone(items.slice(offset, offset + limit)), offset, total };
    },

    asset_stack: (args) => ASSETS.filter((entry) => entry.id === args.id).map((e) => structuredClone(e)),

    set_flag: (args) => {
      const bit = args.flag === 'favorite' ? 1 : 2;
      for (const asset of ASSETS) {
        if (!args.ids.includes(asset.id)) continue;
        asset.flags = args.on ? asset.flags | bit : asset.flags & ~bit;
      }
      return args.ids.length;
    },

    albums_list: () => structuredClone(ALBUMS),
    album_create: (args) => {
      const album = {
        id: `al_${Date.now()}`,
        name: args.name,
        kind: 'manual',
        coverId: null,
        queryJson: null,
        createdAt: new Date().toISOString(),
        count: 0,
      };
      ALBUMS.push(album);
      ALBUM_ITEMS[album.id] = [];
      return structuredClone(album);
    },
    album_rename: (args) => {
      const album = ALBUMS.find((entry) => entry.id === args.id);
      if (album) album.name = args.name;
      return null;
    },
    album_delete: (args) => {
      const index = ALBUMS.findIndex((entry) => entry.id === args.id);
      if (index >= 0) ALBUMS.splice(index, 1);
      delete ALBUM_ITEMS[args.id];
      return null;
    },
    album_add: (args) => {
      ALBUM_ITEMS[args.albumId] = [...new Set([...(ALBUM_ITEMS[args.albumId] || []), ...args.ids])];
      const album = ALBUMS.find((entry) => entry.id === args.albumId);
      if (album) album.count = ALBUM_ITEMS[args.albumId].length;
      return args.ids.length;
    },
    album_remove: (args) => {
      ALBUM_ITEMS[args.albumId] = (ALBUM_ITEMS[args.albumId] || []).filter(
        (id) => !args.ids.includes(id)
      );
      return args.ids.length;
    },

    thumb_stats: () => [1284, 96 * 1024 * 1024],
    thumb_gc: () => 0,
    diagnose_file: () => [
      { tier: 'T1 原生解码', result: '失败：不支持的格式' },
      { tier: 'T2 内嵌预览', result: '成功 184320 字节' },
      { tier: 'T3 系统缩略图', result: '成功 96256 字节' },
      { tier: 'T4 ffmpeg', result: '不可用：未找到 ffmpeg' },
    ],
  };

  window.__TAURI__ = {
    core: {
      invoke: (cmd, args) => {
        const fn = handlers[cmd];
        if (!fn) {
          console.warn('[mock] 未模拟的命令', cmd, args);
          return Promise.resolve(null);
        }
        try {
          return Promise.resolve(fn(args));
        } catch (error) {
          return Promise.reject(String(error));
        }
      },
    },
    event: { listen: () => Promise.resolve(() => {}) },
    dialog: { open: () => Promise.resolve('D:\\Photos') },
  };
})();
