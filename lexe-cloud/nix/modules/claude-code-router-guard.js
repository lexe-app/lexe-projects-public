// Preloaded through NODE_OPTIONS by the image's `ccr` (`lexe-bot.nix`):
// refuses, before the router or any hook of its sees it, every request a
// web page could make, as the profile's proxies do (their
// `refuse-web-pages.patch`): one with `Origin` or `Sec-Fetch-Site`, or whose
// `Host` is not this server's port on loopback.
"use strict";
const http = require("node:http");

// Only in the router's own processes, such as the server `ccr code` starts:
// NODE_OPTIONS also reaches `ccr code`'s Claude Code and what it runs.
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
