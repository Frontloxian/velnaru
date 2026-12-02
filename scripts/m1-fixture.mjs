// Local acceptance-test server. Never contacts the Internet.
import { createHash } from "node:crypto";
import { createServer } from "node:http";

const payload = Buffer.alloc(8 * 1024 * 1024);
for (let i = 0; i < payload.length; i++) payload[i] = (i ^ (i >>> 8) ^ (i >>> 17)) & 255;
const hash = createHash("sha256").update(payload).digest("hex");
const etag = `"${hash}"`;
let failedOnce = false;

const server = createServer((request, response) => {
  if (request.method !== "GET" || !["/file.bin", "/no-range.bin", "/retry.bin"].includes(request.url)) {
    response.writeHead(404).end();
    return;
  }
  if (request.url === "/retry.bin" && !failedOnce) {
    failedOnce = true;
    response.writeHead(503).end();
    console.log("/retry.bin → 503 (retry should succeed)");
    return;
  }
  const start = /^bytes=(\d+)-$/.exec(request.headers.range ?? "");
  const supportsRanges = request.url !== "/no-range.bin";
  const ranged = supportsRanges && start && request.headers["if-range"] === etag;
  let offset = ranged ? Number(start[1]) : 0;
  if (offset >= payload.length) {
    response.writeHead(416, { "Content-Range": `bytes */${payload.length}` }).end();
    return;
  }
  const headers = {
    "Content-Type": "application/octet-stream", "Content-Length": payload.length - offset,
    "Accept-Ranges": supportsRanges ? "bytes" : "none", ETag: etag,
  };
  if (ranged) headers["Content-Range"] = `bytes ${offset}-${payload.length - 1}/${payload.length}`;
  const status = ranged ? 206 : 200;
  console.log(`${request.url} ${request.headers.range ?? "full"} → ${status} (offset ${offset})`);
  response.writeHead(status, headers);
  const timer = setInterval(() => {
    if (response.writableNeedDrain) return;
    const next = Math.min(offset + 64 * 1024, payload.length);
    response.write(payload.subarray(offset, next));
    offset = next;
    if (offset === payload.length) response.end();
  }, 180);
  response.once("close", () => clearInterval(timer));
});

server.listen(18765, "127.0.0.1", () => {
  console.log("Fixture: http://127.0.0.1:18765/file.bin");
  console.log(`SHA-256 for all successful fixtures: ${hash}`);
});
