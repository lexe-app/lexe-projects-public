import { createCipheriv, hkdfSync, randomBytes } from "node:crypto";
import { readdir, readFile } from "node:fs/promises";
import { createServer, type RequestListener } from "node:http";
import type { AddressInfo } from "node:net";

const out = new URL("../out/", import.meta.url);
const loadedHeaders = await readFile(new URL("headers.json", out), "utf8");
const headers: Record<string, string> = JSON.parse(loadedHeaders);
const shell = await readFile(new URL("index.html", out));
const assets = await Promise.all(
  (await readdir(new URL("assets/", out))).map(async (name) => ({
    path: `/assets/${name}`,
    data: await readFile(new URL(`assets/${name}`, out)),
    type: name.endsWith(".js") ? "text/javascript" : "text/css",
  })),
);

export async function startServer() {
  const id = randomBytes(16).toString("hex");
  const key = randomBytes(32);
  const keyString = key.toString("base64url");
  const path = `/${id}`;
  const sharePath = `/api/shares${path}`;
  const reportPath = `${sharePath}/report`;
  const requests: { method: string; path: string; containsKey: boolean }[] = [];
  const reports: {
    matches: boolean;
    hasCookie: boolean;
    hasReferrer: boolean;
  }[] = [];
  const sinkRequests: string[] = [];
  let sealed = Buffer.alloc(0);
  let status = 200;
  let oversized = false;
  let reportStatus = 204;

  const sink = await listen((req, res) => {
    sinkRequests.push(req.method ?? "");
    res.writeHead(200, { "Content-Type": "text/html" });
    res.end("<!doctype html><title>Local sink</title>");
  });

  try {
    const viewer = await listen(async (req, res) => {
      const body: Buffer[] = [];
      for await (const chunk of req) body.push(chunk);
      const received = Buffer.concat(body).toString("utf8");
      const method = req.method ?? "";
      const url = req.url ?? "";
      requests.push({
        method,
        path: url.replaceAll(keyString, "[key]"),
        containsKey: JSON.stringify([
          req.url,
          req.rawHeaders,
          received,
        ]).includes(keyString),
      });
      if (method === "GET" && (url === path || url.startsWith(`${path}?`))) {
        res.writeHead(200, headers);
        res.end(shell);
      } else if (method === "GET" && url === sharePath) {
        res.writeHead(status, {
          "Content-Type": "application/octet-stream",
          "Cache-Control": "no-store",
          ...(oversized && { "Content-Length": 32 * 1024 * 1024 + 1 }),
        });
        res.end(status === 200 ? sealed : undefined);
      } else if (method === "POST" && url === reportPath) {
        reports.push({
          matches: received === JSON.stringify({ id, key: keyString }),
          hasCookie: "cookie" in req.headers,
          hasReferrer: "referer" in req.headers,
        });
        res.writeHead(reportStatus, { "Cache-Control": "no-store" }).end();
      } else {
        const asset = assets.find((asset) => asset.path === url);
        if (method === "GET" && asset) {
          res.writeHead(200, {
            "Content-Type": asset.type,
            "X-Content-Type-Options": "nosniff",
          });
          res.end(asset.data);
        } else {
          res.writeHead(404).end();
        }
      }
    });

    return {
      headers,
      origin: viewer.origin,
      sink: sink.origin,
      path,
      sharePath,
      reportPath,
      assetPaths: assets.map(({ path }) => path),
      requests,
      reports,
      sinkRequests,
      link: (mode?: "missing" | "wrong") => {
        const otherKey = Buffer.from(key);
        otherKey[0] ^= 1;
        const fragment =
          mode === "missing"
            ? ""
            : mode === "wrong"
              ? `#k=${otherKey.toString("base64url")}`
              : `#k=${keyString}`;
        return `${viewer.origin}${path}${fragment}`;
      },
      document: (
        type: string,
        data: string | Buffer,
        title = "Shared fixture",
        name = "sample.txt",
      ) => {
        sealed = seal(key, name, title, type, data);
      },
      corrupt: () => {
        sealed[sealed.length - 1] ^= 1;
      },
      unknown: () => {
        sealed[0] = 2;
      },
      overlong: () => {
        oversized = true;
      },
      stop: (code: number) => {
        status = code;
      },
      reportStatus: (code: number) => {
        reportStatus = code;
      },
      close: () => Promise.all([viewer.close(), sink.close()]),
    };
  } catch (error) {
    await sink.close();
    throw error;
  }
}

function seal(
  key: Buffer,
  name: string,
  title: string,
  type: string,
  data: string | Buffer,
) {
  // Use Node's independent HKDF and GCM APIs to produce browser fixtures.
  const info = randomBytes(32);
  const salt = Buffer.alloc(32);
  salt.write("LEXE-REALM::AesMasterKey");
  const derived = Buffer.from(hkdfSync("sha256", key, salt, info, 32));
  const cipher = createCipheriv("aes-256-gcm", derived, Buffer.alloc(12));
  cipher.setAAD(
    Buffer.concat([
      Buffer.from([0]),
      info,
      Buffer.from([1, 17]),
      Buffer.from("lexe.bot/share/v1"),
    ]),
  );
  const fields = [name, title, type].map((field) => {
    const bytes = Buffer.from(field);
    const length = Buffer.alloc(4);
    length.writeUInt32BE(bytes.length);
    return Buffer.concat([length, bytes]);
  });
  const ciphertext = cipher.update(
    Buffer.concat([...fields, Buffer.from(data)]),
  );
  return Buffer.concat([
    Buffer.from([1, 0]),
    info,
    ciphertext,
    cipher.final(),
    cipher.getAuthTag(),
  ]);
}

async function listen(handler: RequestListener) {
  const server = createServer(handler);
  await new Promise<void>((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  return {
    origin: `http://127.0.0.1:${(server.address() as AddressInfo).port}`,
    close: () =>
      new Promise<void>((resolve, reject) => {
        server.close((error) => (error ? reject(error) : resolve()));
        server.closeAllConnections();
      }),
  };
}
