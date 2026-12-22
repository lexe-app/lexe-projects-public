import { afterEach, describe, expect, it } from "vitest";

// The documents kit lives with the skill that writes it to the agent's computer,
// in lexebot's `src/skills/documents/` (.github/lexe-bot-inputs.sh names it among
// the web job's inputs): a move of that folder fails here. The app's types leave
// out Node's, so import Node's modules by names they can't see. Tests run in `web/`.
const KIT = "../lexebot/src/skills/documents";
const [fs, child, dom] = ["node:fs", "node:child_process", "happy-dom"];
const { cpSync, existsSync, mkdtempSync, readFileSync, writeFileSync } =
  await import(/* @vite-ignore */ fs);
const { spawnSync } = await import(/* @vite-ignore */ child);
const { Window: HappyWindow } = (await import(/* @vite-ignore */ dom)) as {
  Window: new (options: object) => Page;
};

/** A happy-dom window, as much of it as the tests use. */
type Page = typeof globalThis & {
  eval(code: string): void;
  happyDOM: {
    close(): Promise<void>;
    virtualConsolePrinter: { readAsString(): string };
  };
  pwned?: number;
  HouseChart?: { draw(root?: ParentNode): void };
  HouseDeck?: { start(root?: ParentNode): void };
};

const source = (file: string): string => readFileSync(`${KIT}/${file}`, "utf8");
const [CHART, DECK] = [source("chart.js"), source("deck.js")];
const MINUS = "\u2212";

const opened: Page[] = [];
afterEach(async () => {
  await Promise.all(opened.splice(0).map((page) => page.happyDOM.close()));
});

/** `html` opened as a page at `url`, each element `width` px wide. */
function open(
  html: string,
  { width = 640, url = "http://localhost/a.html" } = {},
) {
  const page = new HappyWindow({
    url,
    settings: {
      enableJavaScriptEvaluation: true,
      suppressInsecureJavaScriptEnvironmentWarning: true,
    },
  });
  opened.push(page);
  Object.defineProperty(page.HTMLElement.prototype, "clientWidth", {
    get: () => width,
  });
  page.document.write(html);
  return page;
}

const body = (html: string) =>
  `<!doctype html><html><body>${html}</body></html>`;

/** A figure declaring a `kind` chart of `data`, its JSON written as the skill
 * says, each < as \u003c; `data` as a string is the JSON itself. */
function chart(kind: string, data: unknown) {
  const json =
    typeof data === "string"
      ? data
      : JSON.stringify(data).replace(/</g, "\\u003c");
  const attr = kind.replace(/&/g, "&amp;").replace(/"/g, "&quot;");
  return `<figure class="chart" data-chart="${attr}"><script type="application/json">${json}</script></figure>`;
}

/** A page of `figures` once chart.js has drawn them, `width` px wide. */
function drawn(figures: string[], width = 640) {
  const page = open(body(figures.join("")), { width });
  page.eval(CHART);
  return { page, figures: [...page.document.querySelectorAll("figure")] };
}

/** The texts drawn in `figure`'s chart that `selector` finds, each with its y. */
const texts = (figure: Element, selector: string) =>
  [...figure.querySelectorAll(`svg[role="img"] ${selector}`)].map((t) => ({
    y: Number(t.getAttribute("y")),
    text: t.textContent ?? "",
  }));
const words = (figure: Element, selector: string) =>
  texts(figure, selector).map(({ text }) => text);
const count = (figure: Element, selector: string) =>
  figure.querySelectorAll(`svg[role="img"] ${selector}`).length;
const why = (figure: Element) =>
  figure.querySelector(".chart-error")?.textContent ?? "";

/** A chart's gridlines, low to high, as numbers. */
const gridlines = (figure: Element) =>
  words(figure, 'text.tick[text-anchor="end"]').map((t) =>
    Number(t.replace(MINUS, "-").replaceAll(",", "")),
  );

describe("the kit's charts", () => {
  const labels = ["A", "B"];
  const series = (values: unknown, more = {}) => ({
    labels,
    series: [{ name: "X", values }],
    ...more,
  });

  it("draw each kind from its data block, which stays in its figure", () => {
    const three = ["Sales", "Research", "Admin"];
    const { figures } = drawn([
      chart("bar", series([3, 5])),
      chart("hbar", { labels: three, values: [1211, 1025, 0] }),
      chart("line", {
        labels: three,
        series: [{ name: "X", values: [1, 3, 2] }],
      }),
      chart("donut", { labels: three, values: [5, 3, 2] }),
    ]);
    const [bar, hbar, line, donut] = figures;
    expect(count(bar, "rect")).toBe(2);
    expect(count(hbar, "rect")).toBe(3);
    expect(count(line, "polyline")).toBe(1);
    expect(count(line, "circle")).toBe(3);
    expect(count(donut, "path")).toBe(3);
    expect(words(donut, "text.big")).toEqual(["10"]);
    for (const figure of figures) {
      const blocks = figure.querySelectorAll("script");
      expect(blocks.length).toBe(1);
      expect(blocks[0].getAttribute("type")).toBe("application/json");
    }
  });

  it("step by 1, 2, 2.5 or 5 per gridline, to the first gridline past the data", () => {
    const cases: [number, number, number[]][] = [
      [0, 5240, [0, 1000, 2000, 3000, 4000, 5000, 6000]],
      [-175, 45, [-200, -150, -100, -50, 0, 50]],
      [0, 118, [0, 20, 40, 60, 80, 100, 120]],
      [0, 0.47, [0, 0.1, 0.2, 0.3, 0.4, 0.5]],
      [0, 23, [0, 5, 10, 15, 20, 25]],
      [0, 11, [0, 2, 4, 6, 8, 10, 12]],
      [0, 14, [0, 2.5, 5, 7.5, 10, 12.5, 15]],
    ];
    const line = (lo: number, hi: number) => chart("line", series([lo, hi]));
    const { figures } = drawn(cases.map(([lo, hi]) => line(lo, hi)));
    cases.forEach(([lo, hi, ticks], i) => {
      expect(gridlines(figures[i]), `${lo}..${hi}`).toEqual(ticks);
    });

    const his = [];
    for (let hi = 1; hi < 100_000; hi = Math.ceil(hi * 1.37)) his.push(hi);
    const many = drawn(his.map((hi) => line(-hi / 3, hi))).figures;
    his.forEach((hi, i) => {
      const ticks = gridlines(many[i]);
      const step = +(ticks[1] - ticks[0]).toPrecision(6);
      const mantissa = step / 10 ** Math.floor(Math.log10(step));
      expect([1, 2, 2.5, 5], `${hi}`).toContain(+mantissa.toPrecision(6));
      const [first, last] = [ticks[0], ticks[ticks.length - 1]];
      expect(ticks.length).toBeLessThanOrEqual(7);
      expect(last).toBeGreaterThanOrEqual(hi);
      expect(last - step).toBeLessThan(hi);
      expect(first).toBeLessThanOrEqual(-hi / 3);
      expect(first + step).toBeGreaterThan(-hi / 3);
    });
  });

  it("label each gridline distinctly, however small the step", () => {
    const his = [3e-6, 0.0004, 0.47];
    const { figures } = drawn(his.map((hi) => chart("line", series([0, hi]))));
    figures.forEach((figure, i) => {
      const shown = words(figure, 'text.tick[text-anchor="end"]');
      expect(new Set(shown).size, `${his[i]}: ${shown}`).toBe(shown.length);
      expect(shown.length).toBeGreaterThan(2);
    });
  });

  it("print a figure with the decimals it has, and a real minus before its unit", () => {
    const cases: [number, object, string][] = [
      [-150, { prefix: "$" }, `${MINUS}$150`],
      [-2.5, { suffix: "%", decimals: 1 }, `${MINUS}2.5%`],
      [5240, { prefix: "$" }, "$5,240"],
      [12.5, {}, "12.5"],
      [47, { suffix: "%" }, "47%"],
      [0.47, { suffix: "%" }, "0.47%"],
      [-0.2, {}, `${MINUS}0.2`],
      [-0.2, { decimals: 0 }, "0"],
      [1 / 3, {}, "0.333333"],
    ];
    const one = (v: number, more: object) =>
      chart("bar", {
        labels: ["A"],
        series: [{ name: "X", values: [v] }],
        ...more,
      });
    const { figures } = drawn(cases.map(([v, more]) => one(v, more)));
    cases.forEach(([v, more, shown], i) => {
      expect(
        words(figures[i], "text.val"),
        `${v} ${JSON.stringify(more)}`,
      ).toEqual([shown]);
    });
  });

  it("give a chart's figures the most decimals any of them has", () => {
    const { figures } = drawn([chart("bar", series([12.5, 3]))]);
    expect(words(figures[0], "text.val")).toEqual(["12.5", "3.0"]);
  });

  it("say in its place why a chart was not drawn, and draw the next", () => {
    const good = chart("bar", series([1, 2]));
    const cases: [string, string][] = [
      [
        chart("hbar", { title: "Costs", ...series([1, 2]) }),
        "hbar takes one list of values, one per label; use bar or line",
      ],
      [chart("bar", '{"title": "Costs",}'), "its data is not JSON ("],
      [chart("bar", '{"title": "a</script>"}'), "its data is not JSON ("],
      [chart("pie", series([1, 2])), 'data-chart is the text "pie"; write bar'],
      [
        `<figure class="chart"><script type="application/json">{}</script></figure>`,
        "data-chart is missing",
      ],
      [
        '<figure class="chart" data-chart="bar"></figure>',
        'it has no data; write its JSON in a <script type="application/json">',
      ],
    ];
    const { page, figures } = drawn(cases.flatMap(([bad]) => [bad, good]));
    cases.forEach(([, reason], i) => {
      const [bad, next] = [figures[2 * i], figures[2 * i + 1]];
      expect(why(bad), reason).toContain(`This chart was not drawn: ${reason}`);
      expect(bad.querySelector("svg"), reason).toBeNull();
      expect(count(next, "rect"), reason).toBe(2);
    });
    expect(figures[0].querySelector("figcaption")?.textContent).toBe("Costs");
    const logged = page.happyDOM.virtualConsolePrinter.readAsString();
    expect(logged.split("HouseChart: a chart was not drawn").length - 1).toBe(
      cases.length,
    );
  });

  it("refuse a figure it would have to invent or misdraw", () => {
    const cases: [string, unknown, string][] = [
      [
        "bar",
        series(["30", 2]),
        'series[0].values[0] is the text "30"; write numbers',
      ],
      [
        "bar",
        '{"labels": ["A", "B"], "series": [{"name": "X", "values": [1, 1e999]}]}',
        "series[0].values[1] is Infinity",
      ],
      ["bar", series([1e16, 2]), "values[0] is 10000000000000000, past 1e15"],
      ["bar", series([true, 2]), "values[0] is true"],
      ["bar", series([{}, 2]), "values[0] is an object"],
      ["bar", series([[1], 2]), "values[0] is a list"],
      ["bar", series([1]), "has 1 values for 2 labels"],
      ["bar", series("12"), 'series[0].values is the text "12"'],
      ["bar", { labels }, "bar takes series"],
      ["bar", { labels: "AB", series: [] }, 'labels is the text "AB"'],
      ["bar", { labels: [], series: [] }, "labels is empty"],
      ["bar", { labels: [{}], series: [] }, "labels[0] is an object"],
      [
        "bar",
        { labels, series: [{ values: [1, 2] }] },
        "series[0].name is missing",
      ],
      ["bar", series([1, 2], { title: ["T"] }), "title is a list"],
      ["bar", series([1, 2], { note: {} }), "note is an object"],
      ["bar", series([1, 2], { decimals: "2" }), 'decimals is the text "2"'],
      ["bar", series([1, 2], { decimals: 21 }), "decimals is 21"],
      ["bar", series([1, 2], { decimals: 1.5 }), "decimals is 1.5"],
      ["bar", series([1, 2], { decimals: -1 }), "decimals is -1"],
      [
        "bar",
        '{"labels": ["A"], "series": [{"name": "X", "values": [1]}], "decimals": 1e999}',
        "decimals is Infinity",
      ],
      ["bar", "[1, 2]", "its data is a list"],
      ["bar", "null", "its data is null"],
      ["hbar", { labels, values: [1, -2] }, "use bar, which draws"],
      ["hbar", { labels, values: [1, 2], highlight: 2 }, "highlight is 2"],
      [
        "hbar",
        { labels, values: [1, 2], highlight: "1" },
        'highlight is the text "1"',
      ],
      [
        "hbar",
        { labels, values: [1, 2], highlight: true },
        "highlight is true",
      ],
      [
        "hbar",
        '{"labels": ["A"], "values": [1], "highlight": 1e999}',
        "highlight is Infinity",
      ],
      ["donut", { labels, values: [3, -1] }, "values[1] is below zero"],
      ["donut", { labels, values: [3, null] }, "values[1] has no figure"],
    ];
    const { figures } = drawn(cases.map(([kind, data]) => chart(kind, data)));
    cases.forEach(([, , reason], i) => {
      expect(why(figures[i]), reason).toContain("This chart was not drawn: ");
      expect(why(figures[i]), reason).toContain(reason);
      expect(figures[i].querySelector("svg"), reason).toBeNull();
    });
  });

  it("cut a long text, and refuse a list past its cap", () => {
    const many = (n: number) => Array.from({ length: n }, (_, i) => `L${i}`);
    const ones = (n: number) => Array(n).fill(1);
    const cases: [string, unknown, string][] = [
      [
        "bar",
        { labels: many(501), series: [] },
        "labels has 501; a chart takes at most 500",
      ],
      [
        "bar",
        { labels, series: ones(7).map(() => ({ name: "X", values: [1, 2] })) },
        "series has 7; a chart takes at most 6",
      ],
      [
        "bar",
        series(ones(10_000)),
        "series[0].values has 10000; a chart takes at most 500",
      ],
      [
        "hbar",
        { labels: many(61), values: ones(61) },
        "at most 60 bars, here 61",
      ],
      [
        "donut",
        { labels: many(7), values: ones(7) },
        "at most 6 parts, here 7",
      ],
      [
        "bar",
        series([1, 2], { note: "x".repeat(500_000) }),
        "characters; a chart takes at most 500000",
      ],
    ];
    const { figures } = drawn([
      ...cases.map(([kind, data]) => chart(kind, data)),
      chart("bar", series([1, 2], { title: "T".repeat(10_000) })),
      chart("line", {
        labels: many(500),
        series: [{ name: "X", values: ones(500) }],
      }),
      chart("bar", {
        labels: many(500),
        series: [{ name: "X", values: ones(500) }],
      }),
    ]);
    cases.forEach(([, , reason], i) => {
      expect(why(figures[i]), reason).toContain(reason);
    });

    const [long, line, bar] = figures.slice(cases.length);
    const title = long.querySelector("figcaption")?.textContent ?? "";
    expect(title).toBe(`${"T".repeat(199)}\u2026`);
    expect(long.querySelector("svg")?.getAttribute("aria-label")).toBe(title);
    // Every point drawn, but no more than 60 of their figures and labels.
    const categories = 'text.tick[text-anchor="middle"]';
    expect(count(line, "circle")).toBe(500);
    expect(count(line, "text.val")).toBeGreaterThan(0);
    expect(count(line, "text.val")).toBeLessThanOrEqual(60);
    expect(count(line, categories)).toBeLessThanOrEqual(60);
    expect(count(bar, "rect")).toBe(500);
    expect(count(bar, "text.val")).toBe(0);
    expect(count(bar, categories)).toBeLessThanOrEqual(60);
  });

  it("show a page's hostile text as text, and make no element of it", () => {
    const HOSTILE = [
      "<script>window.pwned = 1</script>",
      '<img src="x" onerror="window.pwned = 1">',
      '<link rel="preconnect" href="https://example.com">',
      `"'><svg onload="window.pwned = 1">`,
      "</script><script>window.pwned = 1</script>",
      "&amp; &lt; \\u003c",
    ];
    const kinds = (h: string) => {
      const text = { title: h, labels: [h, h], prefix: h, suffix: h, note: h };
      const two = [h, h].map((name) => ({ name, values: [1, 1] }));
      return [
        chart("bar", { ...text, series: two }),
        chart("line", { ...text, series: two }),
        chart("hbar", { ...text, values: [1, 1] }),
        chart("donut", { ...text, values: [1, 1], totalLabel: h }),
        chart(h, { title: h, labels: [h] }),
      ];
    };
    const { page, figures } = drawn(HOSTILE.flatMap(kinds));
    const document = page.document;

    // Only the chart's own elements, and the data blocks the page wrote.
    const ELEMENTS = [
      "circle",
      "figcaption",
      "figure",
      "li",
      "line",
      "p",
      "path",
      "polyline",
      "rect",
      "script",
      "svg",
      "text",
      "title",
      "tspan",
      "ul",
    ];
    for (const figure of figures) {
      for (const element of figure.querySelectorAll("*")) {
        expect(ELEMENTS).toContain(element.tagName.toLowerCase());
        const names = element.getAttributeNames();
        expect(names.filter((name) => name.startsWith("on"))).toEqual([]);
      }
    }
    const scripts = [...document.querySelectorAll("script")];
    expect(scripts.length).toBe(figures.length);
    for (const script of scripts) {
      expect(script.getAttribute("type")).toBe("application/json");
    }
    expect(
      document.querySelectorAll("img, link, iframe, object, embed").length,
    ).toBe(0);
    expect(page.pwned).toBeUndefined();

    // Each text shows as written.
    HOSTILE.forEach((h, i) => {
      const [bar, line, hbar, donut, kind] = figures.slice(5 * i, 5 * i + 5);
      for (const figure of [bar, line, hbar, donut]) {
        expect(figure.querySelector("figcaption")?.textContent).toBe(h);
        expect(figure.querySelector("svg")?.getAttribute("aria-label")).toBe(h);
        expect(figure.querySelector(".note")?.textContent).toBe(h);
      }
      for (const figure of [bar, line]) {
        const legend = [...figure.querySelectorAll(".legend li")];
        expect(legend.map((li) => li.textContent)).toEqual([h, h]);
        const tips = words(figure, "title");
        expect(tips.length).toBe(4);
        for (const tip of tips) expect(tip).toBe(`${h}, ${h}: ${h}1${h}`);
      }
      for (const figure of [hbar, donut]) {
        const tips = words(figure, "title");
        expect(tips.length).toBe(2);
        for (const tip of tips) expect(tip).toBe(`${h}: ${h}1${h}`);
      }
      expect(words(donut, "text.big")).toEqual([`${h}2${h}`]);
      expect(words(donut, "text.tick").at(-1)).toBe(h);
      expect(why(kind)).toContain("data-chart is the text ");
      expect(kind.querySelector("figcaption")?.textContent).toBe(h);
    });
  });

  it("draw no bar or point where the source has no figure, and say so", () => {
    const months = ["Jan", "Feb", "Mar", "Apr"];
    const one = (values: (number | null)[]) => ({
      labels: months,
      series: [{ name: "X", values }],
    });
    const { figures } = drawn([
      chart("bar", one([5, null, 7, 6])),
      chart("line", one([5, 6, null, 7])),
      chart("hbar", { labels: months, values: [5, null, 7, 6] }),
    ]);
    const [bar, line, hbar] = figures;
    expect(count(bar, "rect")).toBe(3);
    expect(count(hbar, "rect")).toBe(3);
    expect(count(line, "circle")).toBe(3);
    expect(count(line, "polyline")).toBe(1);
    expect(words(bar, "text.tick")).toContain("no figure");
    expect(words(hbar, "text.tick")).toContain("no figure");
    expect(bar.querySelector(".note")?.textContent).toBe(
      "The source has no figure for Feb.",
    );
    expect(line.querySelector(".note")?.textContent).toBe(
      "The source has no figure for Mar.",
    );
  });

  it("draw an all-zero donut as an empty ring of 0", () => {
    const { figures } = drawn([chart("donut", { labels, values: [0, 0] })]);
    expect(count(figures[0], "path")).toBe(0);
    expect(words(figures[0], "text.big")).toEqual(["0"]);
  });

  it("set the highlighted hbar apart in the accent", () => {
    const { figures } = drawn([
      chart("hbar", {
        labels: ["A", "B", "C"],
        values: [3, 2, 1],
        highlight: 1,
      }),
    ]);
    const rects = figures[0].querySelectorAll('svg[role="img"] rect');
    expect([...rects].map((rect) => rect.getAttribute("fill"))).toEqual([
      "var(--c2)",
      "var(--c1)",
      "var(--c2)",
    ]);
  });

  it("show every nth label whole where not all fit, on a phone", () => {
    const months = [..."JFMAMJJASOND"].map((m, i) => `${m}${i} 2026`);
    const values = months.map((_, i) => 12_345.5 + i);
    const { figures } = drawn(
      [chart("line", { labels: months, series: [{ name: "X", values }] })],
      300,
    );
    const ticks = words(figures[0], "text.tick");
    const categories = ticks.filter((text) => text.endsWith("2026"));
    expect(categories.length).toBeGreaterThan(1);
    expect(categories.length).toBeLessThan(12);
    expect(ticks.join("")).not.toContain("\u2026");
    const shown = words(figures[0], "text.val");
    expect(shown.length).toBeGreaterThan(1);
    expect(shown.length).toBeLessThan(12);
    for (const text of shown) expect(text).toMatch(/^12,3\d\d\.5$/);
  });

  it("keep a negative bar's figure clear of the category labels, on a phone too", () => {
    for (const width of [640, 300]) {
      const { figures } = drawn(
        [
          chart("bar", {
            labels: ["Q2 2026", "Q3 2026"],
            series: [{ name: "Net income", values: [-175, 15] }],
            prefix: "$",
          }),
        ],
        width,
      );
      const svg = figures[0].querySelector("svg");
      expect(svg?.getAttribute("viewBox")).toBe(`0 0 ${width} 280`);
      const negative = texts(figures[0], "text.val").find(
        ({ text }) => text === `${MINUS}$175`,
      );
      const categories = texts(figures[0], "text.tick").filter(({ text }) =>
        text.startsWith("Q"),
      );
      expect(negative, `${width}`).toBeDefined();
      expect(categories.length, `${width}`).toBe(2);
      // A category label's top is 12 px above its baseline.
      for (const { y } of categories)
        expect(y - 12 - (negative?.y ?? y), `${width}`).toBeGreaterThanOrEqual(
          2,
        );
    }
  });

  it("leave out bar figures that would not fit their bars", () => {
    const { figures } = drawn(
      [
        chart("bar", {
          labels: ["Q1", "Q2", "Q3"],
          series: [
            { name: "Revenue", values: [4380, 4610, 5240] },
            { name: "Gross profit", values: [2550, 2680, 3180] },
          ],
          prefix: "$",
        }),
      ],
      280,
    );
    expect(count(figures[0], "text.val")).toBe(0);
  });

  it("draw each chart once however often drawn or loaded, and redraw from its data", () => {
    const { page, figures } = drawn([
      chart("bar", series([1, 2], { title: "One" })),
      chart("line", series([1, 2], { title: "Two" })),
    ]);
    const house = page.HouseChart;
    page.eval(CHART);
    expect(page.HouseChart).toBe(house);
    house?.draw();
    house?.draw();
    for (const figure of figures) {
      expect(figure.querySelectorAll("svg[role]").length).toBe(1);
      expect(figure.querySelectorAll("figcaption").length).toBe(1);
      expect(figure.querySelectorAll("script").length).toBe(1);
    }

    // A changed block draws its new data.
    const block = figures[0].querySelector("script")!;
    block.textContent = JSON.stringify(series([1, 2, 3], { title: "Three" }));
    house?.draw();
    expect(figures[0].querySelector("figcaption")?.textContent).toBe("Three");
    expect(why(figures[0])).toContain("has 3 values for 2 labels");

    // A chart added later is drawn under its root alone.
    const kept = figures[1].querySelector("svg");
    const section = page.document.createElement("section");
    section.innerHTML = chart("hbar", { labels, values: [1, 2] });
    page.document.body.append(section);
    house?.draw(section);
    expect(count(section.querySelector("figure")!, "rect")).toBe(2);
    expect(figures[1].querySelector("svg")).toBe(kept);
  });

  it("draw a page's first 50 charts, say so in the 51st, and leave the rest", () => {
    const figure = chart("bar", series([1, 2]));
    const { page, figures } = drawn(Array.from({ length: 52 }, () => figure));
    const section = page.document.createElement("section");
    section.innerHTML = figure;
    page.document.body.append(section);
    const capped = () => {
      const charted = figures.filter((f) => f.querySelector("svg[role]"));
      expect(charted.length).toBe(50);
      expect(why(figures[50])).toBe(
        "This chart was not drawn: a page takes at most 50 charts.",
      );
      expect(figures[50].querySelectorAll("script").length).toBe(1);
      expect(figures[51].outerHTML).toBe(figure);
      expect(section.innerHTML).toBe(figure);
    };
    capped();
    page.HouseChart?.draw();
    capped();
    page.HouseChart?.draw(section);
    capped();
  });

  it("draw where the page's elements are named as the document's own", () => {
    const page = open(
      body(`<div id="HouseChart"></div>${chart("bar", series([1, 2]))}`),
    );
    const { document } = page;
    const figure = document.querySelector("figure")!;
    // An element the page names after the document's own, as <img name="body">
    // is document.body in a browser. querySelectorAll is left, since happy-dom's
    // own styles call it.
    const NAMES = [
      "addEventListener",
      "defaultView",
      "getElementById",
      "querySelector",
      "readyState",
    ];
    for (const name of NAMES) {
      const img = document.createElement("img");
      Object.defineProperty(document, name, { value: img });
    }
    page.eval(CHART);
    const house = page.HouseChart;
    page.eval(CHART);
    expect(page.HouseChart).toBe(house);
    expect(Object.getOwnPropertyDescriptor(page, "HouseChart")).toMatchObject({
      configurable: false,
      writable: false,
    });
    expect(count(figure, "rect")).toBe(2);
    house?.draw();
    expect(count(figure, "rect")).toBe(2);
  });
});

describe("the kit's deck", () => {
  /** A deck of `slides`, each its number, with its bar and footer. */
  const deck = (slides: number) =>
    body(
      `<div class="deck-bar"></div>${Array.from(
        { length: slides },
        (_, i) => `<section class="slide">${i + 1}</section>`,
      ).join(
        "",
      )}<nav><button class="deck-back"></button><span class="deck-count"></span><button class="deck-next"></button></nav>`,
    );
  const started = (html: string, url?: string) => {
    const page = open(html, { url });
    page.eval(DECK);
    return page;
  };
  /** The slides shown, and the count the footer says. */
  const at = (page: Page) => ({
    on: [...page.document.querySelectorAll(".slide.on")].map(
      (s) => s.textContent,
    ),
    count: page.document.querySelector(".deck-count")?.textContent,
  });
  /** Presses `key` on `target`; true if the deck took it. */
  const press = (page: Page, key: string, more = {}, target?: Element) =>
    !(target ?? page.document.body).dispatchEvent(
      new page.KeyboardEvent("keydown", {
        key,
        bubbles: true,
        cancelable: true,
        ...more,
      }),
    );
  const click = (page: Page, selector: string) =>
    page.document.querySelector<HTMLElement>(selector)!.click();

  it("start at the slide the address names, or the first", () => {
    const first = started(deck(5));
    expect(at(first)).toEqual({ on: ["1"], count: "1 / 5" });
    expect(first.location.hash).toBe("#1");
    const bar = first.document.querySelector<HTMLElement>(".deck-bar");
    expect(bar?.style.width).toBe("20%");
    const third = started(deck(5), "http://localhost/a.html#3");
    expect(at(third)).toEqual({ on: ["3"], count: "3 / 5" });
  });

  it("move by the keys, and leave the browser's own to it", () => {
    const page = started(deck(5));
    const keys: [string, object, number][] = [
      ["ArrowRight", {}, 2],
      ["ArrowDown", {}, 3],
      ["PageDown", {}, 4],
      [" ", {}, 5],
      [" ", {}, 5],
      ["Home", {}, 1],
      ["ArrowLeft", {}, 1],
      ["End", {}, 5],
      [" ", { shiftKey: true }, 4],
      ["ArrowUp", {}, 3],
      ["PageUp", {}, 2],
    ];
    for (const [key, more, slide] of keys) {
      const what = `${key} ${JSON.stringify(more)}`;
      expect(press(page, key, more), what).toBe(true);
      expect(at(page), what).toEqual({
        on: [`${slide}`],
        count: `${slide} / 5`,
      });
      expect(page.location.hash, what).toBe(`#${slide}`);
    }

    const next = page.document.querySelector(".deck-next")!;
    const theirs: [string, object, Element?][] = [
      ["ArrowRight", { ctrlKey: true }],
      ["ArrowRight", { altKey: true }],
      ["ArrowRight", { metaKey: true }],
      ["a", {}],
      [" ", {}, next],
      ["Enter", {}, next],
    ];
    for (const [key, more, target] of theirs) {
      expect(press(page, key, more, target), key).toBe(false);
      expect(at(page), key).toEqual({ on: ["2"], count: "2 / 5" });
    }
  });

  it("move by the buttons, to the first and last slide and no further", () => {
    const page = started(deck(3));
    click(page, ".deck-next");
    click(page, ".deck-next");
    click(page, ".deck-next");
    expect(at(page)).toEqual({ on: ["3"], count: "3 / 3" });
    for (let i = 0; i < 4; i++) click(page, ".deck-back");
    expect(at(page)).toEqual({ on: ["1"], count: "1 / 3" });
  });

  it("follow the address when it changes", () => {
    const page = started(deck(5));
    page.history.replaceState(null, "", "#4");
    page.dispatchEvent(new page.HashChangeEvent("hashchange"));
    expect(at(page)).toEqual({ on: ["4"], count: "4 / 5" });
  });

  it("start once, however often loaded or started, beside an element named HouseDeck", () => {
    const page = open(
      deck(5).replace("<body>", '<body><div id="HouseDeck"></div>'),
    );
    page.eval(DECK);
    const house = page.HouseDeck;
    page.eval(DECK);
    house?.start();
    expect(page.HouseDeck).toBe(house);
    expect(press(page, "ArrowRight")).toBe(true);
    click(page, ".deck-next");
    expect(at(page)).toEqual({ on: ["3"], count: "3 / 5" });
  });

  it("work where the address can't be read or set", () => {
    const page = open(deck(3));
    const refused = () => {
      throw new page.DOMException("refused", "SecurityError");
    };
    Object.defineProperty(page.history, "replaceState", { value: refused });
    Object.defineProperty(page.location, "hash", {
      get: refused,
      set: refused,
    });
    page.eval(DECK);
    expect(at(page)).toEqual({ on: ["1"], count: "1 / 3" });
    expect(press(page, "ArrowRight")).toBe(true);
    click(page, ".deck-next");
    expect(at(page)).toEqual({ on: ["3"], count: "3 / 3" });
  });

  it("start a deck added later, under its root", () => {
    const page = started(body("<p>No slides yet</p>"));
    const section = page.document.createElement("section");
    section.innerHTML = deck(3);
    page.document.body.append(section);
    page.HouseDeck?.start(section);
    expect(at(page)).toEqual({ on: ["1"], count: "1 / 3" });
    expect(press(page, "End")).toBe(true);
    expect(at(page)).toEqual({ on: ["3"], count: "3 / 3" });
  });

  it("show 2,000 slides one at a time", () => {
    const page = started(deck(2000));
    expect(press(page, "End")).toBe(true);
    expect(at(page)).toEqual({ on: ["2000"], count: "2000 / 2000" });
    expect(press(page, "ArrowLeft")).toBe(true);
    expect(at(page)).toEqual({ on: ["1999"], count: "1999 / 2000" });
  });

  it("start where the page's elements are named as the document's own", () => {
    const page = open(deck(3));
    for (const name of ["addEventListener", "querySelector", "readyState"]) {
      const img = page.document.createElement("img");
      Object.defineProperty(page.document, name, { value: img });
    }
    page.eval(DECK);
    expect(press(page, "ArrowRight")).toBe(true);
    const on = page.document.body.querySelectorAll(".slide.on");
    expect([...on].map((s) => s.textContent)).toEqual(["2"]);
  });

  it("start where an element takes the window's addEventListener", () => {
    const page = open(deck(3));
    // As <div id="addEventListener"> would in an engine that let a named
    // element stand in for what the window inherits; Brave and Firefox don't.
    Object.defineProperty(page, "addEventListener", {
      value: page.document.createElement("div"),
      configurable: true,
      writable: true,
    });
    page.eval(DECK);
    expect(press(page, "ArrowRight")).toBe(true);
    expect(at(page)).toEqual({ on: ["2"], count: "2 / 3" });
    page.history.replaceState(null, "", "#3");
    page.dispatchEvent(new page.HashChangeEvent("hashchange"));
    expect(at(page)).toEqual({ on: ["3"], count: "3 / 3" });
  });
});

describe("the kit's scripts", () => {
  it("run no code of the page's, and read no name an element could take", () => {
    for (const [file, code] of [
      ["chart.js", CHART],
      ["deck.js", DECK],
    ]) {
      const bare = code.replace(/\/\*[\s\S]*?\*\/|\/\/[^\n]*/g, "");
      const forbidden = [
        /\beval\s*\(/,
        /\bFunction\s*\(/,
        /\bon[a-z]+\s*=/i,
        /\bsetAttribute\b|insertAdjacentHTML|outerHTML|\.write\s*\(/,
        /\bfetch\s*\(|\bimport\s*\(|XMLHttpRequest|WebSocket|sendBeacon/,
        /\b(?:document|window|globalThis)\s*\.\s*\w/,
      ];
      for (const pattern of forbidden)
        expect(bare, `${file}`).not.toMatch(pattern);
    }
  });

  it("run where a slide, a control or a root is a form whose fields take its members", () => {
    const forms = "deck-bar slide slide deck-back deck-count deck-next charts"
      .split(" ")
      .map(
        (name, i) =>
          `<form class="${name}">${name === "slide" ? i : ""}</form>`,
      );
    const page = open(body(forms.join("")));
    const { document } = page;
    // A form's field stands in for its form's member of that name, as
    // <input name="style"> does in a browser; happy-dom's don't, so here each
    // is made one. happy-dom's selectors read classList, so its stand-in
    // answers contains alone.
    for (const element of document.querySelectorAll("form")) {
      const list = element.classList;
      const contains = (name: string) => list.contains(name);
      Object.defineProperty(element, "classList", { value: { contains } });
      for (const name of [
        "addEventListener",
        "closest",
        "querySelectorAll",
        "style",
        "textContent",
      ]) {
        const value = document.createElement("input");
        Object.defineProperty(element, name, { value });
      }
    }
    const shown = () => ({
      on: [...document.querySelectorAll(".slide.on")].map((s) => s.innerHTML),
      count: document.querySelector(".deck-count")?.innerHTML,
      bar: document.querySelector(".deck-bar")?.getAttribute("style"),
    });

    page.eval(DECK);
    expect(shown()).toEqual({ on: ["1"], count: "1 / 2", bar: "width: 50%;" });
    // Space on a slide, which is no button or link.
    const space = new page.KeyboardEvent("keydown", {
      key: " ",
      bubbles: true,
      cancelable: true,
    });
    document.querySelector(".slide")?.dispatchEvent(space);
    expect(shown()).toEqual({ on: ["2"], count: "2 / 2", bar: "width: 100%;" });
    document.querySelector<HTMLElement>(".deck-back")?.click();
    expect(shown()).toMatchObject({ on: ["1"], count: "1 / 2" });

    page.eval(CHART);
    const charts = document.querySelector("form.charts")!;
    charts.innerHTML = chart("hbar", { labels: ["A", "B"], values: [1, 2] });
    page.HouseChart?.draw(charts);
    expect(count(charts.querySelector("figure")!, "rect")).toBe(2);
  });
});

describe("inline.py", () => {
  const dir = mkdtempSync("/tmp/kit-");
  let runs = 0;
  /** inline.py from `kit` run on `page`; `out` is what it wrote, or false. */
  const inline = (page: string, kit = KIT) => {
    const [src, out] = [`${dir}/in-${runs}.html`, `${dir}/out-${runs++}.html`];
    writeFileSync(src, page);
    const { status, stdout } = spawnSync(
      "python3",
      [`${kit}/inline.py`, src, out],
      { encoding: "utf8" },
    );
    return {
      status: status as number,
      stdout: stdout as string,
      out: existsSync(out) && (readFileSync(out, "utf8") as string),
    };
  };
  const KIT_REFS =
    '<link rel="stylesheet" href="house.css"><script src="chart.js" data-kit></script><script src="deck.js" data-kit></script>';
  const refused = (page: string, reason: string) => {
    const { status, stdout, out } = inline(page);
    expect(status, page).toBe(1);
    expect(out, page).toBe(false);
    expect(stdout, page).toMatch(/^Nothing written to /);
    expect(stdout, page).toContain(reason);
  };

  it("names each slot a template leaves, and nothing else, writing nothing", () => {
    for (const template of ["page.html", "dashboard.html", "deck.html"]) {
      const page = source(template);
      const { status, stdout, out } = inline(page);
      expect(status, template).toBe(1);
      expect(out, template).toBe(false);
      const [head, ...problems] = stdout.trim().split("\n");
      expect(head, template).toMatch(/^Nothing written to /);
      expect(problems.length, template).toBe(page.split("{{SLOT:").length - 1);
      for (const line of problems)
        expect(line, template).toMatch(/^ {2}a slot not filled: /);
    }
  });

  it("refuses, writing nothing, a page that would load from elsewhere", () => {
    const cases: [string, string][] = [
      ["<img src='logo.png'>", "<img src> logo.png"],
      ["<img src=logo.png>", "<img src> logo.png"],
      ['<IMG SRC="logo.png">', "<img src> logo.png"],
      ['<img srcset="a.png 2x">', "<img srcset> a.png 2x"],
      ['<link rel="icon" href="x.ico">', "<link href> x.ico"],
      ['<svg><image href="x.png"/></svg>', "<image href> x.png"],
      ['<object data="x.pdf"></object>', "<object data> x.pdf"],
      ['<video poster="x.jpg"></video>', "<video poster> x.jpg"],
      ['<style>@import "x.css";</style>', "a style loads: x.css"],
      ["<style>@IMPORT url(x.css);</style>", "a style loads: x.css"],
      ['<p style="background:url(x.png)">', "a style loads: x.png"],
      [
        '<meta http-equiv="Refresh" content="0; url=https://example.com">',
        "a page it loads: <meta refresh>",
      ],
      ['<script>fetch("/x")</script>', "a request in a script: fetch("],
      ['<script>navigator.sendBeacon("/x")</script>', "sendBeacon("],
      ['<script>new WebSocket("wss://x")</script>', "WebSocket("],
      ['<script type="module">import x from "./x.js"</script>', "import x"],
      ['<script type="module">import "./x.js"</script>', 'import "'],
      ["<p onclick=\"fetch('/x')\">", "a request in a script: fetch("],
    ];
    for (const [tag, reason] of cases) refused(`${KIT_REFS}${tag}`, reason);
  });

  it("refuses chart data that is not JSON or names no kind, naming its chart", () => {
    const bar = (json: string) => chart("bar", json);
    const cases: [string, string][] = [
      [
        bar("{'title': 1}"),
        "chart 1 (line 1): its data is not JSON (Expecting property name enclosed in double quotes, line 1)",
      ],
      [
        bar('{"title": "a</script>"}'),
        "chart 1 (line 1): its data is not JSON (Unterminated string starting at, line 1); a </script> in its text ends it, so write each < as \\u003c",
      ],
      [
        bar('{"title": "a <b>"}'),
        "chart 1 (line 1): its data has a <; write each < in its text as \\u003c",
      ],
      [
        bar('{"values": [NaN]}'),
        "chart 1 (line 1): its data is not JSON (NaN is no JSON number)",
      ],
      [
        chart("pie", "{}"),
        'chart 1 (line 1): data-chart is "pie"; write bar, line, hbar or donut',
      ],
      [
        '<figure class="chart"><script type="application/json">{}</script></figure>',
        "chart 1 (line 1): data-chart is missing",
      ],
      [
        '<figure class="chart" data-chart="bar"></figure>',
        'chart 1 (line 1): it has no data; write its JSON in a <script type="application/json"> inside it',
      ],
      [
        `${bar("{}")}\n<p>Then</p>\n${bar("{,}")}`,
        "chart 2 (line 3): its data is not JSON",
      ],
    ];
    for (const [figure, reason] of cases)
      refused(`${KIT_REFS}${figure}`, reason);
  });

  it("allows links, names, data and prose that load nothing", () => {
    const cases = [
      '<a href="https://example.com/report.pdf">the source</a>',
      '<a href="mailto:ana@example.com">Ana</a>',
      '<a href="#top">Top</a>',
      '<svg xmlns="http://www.w3.org/2000/svg"><use href="#dot"/></svg>',
      '<img data-src="x.png" src="data:image/png;base64,AA==">',
      '<p style="color: red">Net import (tonnes); a fetch (of water)</p>',
      '<script>const note = "Net import (t)"; // fetch(</script>',
      '<script type="application/json" id="x">{"fetch(": "import x from \\"y\\""}</script>',
      chart("bar", {
        title: "fetch(x) < import y",
        labels: ["A"],
        series: [{ name: "import x", values: [1] }],
      }),
    ];
    for (const tag of cases) {
      const { status, stdout, out } = inline(`${KIT_REFS}${tag}`);
      expect(status, `${tag}\n${stdout}`).toBe(0);
      expect(out, tag).toContain(tag);
      expect(out, tag).toContain('"HouseChart"');
      expect(out, tag).toContain('"HouseDeck"');
      expect(out, tag).not.toMatch(/href="house\.css"|src="(chart|deck)\.js"/);
    }
  });

  it("refuses a kit that would end its own element early", () => {
    for (const file of ["chart.js", "deck.js"]) {
      const kit = `${dir}/kit-${file}`;
      cpSync(KIT, kit, { recursive: true });
      writeFileSync(`${kit}/${file}`, `${source(file)}\n// </script>\n`);
      const { status, stdout, out } = inline(`${KIT_REFS}<p>Done</p>`, kit);
      expect(status, file).toBe(1);
      expect(out, file).toBe(false);
      expect(stdout, file).toContain(`${file} contains </script`);
    }
  });

  it("writes a page that draws its charts and runs its deck opened by itself", () => {
    const filled = `<!doctype html><html><head>${KIT_REFS.split("<script")[0]}</head><body class="deck"><div class="deck-bar"></div><section class="slide title"><h1>Title</h1></section><section class="slide">${chart(
      "bar",
      {
        title: "Orders",
        labels: ["A", "B"],
        series: [{ name: "X", values: [1, 2] }],
      },
    )}</section><nav><button class="deck-back"></button><span class="deck-count"></span><button class="deck-next"></button></nav><script src="chart.js" data-kit></script><script src="deck.js" data-kit></script></body></html>`;
    const { status, stdout, out } = inline(filled);
    expect(status, stdout).toBe(0);
    const page = open(out as string);
    expect(count(page.document.querySelector("figure")!, "rect")).toBe(2);
    expect(page.document.querySelector(".deck-count")?.textContent).toBe(
      "1 / 2",
    );
    expect(page.happyDOM.virtualConsolePrinter.readAsString()).toBe("");
  });
});
