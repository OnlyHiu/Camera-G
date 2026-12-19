/* 真实应用诊断：通过 WebView2 远程调试端口执行 JS / 截图
 *
 * 启动应用前设置：
 *   $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS='--remote-debugging-port=9222'
 *
 * 用法：
 *   node tools/cdp.mjs eval "document.title"
 *   node tools/cdp.mjs shot .ui/x.png
 */

const port = process.env.CDP_PORT || '9222';

const list = await fetch(`http://127.0.0.1:${port}/json/list`).then((r) => r.json());
const pages = list.filter((t) => t.type === 'page' && !t.url.startsWith('devtools'));
// 同一端口可能还有其它页面（例如 Edge 自己的对话框）：用 CDP_MATCH 指定 URL 片段
const match = process.env.CDP_MATCH || '';
const matched = match ? pages.filter((t) => t.url.includes(match)) : pages;
const target = matched[0] || pages[0];
if (!target) {
  console.error('no page target', JSON.stringify(list));
  process.exit(1);
}

const ws = new WebSocket(target.webSocketDebuggerUrl);
let seq = 0;
const pending = new Map();
const exceptions = [];

ws.addEventListener('message', (event) => {
  const msg = JSON.parse(event.data);
  if (msg.id && pending.has(msg.id)) {
    const { resolve, reject } = pending.get(msg.id);
    pending.delete(msg.id);
    if (msg.error) reject(new Error(JSON.stringify(msg.error)));
    else resolve(msg.result);
    return;
  }
  if (msg.method === 'Runtime.exceptionThrown') {
    const d = msg.params.exceptionDetails;
    exceptions.push(d.exception?.description || d.text);
  }
  if (msg.method === 'Log.entryAdded' && msg.params.entry.level === 'error') {
    exceptions.push(msg.params.entry.text);
  }
});

const send = (method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = ++seq;
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, method, params }));
  });

await new Promise((resolve, reject) => {
  ws.addEventListener('open', resolve, { once: true });
  ws.addEventListener('error', reject, { once: true });
});

await send('Runtime.enable');
await send('Log.enable');
await send('Page.enable');

const [mode, arg] = process.argv.slice(2);

if (mode === 'shot') {
  const res = await send('Page.captureScreenshot', { format: 'png' });
  const fs = await import('node:fs');
  fs.writeFileSync(arg, Buffer.from(res.data, 'base64'));
  console.log(`saved ${arg}`);
} else if (mode === 'file') {
  const fs = await import('node:fs');
  const expression = fs.readFileSync(arg, 'utf8');
  const res = await send('Runtime.evaluate', {
    expression,
    awaitPromise: true,
    returnByValue: true,
    userGesture: true,
  });
  if (res.exceptionDetails) {
    console.log('EXCEPTION:', res.exceptionDetails.exception?.description || res.exceptionDetails.text);
  } else {
    console.log(JSON.stringify(res.result?.value ?? res.result, null, 2));
  }
  if (exceptions.length) console.log('CONSOLE:', exceptions.join('\n'));
} else if (mode === 'console') {
  await new Promise((r) => setTimeout(r, Number(arg) || 2000));
  console.log(exceptions.join('\n---\n') || '(no errors)');
} else {
  const expression = arg || mode || '1+1';
  const res = await send('Runtime.evaluate', {
    expression,
    awaitPromise: true,
    returnByValue: true,
    userGesture: true,
  });
  if (res.exceptionDetails) {
    console.log('EXCEPTION:', res.exceptionDetails.exception?.description || res.exceptionDetails.text);
  } else {
    console.log(JSON.stringify(res.result?.value ?? res.result, null, 2));
  }
  if (exceptions.length) console.log('CONSOLE:', exceptions.join('\n'));
}

ws.close();
