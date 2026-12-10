const http = require("http");
const port = Number(process.env.PORT || 18080);
const server = http.createServer((req, res) => {
  if (req.url === "/health") {
    res.writeHead(200, { "Content-Type": "application/json" });
    res.end('{"status":"ok"}');
  } else {
    res.writeHead(200, { "Content-Type": "text/plain" });
    res.end("hello");
  }
});
server.listen(port, "127.0.0.1");
