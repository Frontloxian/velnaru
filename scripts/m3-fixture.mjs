// Local Windows smoke-test server. No Internet requests.
import { createHash } from 'node:crypto';
import { createServer } from 'node:http';

const payload = Buffer.alloc(18 * 1024 * 1024);
for (let i = 0; i < payload.length; i++) payload[i] = (i ^ (i >>> 8) ^ (i >>> 17)) & 255;
const hash = createHash('sha256').update(payload).digest('hex');
const etag = `"${hash}"`;
const paths = new Set(['/parallel.bin', '/fallback.bin', '/no-range.bin', '/cap.bin']);
let sabotaged = false;
let active = 0;

const server = createServer((request, response) => {
  const path = request.url;
  if (request.method !== 'GET' || !paths.has(path)) return response.writeHead(404).end();
  const range = /^bytes=(\d+)-(\d*)$/.exec(request.headers.range ?? '');
  const ranged = path !== '/no-range.bin' && range && request.headers['if-range'] === etag;
  const start = ranged ? Number(range[1]) : 0;
  const end = ranged && range[2] ? Number(range[2]) : payload.length - 1;
  if (start > end || end >= payload.length) {
    return response.writeHead(416, { 'Content-Range': `bytes */${payload.length}` }).end();
  }
  const headers = {
    'Content-Type': 'application/octet-stream', 'Content-Length': end - start + 1,
    'Accept-Ranges': path === '/no-range.bin' ? 'none' : 'bytes', ETag: etag,
  };
  if (ranged) headers['Content-Range'] = `bytes ${start}-${end}/${payload.length}`;
  // Reject a later batch after the first 6 MiB have been written as a verified prefix.
  if (path === '/fallback.bin' && ranged && range[2] && start >= 6 * 1024 * 1024 && !sabotaged) {
    sabotaged = true;
    headers.ETag = '"wrong-validator"';
    console.log('Intentionally sending a wrong ETag; expect single-stream resume at 6291456.');
  }
  const status = ranged ? 206 : 200;
  console.log(`${path} ${request.headers.range ?? 'full'} -> ${status} (${++active} open responses)`);
  response.writeHead(status, headers);
  response.flushHeaders();
  let offset = start;
  const timer = setInterval(() => {
    if (response.writableNeedDrain) return;
    const next = Math.min(offset + 256 * 1024, end + 1);
    response.write(payload.subarray(offset, next));
    offset = next;
    if (offset > end) response.end();
  }, 60);
  response.once('close', () => { active--; clearInterval(timer); });
});
server.listen(Number(process.argv[2] ?? 18766), '127.0.0.1', () => {
  console.log(`M3 fixture: http://127.0.0.1:${server.address().port}/parallel.bin`);
  console.log(`SHA-256 for every completed fixture: ${hash}`);
});
