/* 仅用于本地视觉预览的静态服务器：
 *  - /preview  把 mock 桥接与自动操作脚本注入 dist/index.html
 *  - 其它路径  直接从仓库根目录读文件
 * 不参与应用构建，也不打包进二进制。
 */
import http from 'node:http';
import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const PORT = Number(process.env.PREVIEW_PORT || 4173);

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.woff2': 'font/woff2',
  '.txt': 'text/plain; charset=utf-8',
  '.toml': 'text/plain; charset=utf-8',
};

const server = http.createServer(async (req, res) => {
  const url = new URL(req.url, 'http://127.0.0.1');

  try {
    if (url.pathname === '/preview' || url.pathname === '/preview.html') {
      let html = await fs.readFile(path.join(ROOT, 'dist', 'index.html'), 'utf8');
      html = html.replaceAll('href="styles/', 'href="/dist/styles/');
      html = html.replace(
        '<script type="module" src="js/main.js"></script>',
        [
          '<script src="/tools/mock-tauri.js"></script>',
          '<script type="module" src="/dist/js/main.js"></script>',
          '<script src="/tools/preview-auto.js"></script>',
        ].join('\n')
      );
      res.writeHead(200, { 'Content-Type': MIME['.html'], 'Cache-Control': 'no-store' });
      res.end(html);
      return;
    }

    const file = path.join(ROOT, decodeURIComponent(url.pathname));
    if (!file.startsWith(ROOT)) {
      res.writeHead(403).end('forbidden');
      return;
    }

    const data = await fs.readFile(file);
    res.writeHead(200, {
      'Content-Type': MIME[path.extname(file)] || 'application/octet-stream',
      'Cache-Control': 'no-store',
    });
    res.end(data);
  } catch {
    res.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' });
    res.end('not found');
  }
});

server.listen(PORT, '127.0.0.1', () => {
  console.log(`preview server: http://127.0.0.1:${PORT}/preview`);
});
