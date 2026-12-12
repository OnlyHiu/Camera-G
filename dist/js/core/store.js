/* core/store.js — 单一状态源 */

export const DEFAULT_FILTERS = {
  rootId: null,
  kind: null,
  year: null,
  month: null,
  device: null,
  albumId: null,
  favorites: false,
  hidden: false,
  sort: 'takenDesc',
  q: '',
};

export const state = {
  view: 'gallery',
  deskStep: 'import',

  photos: [],
  previews: [],
  stats: null,
  rules: [],
  mode: 'Move',

  /* 整理台的条目来源：扫描目录后由后端按索引计算计划 */
  scanRoot: '',
  scanTotal: 0,
  scanTruncated: false,

  /* 设置与导入页的文件夹列表（与整理台的 sourcePath 无关） */
  settings: null,
  importPaths: [],
  importRoots: [],

  busy: 0,
  hasUndo: false,

  fileFilter: '',
  previewFilter: '',

  thumbObserver: null,
  thumbCache: new Map(),

  /* --- 相册 --- */
  library: {
    filters: { ...DEFAULT_FILTERS },
    index: null,
    items: [],
    cursor: null,
    total: 0,
    done: false,
    loading: false,
    error: '',
  },
  density: 'normal',
  selection: new Set(),
  selectionAnchor: null,
  albumView: null,
  albums: [],
  viewer: { open: false, id: null },
};
