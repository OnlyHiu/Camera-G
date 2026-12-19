/* 仅用于本地视觉预览：按 query 自动切视图/步骤、填充示例数据、打开查看器 */
(() => {
  const params = new URLSearchParams(location.search);
  const view = params.get('view') || 'gallery';
  const step = params.get('step') || '';
  const seed = params.get('seed') === '1';
  const clickTarget = params.get('click') || '';
  const openViewer = params.get('open') === '1';
  const pick = params.get('pick') || '';
  const edit = params.get('edit') === '1';
  const select = params.get('select') === '1';
  const perf = params.get('perf') === '1';
  const year = params.get('year') || '';
  const theme = params.get('theme') || '';
  const scroll = Number(params.get('scroll') || 0);

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const click = (sel) => {
    const node = document.querySelector(sel);
    if (node) node.click();
    return Boolean(node);
  };

  async function run() {
    await sleep(300);

    if (theme) document.documentElement.dataset.theme = theme;
    if (scroll) {
      const strip = document.querySelector('#galleryScroll');
      if (strip) strip.scrollTop = scroll;
      await sleep(500);
    }

    if (seed) {
      click('[data-view="desk"]');
      click('[data-step="import"]');
      click('#btnScan');
      await sleep(400);
      click('[data-step="plan"]');
      click('#btnPreview');
      await sleep(400);
    }

    click(`[data-view="${view}"]`);
    if (step) click(`[data-step="${step}"]`);
    await sleep(350);

    if (year) {
      click(`#yearIndex [data-year="${year}"]`);
      await sleep(700);
    }

    if (select) {
      const tiles = [...document.querySelectorAll('#timeline .tile')];
      tiles[1]?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
      tiles[4]?.dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }));
      tiles[7]?.dispatchEvent(new MouseEvent('click', { bubbles: true, ctrlKey: true }));
    }

    if (openViewer) {
      const tiles = [...document.querySelectorAll('#timeline .tile')];
      const tile = pick
        ? tiles.find((t) => (t.querySelector('img')?.alt || '').includes(pick))
        : tiles[0];
      if (tile) {
        tile.dispatchEvent(new MouseEvent('dblclick', { bubbles: true }));
        await sleep(800);
      }
    }

    if (edit) {
      click('#viewerEdit');
      await sleep(900);
      click('[data-tab="presets"]');
      await sleep(900);
    }

    if (clickTarget) {
      await sleep(150);
      click(`#${clickTarget}`);
    }

    if (perf) {
      const long = [];
      try {
        new PerformanceObserver((list) => {
          for (const entry of list.getEntries()) long.push(entry.duration);
        }).observe({ entryTypes: ['longtask'] });
      } catch {
        /* 浏览器不支持就算了 */
      }
      await sleep(4000);
      const max = long.length ? Math.round(Math.max(...long)) : 0;
      const tiles = document.querySelectorAll('#timeline .tile').length;
      const rows = document.querySelectorAll('#timeline .tl-row').length;
      const tableRows = document.querySelectorAll('#fileBody tr').length;
      const box = document.createElement('div');
      box.style.cssText =
        'position:fixed;left:16px;top:16px;z-index:9999;background:#000;color:#fff;' +
        'font:14px monospace;padding:14px 18px;white-space:pre;line-height:1.6';
      box.textContent =
        `longtasks = ${long.length}\nmax = ${max} ms\ntiles = ${tiles}\nrows = ${rows}\ntable = ${tableRows}`;
      document.body.appendChild(box);
      document.title = `PERF longtasks=${long.length} max=${max}ms tiles=${tiles} rows=${rows} table=${tableRows}`;
    }
  }

  run();
})();
