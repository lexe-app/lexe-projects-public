import { readFile } from "node:fs/promises";
import { test as base, expect, type Page } from "playwright/test";
import { startServer } from "./server.ts";

type ShareServer = Awaited<ReturnType<typeof startServer>>;

const test = base.extend<{ share: ShareServer }>({
  share: async ({ context }, use) => {
    const share = await startServer();
    try {
      await context.route("**/*", (route) => {
        const { origin } = new URL(route.request().url());
        return origin === share.origin || origin === share.sink
          ? route.continue()
          : route.abort();
      });
      await use(share);
    } finally {
      await share.close();
    }
  },
});

test("opens text with a private request and the built headers", async ({
  page,
  share,
}) => {
  const title = '<img src="/from-title" onerror="alert(1)">';
  const filename = "../report?.txt";
  const contents = "<b>Private text</b>\nLast line";
  share.document("text/plain; charset=utf-8", contents, title, filename);
  const response = await open(page, share);

  await expect(page.getByRole("heading", { name: title })).toBeVisible();
  await expect(page.locator("#filename")).toHaveText(filename);
  await expect(page.locator("#preview pre")).toHaveText(contents, {
    useInnerText: true,
  });
  await expect(page.locator("img")).toHaveCount(0);
  expect(await response?.headerValue("set-cookie")).toBeNull();
  for (const [header, value] of Object.entries(share.headers)) {
    expect(await response?.headerValue(header)).toBe(value);
  }
  const policy = share.headers["Content-Security-Policy"].replace(
    /; frame-ancestors [^;]+/,
    "",
  );
  await expect(
    page.locator("meta[http-equiv='Content-Security-Policy']"),
  ).toHaveAttribute("content", policy);
  await expect(page.locator("meta[name='robots']")).toHaveAttribute(
    "content",
    "noindex",
  );
  await expect(page.locator("meta[name='referrer']")).toHaveAttribute(
    "content",
    "no-referrer",
  );

  const download = page.waitForEvent("download");
  await page.getByRole("link", { name: "Download" }).click();
  const file = await download;
  expect(file.suggestedFilename()).toBe("_report_.txt");
  expect(await readFile(await file.path(), "utf8")).toBe(contents);
  expect(await page.evaluate(() => document.cookie)).toBe("");
  expectPrivateVisit(share);
});

test("renders Markdown without raw HTML, remote images or unsafe links", async ({
  page,
  share,
}) => {
  share.document(
    "text/markdown",
    `
# Example

A **bold** word and \`inline code\`.

- [Read this](${share.sink}/clicked)
- [JavaScript](javascript:alert%281%29)
- [Data](data:text/html,hello)

![Remote image](${share.sink}/image)
![<img src="${share.sink}/from-label">](${share.sink}/alt)

<img src="${share.sink}/raw">
<script>document.body.textContent = "script ran"</script>
`,
  );
  await open(page, share);
  await expect(page.getByRole("heading", { name: "Example" })).toBeVisible();
  await expect(page.locator("#preview strong")).toHaveText("bold");
  await expect(page.locator("#preview code")).toHaveText("inline code");
  await expect(page.locator("#preview img, #preview script")).toHaveCount(0);
  await expect(page.getByRole("link", { name: "JavaScript" })).toHaveCount(0);
  await expect(page.getByRole("link", { name: "Data" })).toHaveCount(0);
  const link = page.getByRole("link", { name: "Read this" });
  await expect(link).toHaveAttribute("rel", "noopener noreferrer");
  await expect(link).toHaveAttribute("target", "_blank");
  expectPrivateVisit(share);

  const opened = page.context().waitForEvent("page");
  await link.click();
  const tab = await opened;
  await expect(tab).toHaveTitle("Local sink");
  expect(await tab.evaluate(() => window.opener === null)).toBe(true);
  expect(share.sinkRequests).toEqual(["GET"]);
});

for (const format of ["png", "jpeg", "gif", "webp", "avif"]) {
  test(`renders ${format} as an image`, async ({ page, share }) => {
    const bytes = await readFile(
      new URL(`pixels/pixel.${format}`, import.meta.url),
    );
    share.document(`image/${format}`, bytes);
    await open(page, share);
    const image = page.getByRole("img", { name: "Shared fixture" });
    await expect(image).toBeVisible();
    await expect
      .poll(() =>
        image.evaluate((element: HTMLImageElement) => element.naturalWidth),
      )
      .toBe(1);
    await expect(image).toHaveAttribute("src", /^blob:/);
    await expect(page.getByRole("link", { name: "Download" })).toBeVisible();
    expectPrivateVisit(share);
  });
}

test("shows SVG as an image with scripts and external references inert", async ({
  page,
  share,
}) => {
  share.document(
    "image/svg+xml",
    `
    <svg xmlns="http://www.w3.org/2000/svg" width="30" height="30">
      <rect width="30" height="30" fill="green"/>
      <image href="${share.sink}/svg-image" width="10" height="10"/>
      <script>fetch("${share.sink}/svg-script")</script>
    </svg>`,
  );
  await open(page, share);
  const picture = page.getByRole("img", { name: "Shared fixture" });
  await expect
    .poll(() =>
      picture.evaluate((element: HTMLImageElement) => element.naturalWidth),
    )
    .toBe(30);
  await expect(page.locator("svg, iframe, object, embed")).toHaveCount(0);
  expectPrivateVisit(share);
});

test("offers native PDF opening without an opener when the browser supports it", async ({
  page,
  share,
  browserName,
}) => {
  const contents = samplePdf();
  share.document("application/pdf", contents, "PDF fixture", "sample.pdf");
  await open(page, share);
  await expect(page.getByRole("link", { name: "Download" })).toBeVisible();
  const pdf = page.getByRole("link", { name: "Open PDF" });
  const installed = await page.evaluate(() => navigator.pdfViewerEnabled);
  if (!installed && browserName === "webkit") {
    console.log("WebKit reports no native PDF viewer. Download is available.");
    await expect(pdf).toHaveCount(0);
    expectPrivateVisit(share);
    return;
  }

  await expect(pdf).toHaveAttribute("rel", "noopener noreferrer");
  await expect(pdf).toHaveAttribute("target", "_blank");
  const url = await pdf.evaluate((link: HTMLAnchorElement) => link.href);
  expect(url).toMatch(/^blob:/);

  // Linux WebKit can interrupt the new tab's navigation and report
  // the download on the original page despite pdfViewerEnabled.
  const opened = page.context().waitForEvent("page");
  const inline = opened.then((tab) => tab.waitForURL(url));
  const outcome =
    browserName === "webkit"
      ? Promise.any([inline, page.waitForEvent("download")])
      : inline;
  const [download] = await Promise.all([outcome, pdf.click()]);
  const tab = await opened;

  if (download) {
    expect(download.url()).toBe(url);
    expect(await readFile(await download.path(), "utf8")).toBe(contents);
    console.log("WebKit downloaded the PDF.");
  } else {
    await expect
      .poll(() => tab.evaluate(() => document.contentType))
      .toBe("application/pdf");
    console.log(`${browserName} opened the PDF inline.`);
  }
  if (!download || !tab.isClosed()) {
    expect(await tab.evaluate(() => window.opener === null)).toBe(true);
  }
  expect(new URL(page.url()).pathname).toBe(share.path);
  expectPrivateVisit(share);
});

test("shows the size and download for an unknown type", async ({
  page,
  share,
}) => {
  share.document(
    "application/x-unknown",
    "Some bytes",
    "Unknown file",
    "sample.xyz",
  );
  await open(page, share);
  await expect(
    page.getByRole("heading", { name: "Unknown file" }),
  ).toBeVisible();
  await expect(page.locator("#filename")).toHaveText("sample.xyz");
  await expect(page.locator("#preview")).toHaveText("10 bytes");
  await expect(page.getByRole("link", { name: "Download" })).toBeVisible();
  expectPrivateVisit(share);
});

test("removes HTML scripts, navigation, contact points and clobbering names", async ({
  page,
  share,
}) => {
  const sink = share.sink;
  share.document(
    "text/html",
    `<!doctype html>
    <html style="background:url(${sink}/root)" class="deck">
    <head>
      <style>@import "${sink}/style"; body { color: red }</style>
      <link rel="preconnect" href="${sink}">
      <meta http-equiv="refresh" content="0;url=${sink}/refresh">
      <base href="${sink}/">
    </head>
    <body id="body" onload="fetch('${sink}/load')">
      <h1>Static page</h1>
      <p id="querySelectorAll" style="color:blue" onclick="fetch('${sink}/event')">Text stays</p>
      <script>
        document.body.textContent = "script ran";
        fetch("${sink}/fetch");
        document.forms[0].submit();
        top.location = "${sink}/top";
        window.open("${sink}/popup");
        fetch("${sink}/key?" + parent.location.hash);
      </script>
      <script type="module" src="${sink}/module"></script>
      <script src="data:text/javascript,alert(1)"></script>
      <script data-kit src="/frame/chart.js"></script>
      <script type="application/json" src="${sink}/json">{"chart":1}</script>
      <noscript><script>document.body.textContent = "script ran"</script></noscript>
      <img src="${sink}/image" name="postMessage" attributionsrc="${sink}/attribution">
      <iframe src="${sink}/frame"></iframe><iframe srcdoc="<p>nested</p>"></iframe>
      <object data="${sink}/object"></object><embed src="${sink}/embed">
      <template><img src="${sink}/template"></template>
      <form action="${sink}/form" method="post" name="location">
        <p dir="rtl">Form text stays</p><input name="password"><button>Submit</button>
      </form>
      <p><a href="${sink}/link" target="_top" ping="${sink}/ping">Leave the frame</a></p>
      <p><a href="#body">Local link</a><a data-href="${sink}/fake">Forged link</a></p>
      <map><area href="${sink}/area"></map>
      <svg><a href="#body" xlink:href="${sink}/old">
        <animate attributeName="href" to="${sink}/animate"/>
        <set attributeName="onclick" to="alert(1)"/>
      </a></svg>
      <math><mtext href="${sink}/math">Math link</mtext></math>
      <figure class="chart" data-chart="bar" id="HouseChart"><figcaption>Chart caption</figcaption></figure>
    </body></html>`,
  );
  await open(page, share);
  const iframe = page.locator("iframe");
  await expect(iframe).toHaveAttribute("sandbox", "");
  await expect(iframe).toHaveAttribute("referrerpolicy", "no-referrer");
  const frame = page.frameLocator("iframe");
  await expect(
    frame.getByRole("heading", { name: "Static page" }),
  ).toBeVisible();
  const formText = frame.getByText("Form text stays");
  await expect(formText).toBeVisible();
  await expect(formText).toHaveAttribute("dir", "rtl");
  await expect(frame.getByText("Chart caption")).toBeVisible();
  await expect(
    frame.locator(
      "script, style, link, base, iframe, object, embed, template, form, input, button, img, a, area, svg, math, meta[http-equiv=refresh], [href], [src], [onload], [onclick], [ping], [attributionsrc], [data-href], [style], [id], [name=postMessage]",
    ),
  ).toHaveCount(0);
  await expect(frame.getByText("script ran")).toHaveCount(0);
  await frame.getByText("Leave the frame").click();
  await frame.getByText("Local link").click();
  await frame.getByText("Forged link").click();

  // No document message can replace the static preview.
  await page.evaluate(() => {
    window.postMessage("<h1>Unexpected replacement</h1>", "*");
  });
  await expect(
    frame.getByRole("heading", { name: "Static page" }),
  ).toBeVisible();
  expect(page.context().pages()).toHaveLength(1);
  expect(new URL(page.url()).pathname).toBe(share.path);
  expectPrivateVisit(share);
});

test("the frame's own policy and sandbox block connections and parent access", async ({
  page,
  share,
}) => {
  share.document("text/html", "<h1>Preview</h1>");
  await open(page, share);
  const frame = page.frameLocator("iframe");
  const body = frame.locator("body");
  await expect(frame.getByRole("heading", { name: "Preview" })).toBeVisible();
  const result = await body.evaluate((element, sink) => {
    const denied = (action: () => unknown) => {
      try {
        action();
        return false;
      } catch {
        return true;
      }
    };
    void fetch(`${sink}/fetch`).then(
      () => element.setAttribute("data-fetch", "allowed"),
      () => element.setAttribute("data-fetch", "blocked"),
    );
    const image = new Image();
    image.src = `${sink}/image`;
    element.append(image);
    const form = document.createElement("form");
    form.action = `${sink}/form`;
    form.method = "post";
    document.body.append(form);
    form.submit();
    const popupBlocked = window.open(`${sink}/popup`) === null;
    const parentAddressDenied = denied(() => parent.location.hash);
    const storageDenied = denied(() => localStorage.getItem("test"));
    denied(() => {
      if (top) top.location.href = `${sink}/top`;
    });
    return { popupBlocked, parentAddressDenied, storageDenied };
  }, share.sink);
  expect(result).toEqual({
    popupBlocked: true,
    parentAddressDenied: true,
    storageDenied: true,
  });
  await expect(body).toHaveAttribute("data-fetch", "blocked");
  await expect
    .poll(() =>
      body.locator("img").evaluate((image: HTMLImageElement) => ({
        complete: image.complete,
        width: image.naturalWidth,
      })),
    )
    .toEqual({ complete: true, width: 0 });
  await expect(frame.getByRole("heading", { name: "Preview" })).toBeVisible();
  expect(new URL(page.url()).pathname).toBe(share.path);
  expectPrivateVisit(share);
});

test.describe("with the viewer CSP bypassed", () => {
  test.use({ bypassCSP: true });

  test("keeps shared HTML inert during parsing", async ({ page, share }) => {
    share.document(
      "text/html",
      `<h1>Static preview</h1>
      <img src="${share.sink}/image"
        onerror="document.documentElement.dataset.sharedHandler = 'ran'">
      <link rel="stylesheet" href="${share.sink}/style">
      <video poster="${share.sink}/poster"></video>`,
    );
    await open(page, share);
    const frame = page.frameLocator("iframe");
    await expect(
      frame.getByRole("heading", { name: "Static preview" }),
    ).toBeVisible();
    await expect(frame.locator("img, link, video")).toHaveCount(0);
    await expect(page.locator("[data-shared-handler]")).toHaveCount(0);
    expectPrivateVisit(share);
  });
});

test("keeps the end of a wide HTML form while removing its controls", async ({
  page,
  share,
}) => {
  // Detect a native parse of the wide source without measuring time.
  await page.addInitScript(() => {
    const innerHTML = Object.getOwnPropertyDescriptor(
      Element.prototype,
      "innerHTML",
    )!;
    Object.defineProperty(HTMLTemplateElement.prototype, "innerHTML", {
      ...innerHTML,
      set(this: HTMLTemplateElement, source: string) {
        if (source.includes("<!---->"))
          performance.mark("wide-form-native-parse");
        innerHTML.set!.call(this, source);
      },
    });
  });
  share.document(
    "text/html",
    `<form>${"<!---->".repeat(100_000)}<p>Last child</p><input></form>`,
  );
  await open(page, share);
  const frame = page.frameLocator("iframe");
  await expect(frame.getByText("Last child")).toBeVisible();
  await expect(frame.locator("form, input")).toHaveCount(0);
  expect(
    await page.evaluate(
      () => performance.getEntriesByName("wide-form-native-parse").length,
    ),
  ).toBe(0);
  expectPrivateVisit(share);
});

test("bounds the depth of a shared HTML preview", async ({ page, share }) => {
  const count = 200_000;
  share.document(
    "text/html",
    "<div>".repeat(count - 1) +
      '<div dir="rtl">Deepest text</div>' +
      "</div>".repeat(count - 1) +
      "<p>After the nest</p>",
  );
  await open(page, share);

  const frame = page.frameLocator("iframe");
  const deepest = frame.locator('div[dir="rtl"]');
  await expect(deepest).toHaveText("Deepest text");
  await expect(deepest).toBeVisible();
  const paragraph = frame.locator("body > p");
  await expect(paragraph).toHaveText("After the nest");
  await expect(paragraph).toBeVisible();

  const depth = await deepest.evaluate((element) => {
    let depth = 0;
    for (
      let node: Element | null = element;
      node && node !== document.body;
      node = node.parentElement
    ) {
      depth++;
    }
    return depth;
  });
  expect(depth).toBeLessThanOrEqual(500);
  expectPrivateVisit(share);
});

test("reports only after a confirm, with cancel and retry", async ({
  page,
  share,
}) => {
  share.document("text/plain", "Fixture");
  await open(page, share);
  const report = page.getByRole("button", { name: "Report this page" });
  await report.focus();
  await page.keyboard.press("Enter");
  const dialog = page.getByRole("dialog");
  const cancel = dialog.getByRole("button", { name: "Cancel" });
  await expect(cancel).toBeFocused();
  await expect(dialog).toHaveAccessibleDescription(
    "Sending a report gives Lexe the link, so Lexe can read this document.",
  );
  expectPrivateVisit(share);
  await page.keyboard.press("Escape");
  await expect(dialog).toBeHidden();
  await expect(report).toBeFocused();

  await report.click();
  await cancel.click();
  await expect(dialog).toBeHidden();
  expectPrivateVisit(share);

  share.reportStatus(500);
  await report.click();
  await dialog.getByRole("button", { name: "Send report" }).click();
  await expect(
    page.getByText("The report could not be sent. Try again."),
  ).toBeVisible();
  share.reportStatus(204);
  await report.click();
  await dialog.getByRole("button", { name: "Send report" }).click();
  await expect(page.getByText("Report sent.")).toBeVisible();
  await expect(report).toBeDisabled();
  const posts = share.requests.filter(({ method }) => method === "POST");
  expect(posts).toEqual(
    Array.from({ length: 2 }, () => ({
      method: "POST",
      path: share.reportPath,
      containsKey: true,
    })),
  );
  expect(share.reports).toEqual(
    Array.from({ length: 2 }, () => ({
      matches: true,
      hasCookie: false,
      hasReferrer: false,
    })),
  );
  expectPrivateVisit(share, 2);
});

test("fits a phone, follows the system theme, and exposes the page controls", async ({
  page,
  share,
}) => {
  await page.setViewportSize({ width: 360, height: 670 });
  share.document("text/plain", "A".repeat(1_024), "Long word", "file.txt");
  await open(page, share);
  const colors = () =>
    page
      .locator("html")
      .evaluate((element) => getComputedStyle(element).backgroundColor);
  await page.emulateMedia({ colorScheme: "light" });
  const light = await colors();
  await page.emulateMedia({ colorScheme: "dark" });
  await expect.poll(colors).not.toBe(light);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBe(
    360,
  );
  const link = page.getByRole("link", { name: "Download" });
  await link.focus();
  await expect(link).toBeFocused();
  const download = page.waitForEvent("download");
  await page.keyboard.press("Enter");
  expect((await download).suggestedFilename()).toBe("file.txt");
});

for (const problem of [
  "missing",
  "wrong",
  "changed",
  "unknown",
  "overlong",
] as const) {
  test(`refuses ${problem} shares without displaying any data`, async ({
    page,
    share,
  }) => {
    share.document("text/plain", "Private body", "Private title");
    if (problem === "changed") share.corrupt();
    if (problem === "unknown") share.unknown();
    if (problem === "overlong") share.overlong();
    await open(
      page,
      share,
      problem === "missing" || problem === "wrong" ? problem : undefined,
    );
    await expect(
      page.getByText("This shared document could not be opened."),
    ).toBeVisible();
    await expect(page.getByText("Private title")).toHaveCount(0);
    await expect(page.getByText("Private body")).toHaveCount(0);
    await expect(page.getByRole("link", { name: "Download" })).toHaveCount(0);
    expectPrivateVisit(share, 0, problem !== "missing");
  });
}

for (const status of [404, 410]) {
  test(`shows the stopped state for HTTP ${status}`, async ({
    page,
    share,
  }) => {
    share.stop(status);
    await open(page, share);
    await expect(
      page.getByText("This page is no longer shared."),
    ).toBeVisible();
    await expect(
      page.getByRole("button", { name: "Report this page" }),
    ).toHaveCount(0);
    expectPrivateVisit(share);
  });
}

async function open(
  page: Page,
  share: ShareServer,
  mode?: "missing" | "wrong",
) {
  try {
    return await page.goto(share.link(mode), { waitUntil: "load" });
  } catch {
    throw new Error("Could not navigate to the viewer");
  }
}

function expectPrivateVisit(share: ShareServer, reported = 0, fetches = true) {
  const gets = [share.path, ...share.assetPaths];
  if (fetches) gets.push(share.sharePath);
  expect(
    share.requests
      .filter(({ method }) => method === "GET")
      .map(({ path }) => path)
      .sort(),
  ).toEqual(gets.sort());
  expect(share.requests).toHaveLength(gets.length + reported);
  expect(
    share.requests
      .filter(({ method }) => method !== "POST")
      .some(({ containsKey }) => containsKey),
  ).toBe(false);
  expect(share.sinkRequests).toEqual([]);
}

function samplePdf() {
  const stream = "BT /F1 24 Tf 20 60 Td (PDF fixture) Tj ET";
  const objects = [
    "<< /Type /Catalog /Pages 2 0 R >>",
    "<< /Type /Pages /Count 1 /Kids [3 0 R] >>",
    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 240 120] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
    "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    `<< /Length ${stream.length} >>\nstream\n${stream}\nendstream`,
  ];
  let file = "%PDF-1.4\n";
  const offsets = objects.map((object, index) => {
    const offset = file.length;
    file += `${index + 1} 0 obj\n${object}\nendobj\n`;
    return String(offset).padStart(10, "0");
  });
  const xref = file.length;
  file += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (const offset of offsets) file += `${offset} 00000 n \n`;
  return `${file}trailer\n<< /Root 1 0 R /Size ${objects.length + 1} >>\nstartxref\n${xref}\n%%EOF\n`;
}
