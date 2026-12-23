// The image's `ccr` wrapper loads this guard through NODE_OPTIONS
// (`lexe-bot.nix`). Before the router or its hooks see a request, the guard
// rejects it if it carries `Origin` or `Sec-Fetch-Site`, or if `Host` does
// not name this server's port on loopback. The proxies apply the same
// checks in their `refuse-web-pages.patch` files.
"use strict";
const http = require("node:http");

// Claude Code and its child processes inherit NODE_OPTIONS from
// `ccr code` too, so apply the guard only in router processes.
if (process.argv[1]?.endsWith("/lib/claude-code-router/dist/cli.js")) {
  const emit = http.Server.prototype.emit;
  http.Server.prototype.emit = function (event, req, res) {
    if (event === "request") {
      const { port } = this.address();
      const hosts = [`127.0.0.1:${port}`, `localhost:${port}`, `[::1]:${port}`];
      const { host, origin, "sec-fetch-site": fetchSite } = req.headers;
      if (!hosts.includes(host?.toLowerCase()) || origin !== undefined || fetchSite !== undefined) {
        res.writeHead(403, { "content-type": "text/plain; charset=utf-8" });
        res.end("not for web pages\n");
        return true;
      }
    }
    return emit.apply(this, arguments);
  };
}
