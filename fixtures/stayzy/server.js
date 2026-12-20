// Disposable local preview server for ZENO tests. Binds to loopback only and
// serves a page containing the project marker the broker verifies.
const http = require("http");
const port = Number(process.env.PORT || 5173);
http
  .createServer((_req, res) => {
    res.writeHead(200, { "content-type": "text/html" });
    res.end('<!doctype html><title>Stayzy (fixture)</title><meta name="zeno-project-marker" content="stayzy-fixture-7f3a"><h1>Stayzy booking (fixture)</h1>');
  })
  .listen(port, "127.0.0.1", () => console.log(`stayzy fixture ready on http://127.0.0.1:${port}/`));