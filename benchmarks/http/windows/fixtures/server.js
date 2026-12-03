const http = require('http');
const dbPath = process.argv[2] || '';
const port = parseInt(process.argv[3] || '18080', 10);
let db = null;
let readStmt = null;
let writeStmt = null;
try {
  const sqlite = require('node:sqlite');
  if (dbPath && sqlite && sqlite.DatabaseSync) {
    db = new sqlite.DatabaseSync(dbPath);
    db.exec('PRAGMA busy_timeout=3000');
    readStmt = db.prepare('SELECT id, title, body FROM notes WHERE tag = ? ORDER BY id');
    writeStmt = db.prepare('UPDATE notes SET body = ? WHERE id = 1');
  }
} catch (_) {}

const counts = new WeakMap();
const server = http.createServer((req, res) => {
  const count = (counts.get(req.socket) || 0) + 1;
  counts.set(req.socket, count);
  const close = (req.headers.connection || '').toLowerCase() === 'close' || count >= 64;
  const reqId = req.headers['x-request-id'] || '';

  if (req.method === 'GET' && req.url === '/slow') {
    setTimeout(() => {
      res.writeHead(200, {
        'Content-Type': 'text/plain',
        'Content-Length': '4',
        'X-Request-Id': reqId,
        'Connection': close ? 'close' : 'keep-alive',
      });
      res.end('slow');
    }, 20);
    return;
  }

  if (req.method === 'GET' && req.url === '/bench') {
    res.writeHead(200, {
      'Content-Type': 'text/plain',
      'Content-Length': '2',
      'X-Request-Id': reqId,
      'Connection': close ? 'close' : 'keep-alive',
    });
    res.end('ok');
    return;
  }
  if (req.method === 'GET' && req.url === '/json') {
    const body = JSON.stringify({ ok: 1, n: 42, items: ['alpha', 'beta', 'gamma'] });
    res.writeHead(200, {
      'Content-Type': 'application/json',
      'Content-Length': Buffer.byteLength(body),
      'X-Request-Id': reqId,
      'Connection': close ? 'close' : 'keep-alive',
    });
    res.end(body);
    return;
  }
  if (req.method === 'POST' && req.url === '/echo') {
    const chunks = [];
    req.on('data', c => chunks.push(c));
    req.on('end', () => {
      const body = Buffer.concat(chunks);
      res.writeHead(200, {
        'Content-Type': 'text/plain',
        'Content-Length': body.length,
        'X-Request-Id': reqId,
        'Connection': close ? 'close' : 'keep-alive',
      });
      res.end(body);
    });
    return;
  }
  if (req.method === 'GET' && req.url === '/notes' && readStmt) {
    const rows = readStmt.all('bench');
    const body = JSON.stringify(rows);
    res.writeHead(200, {
      'Content-Type': 'application/json',
      'Content-Length': Buffer.byteLength(body),
      'X-Request-Id': reqId,
      'Connection': close ? 'close' : 'keep-alive',
    });
    res.end(body);
    return;
  }
  if (req.method === 'POST' && req.url === '/notes' && writeStmt) {
    const chunks = [];
    req.on('data', c => chunks.push(c));
    req.on('end', () => {
      writeStmt.run(Buffer.concat(chunks).toString('utf8'));
      res.writeHead(200, {
        'Content-Type': 'text/plain',
        'Content-Length': '2',
        'X-Request-Id': reqId,
        'Connection': close ? 'close' : 'keep-alive',
      });
      res.end('ok');
    });
    return;
  }
  res.writeHead(404, { 'Content-Length': '0', 'Connection': 'close' });
  res.end();
});
server.on('connection', socket => counts.set(socket, 0));
server.listen(port, '127.0.0.1');
