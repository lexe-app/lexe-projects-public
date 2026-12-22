/* House charts: inline SVG drawn from data the page declares; nothing is fetched or run. A chart is a
 * <figure class="chart">, its data-chart the kind, with its data inside as JSON in a
 * <script type="application/json">, as the templates show. The data's fields, by kind:
 *   bar, line  {title, labels, series: [{name, values}], prefix, suffix, decimals, note}
 *   hbar       {title, labels, values, highlight, ...}  one series, long labels, none below 0, at most 60 bars
 *   donut      {title, labels, values, totalLabel, ...}  parts of a whole: at most 6, none below 0
 * A value is a number as the page shows it, 47 for 47% with suffix "%", or null where the source has no
 * figure: null draws no bar or point, and the chart says so. A chart's figures show as many decimals as its
 * values have, at most 6; `decimals`, 0 to 20, sets them. `highlight` is the index of the one hbar to set
 * apart. A chart takes at most 500 labels and 6 series, figures within ±1e15, and text to 200 characters.
 * A chart that can't be drawn says why in its figure, and the charts after it still draw. A page takes at
 * most 50 charts: the 51st says so, and those after it are left alone.
 * Every chart of the page is drawn as the page loads; HouseChart.draw(root) draws those under root, each
 * in its own figure.
 * A chart is drawn at its figure's own width, so its text stays 12 px on a phone, and again when that width
 * changes or it is printed. */
(() => {
  // Loaded already, as by a page and by what shows it; an element the page names HouseChart is no load.
  if (Object.getOwnPropertyDescriptor(globalThis, "HouseChart")?.configurable === false) return;

  const H = 280, FONT = 12, CHAR = FONT * 0.6, MOST_DECIMALS = 6, NONE = "no figure";
  // What a page's data may ask: charts, labels (and values a series), series (one per colour), labels and
  // figures drawn as text, characters of a text and of a data block, and a figure's size.
  const MOST_CHARTS = 50, MOST_LABELS = 500, MOST_SERIES = 6, MOST_DRAWN = 60, MOST_TEXT = 200, MOST_JSON = 500_000, MOST_VALUE = 1e15;
  const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
  const col = (i) => `var(--c${(i % 6) + 1})`;
  // About how wide `s` is drawn, in px.
  const wide = (s, size = FONT) => String(s).length * size * 0.6;

  // The document's methods and getters as its prototypes define them: a page's element stands in for one
  // read off the document, as <img name="body"> does for document.body, but not for these.
  const { apply, getOwnPropertyDescriptor, getPrototypeOf } = Reflect;
  function builtin(node, name) {
    for (let p = getPrototypeOf(node); p; p = getPrototypeOf(p)) {
      const found = getOwnPropertyDescriptor(p, name);
      if (found) return found;
    }
  }
  const read = (node, name) => apply(builtin(node, name).get, node, []);
  const call = (node, name, ...args) => apply(builtin(node, name).value, node, args);

  // Each figure drawn, the page's first MOST_CHARTS and the one after: its data block, what it declares,
  // and the width it is drawn at.
  const charts = new Map();
  const OVER = { why: `a page takes at most ${MOST_CHARTS} charts` };
  // Redrawn a frame later, so that the new height is no resize within the same frame.
  const resized = new ResizeObserver((entries) => requestAnimationFrame(() => repaint(entries.map((e) => e.target))));
  // Called once the page is laid out for paper, and again after; `beforeprint` comes before that layout.
  // The pages are counted before this redraw, so print keeps a chart's height (house.css).
  matchMedia("print").addEventListener("change", () => repaint([...charts.keys()]));

  // Draws every chart under `root` into its own figure, again where one is drawn already.
  function draw(root = document) {
    const figures = [];
    for (const figure of call(root, "querySelectorAll", "figure.chart")) {
      let chart = charts.get(figure);
      if (!chart) {
        if (charts.size > MOST_CHARTS) continue;
        chart = { spec: charts.size === MOST_CHARTS ? OVER : undefined };
        charts.set(figure, chart);
        resized.observe(figure);
      }
      chart.block = figure.querySelector('script[type="application/json"]') ?? chart.block;
      if (chart.spec !== OVER) chart.spec = declared(figure, chart.block);
      if (chart.spec.why) console.error(`HouseChart: a chart was not drawn: ${chart.spec.why}`);
      chart.width = 0;
      figures.push(figure);
    }
    repaint(figures);
  }

  // Draws each of `figures` whose width changed. Every width is read before any chart is drawn, so that the
  // page is laid out once and not once a chart.
  function repaint(figures) {
    const widths = figures.map(width);
    figures.forEach((figure, i) => {
      const chart = charts.get(figure);
      if (widths[i] !== chart.width) paint(figure, chart, widths[i]);
    });
  }

  // The width, in px, a chart is drawn at in `figure`.
  function width(figure) {
    const style = getComputedStyle(figure);
    const inner = figure.clientWidth - (parseFloat(style.paddingLeft) || 0) - (parseFloat(style.paddingRight) || 0);
    return inner > 0 ? Math.round(Math.min(720, Math.max(280, inner))) : 640;
  }

  // Draws `chart` into `figure` at `w` px. Its data block stays in it, for whatever draws it next.
  function paint(figure, chart, w) {
    chart.width = w;
    let html;
    try {
      html = markup(chart.spec, w);
    } catch (err) {
      console.error("HouseChart:", err);
      html = markup({ title: chart.spec.title, why: cut(String(err?.message)) }, w);
    }
    figure.innerHTML = html;
    if (chart.block) figure.prepend(chart.block);
  }

  // What a figure shows at `w` px: the chart its data declares, or why there is none.
  function markup({ title, kind, o, why }, w) {
    const caption = title ? `<figcaption>${esc(title)}</figcaption>` : "";
    if (why) return `${caption}<p class="chart-error">This chart was not drawn: ${esc(why)}.</p>`;
    const { body, h, legend = [] } = DRAW[kind](o, w);
    const swatch = (i) => `<svg width="10" height="10" aria-hidden="true"><rect width="10" height="10" rx="2" fill="${col(i)}"/></svg>`;
    const key = legend.length > 1 ? `<ul class="legend">${legend.map((name, i) => `<li>${swatch(i)}${esc(name)}</li>`).join("")}</ul>` : "";
    const notes = [missing(o), o.note].filter(Boolean).map((n) => `<p class="note">${esc(n)}</p>`).join("");
    return `${caption}<svg viewBox="0 0 ${w} ${h}" style="--h:${h}px" role="img" aria-label="${esc(title ?? "Chart")}">${body}</svg>${key}${notes}`;
  }

  // What `figure` declares in `block`: {title, kind, o} to draw, or {title, why} it can't be drawn.
  function declared(figure, block) {
    if (!block) return { why: 'it has no data; write its JSON in a <script type="application/json"> inside it' };
    let raw, title;
    try {
      const json = block.textContent;
      if (json.length > MOST_JSON) return { why: `its data has ${json.length} characters; a chart takes at most ${MOST_JSON}` };
      raw = JSON.parse(json);
    } catch (err) {
      return { why: `its data is not JSON (${cut(String(err?.message), 80)})` };
    }
    try {
      title = optional(raw?.title, "title");
      const kind = figure.getAttribute("data-chart") ?? undefined;
      if (!Object.hasOwn(DRAW, kind)) fail(`data-chart is ${what(kind)}; write bar, line, hbar or donut`);
      return { title, kind, o: check(kind, raw) };
    } catch (err) {
      return { title, why: err.message };
    }
  }

  // Throws, in words its figure shows, what keeps a chart from drawing.
  const fail = (why) => { throw new Error(why); };
  // `s` cut to `most` characters, ending in "…" where cut.
  const cut = (s, most = MOST_TEXT) => (s.length > most ? `${s.slice(0, most - 1)}…` : s);
  // A value of the data as a message names it.
  const what = (v) =>
    typeof v === "string" ? `the text ${JSON.stringify(cut(v, 40))}`
    : Array.isArray(v) ? "a list"
    : v === undefined ? "missing"
    : v !== null && typeof v === "object" ? "an object"
    : String(v);
  const text = (v, name) => (typeof v === "string" ? cut(v) : Number.isFinite(v) ? String(v) : fail(`${name} is ${what(v)}; write text`));
  const optional = (v, name) => (v == null ? undefined : text(v, name));
  const upTo = (v, most) => Number.isInteger(v) && v >= 0 && v <= most;
  function list(v, name, most, why) {
    if (!Array.isArray(v)) fail(why);
    if (v.length > most) fail(`${name} has ${v.length}; a chart takes at most ${most}`);
    return v;
  }

  // `raw` as a `kind` chart draws it, each field checked and none other kept; throws what keeps it from drawing.
  function check(kind, raw) {
    if (raw === null || typeof raw !== "object" || Array.isArray(raw)) fail(`its data is ${what(raw)}; write an object, as {"title": ..., "labels": [...]}`);
    const labels = list(raw.labels, "labels", MOST_LABELS, `labels is ${what(raw.labels)}; write a list of names, one per category`)
      .map((l, i) => text(l, `labels[${i}]`));
    if (!labels.length) fail("labels is empty; write a name for each category");
    const numbers = (values, name) => {
      list(values, name, MOST_LABELS, `${name} is ${what(values)}; write a list of numbers, one per label`);
      if (values.length !== labels.length) fail(`${name} has ${values.length} values for ${labels.length} labels`);
      return values.map((v, i) => {
        if (v === null || (Number.isFinite(v) && Math.abs(v) <= MOST_VALUE)) return v;
        if (typeof v === "string") fail(`${name}[${i}] is ${what(v)}; write numbers without quotes`);
        if (Number.isFinite(v)) fail(`${name}[${i}] is ${v}, past 1e15; write it in thousands or millions`);
        fail(`${name}[${i}] is ${what(v)}; write a number, or null where the source has none`);
      });
    };
    if (raw.decimals != null && !upTo(raw.decimals, 20)) fail(`decimals is ${what(raw.decimals)}; write a whole number from 0 to 20`);
    const o = {
      labels,
      decimals: raw.decimals ?? undefined,
      note: optional(raw.note, "note"),
      prefix: optional(raw.prefix, "prefix") ?? "",
      suffix: optional(raw.suffix, "suffix") ?? "",
    };
    if (kind === "bar" || kind === "line") {
      const why = `${kind} takes series: [{"name": ..., "values": [...]}], one or more`;
      const series = list(raw.series, "series", MOST_SERIES, why);
      if (!series.length) fail(why);
      o.series = series.map((s, j) => ({ name: text(s?.name, `series[${j}].name`), values: numbers(s?.values, `series[${j}].values`) }));
      return o;
    }
    if (raw.series != null) fail(`${kind} takes one list of values, one per label; use bar or line for several series`);
    o.values = numbers(raw.values, "values");
    o.values.forEach((v, i) => {
      if (v < 0) fail(`values[${i}] is below zero; ${kind === "hbar" ? "use bar, which draws figures below zero" : "a donut's parts are none below zero"}`);
    });
    if (kind === "hbar") {
      if (labels.length > MOST_DRAWN) fail(`an hbar takes at most ${MOST_DRAWN} bars, here ${labels.length}; chart the largest and group the rest`);
      if (raw.highlight != null && !upTo(raw.highlight, labels.length - 1)) fail(`highlight is ${what(raw.highlight)}; give the index of a label, from 0`);
      o.highlight = raw.highlight ?? undefined;
      return o;
    }
    if (labels.length > 6) fail(`a donut takes at most 6 parts, here ${labels.length}; group the rest as Other`);
    const none = o.values.indexOf(null);
    if (none >= 0) fail(`values[${none}] has no figure, so the whole is unknown; chart the parts with bar`);
    o.totalLabel = optional(raw.totalLabel, "totalLabel") ?? "Total";
    return o;
  }

  // The decimals `v` is written with: 2 for 12.25, 7 for 5e-7.
  function places(v) {
    const [digits, exp = 0] = String(Math.abs(v)).split("e");
    return Math.max(0, (digits.split(".")[1] ?? "").length - Number(exp));
  }

  // A formatter for each count of decimals, made once: toLocaleString makes one anew for every figure, and
  // 100 charts of 3,000 bars took 9 s.
  const grouped = [];

  // A number as a page states it: grouped digits, its decimals, its unit, and a real minus before the unit
  // (−$150). null is said in words.
  function fmt(v, o, decimals = o.decimals ?? Math.min(places(v), MOST_DECIMALS)) {
    if (v === null) return NONE;
    grouped[decimals] ??= new Intl.NumberFormat("en-US", { minimumFractionDigits: decimals, maximumFractionDigits: decimals });
    const n = grouped[decimals].format(Math.abs(v));
    return (v < 0 && /[1-9]/.test(n) ? "\u2212" : "") + o.prefix + n + o.suffix;
  }

  // A chart's figures formatted alike: as many decimals as the most any value has, so a column lines up.
  function formatter(values, o) {
    const decimals = o.decimals ?? Math.min(MOST_DECIMALS, Math.max(0, ...values.filter((v) => v !== null).map(places)));
    return (v) => fmt(v, o, decimals);
  }

  // Gridlines over lo..hi and 0: a step of 1, 2, 2.5 or 5 x 10^n, the smallest that needs at most `most`
  // of them, from the last at or below the data to the first at or above it.
  function axis(lo, hi, most = 6) {
    lo = Math.min(0, lo);
    hi = Math.max(0, hi);
    if (lo === hi) hi = 1;
    for (let e = 10 ** Math.floor(Math.log10((hi - lo) / most)); ; e *= 10) {
      for (const m of [1, 2, 2.5, 5]) {
        const step = +(m * e).toPrecision(12);
        const a = Math.floor(lo / step + 1e-9), b = Math.ceil(hi / step - 1e-9);
        if (b - a > most) continue;
        const ticks = Array.from({ length: b - a + 1 }, (_, k) => +((a + k) * step).toPrecision(12));
        return { step, ticks, decimals: Math.min(places(step), 20) };
      }
    }
  }

  // `s` in lines of at most `width` px, at most `most`; a longer one ends in "…".
  function wrap(s, width, most = 2) {
    const lines = [""];
    for (const word of String(s).split(/\s+/)) {
      const last = lines.length - 1, joined = lines[last] ? `${lines[last]} ${word}` : word;
      if (wide(joined) <= width || !lines[last]) lines[last] = joined;
      else lines.push(word);
    }
    if (lines.length > most) lines.splice(most - 1, lines.length, lines.slice(most - 1).join(" "));
    return lines.map((l) => (wide(l) > width ? `${l.slice(0, Math.max(1, Math.floor(width / CHAR) - 1))}…` : l));
  }

  // The least k by which every kth of `count` labels fits, as `fits(k)` says, at most 60 of them drawn.
  function stride(count, fits) {
    const least = Math.ceil(count / MOST_DRAWN);
    for (let k = least; k <= count; k++) if (fits(k)) return k;
    return least;
  }

  // A label at x, y in lines, centred unless `anchor` says otherwise.
  function label(lines, x, y, anchor = "middle") {
    const spans = lines.map((l, i) => `<tspan x="${x}" dy="${i ? FONT + 2 : 0}">${esc(l)}</tspan>`).join("");
    return `<text class="tick" x="${x}" y="${y}" text-anchor="${anchor}">${spans}</text>`;
  }

  // Category labels at x(i), y, each `band` px apart: every one whole where they fit, else every kth.
  function categories(labels, band, x, y) {
    const whole = (l, width) => wrap(l, width).join(" ") === String(l).split(/\s+/).join(" ");
    const k = stride(labels.length, (k) => labels.every((l, i) => i % k || whole(l, k * band - 4)));
    return labels.map((l, i) => (i % k ? "" : label(wrap(l, k * band - 4), x(i), y))).join("");
  }

  // Says which figures the source has none for, or nothing.
  function missing({ labels, series, values }) {
    const gaps = (series ?? [{ values }]).flatMap((s) =>
      s.values.flatMap((v, i) => (v === null ? [series?.length > 1 ? `${labels[i]} (${s.name})` : labels[i]] : [])));
    return gaps.length ? `The source has no figure for ${gaps.join(", ")}.` : "";
  }

  // The y scale over the series' values, its gridlines, and the plot's edges.
  function scale(series, o, w, roomBelow = 0) {
    const all = series.flatMap((s) => s.values).filter((v) => v !== null);
    const lo = Math.min(0, ...all), ax = axis(lo, Math.max(0, ...all));
    const top = 20, bottom = H - 44;
    const at = (lo, hi) => (v) => top + ((hi - v) / (hi - lo || 1)) * (bottom - top);
    let y = at(ax.ticks[0], ax.ticks.at(-1));
    // A gridline more below, where the lowest value's label would sit on the category labels.
    if (roomBelow && lo < 0 && y(lo) + roomBelow > bottom) {
      ax.ticks.unshift(+(ax.ticks[0] - ax.step).toPrecision(12));
      y = at(ax.ticks[0], ax.ticks.at(-1));
    }
    const tickText = ax.ticks.map((t) => fmt(t, o, ax.decimals));
    const left = Math.max(...tickText.map((t) => wide(t))) + 14, right = w - 8;
    const grid = ax.ticks.map((t, i) => `<line class="${t === 0 ? "axis" : "rule"}" x1="${left}" x2="${right}" y1="${y(t)}" y2="${y(t)}"/><text class="tick" x="${left - 8}" y="${y(t) + 4}" text-anchor="end">${esc(tickText[i])}</text>`).join("");
    return { y, grid, left, right, bottom };
  }

  function bar(o, w) {
    const { labels, series } = o, f = formatter(series.flatMap((s) => s.values), o);
    const { y, grid, left, right, bottom } = scale(series, o, w, FONT * 1.8);
    const band = (right - left) / labels.length, gap = band * 0.25, bw = (band - gap) / series.length;
    // Value labels at 12 px, or 10 px, where every one fits its bar's width and there are at most 60; else none.
    const texts = series.flatMap((s) => s.values.filter((v) => v !== null).map(f));
    const size = texts.length <= MOST_DRAWN && [FONT, 10].find((px) => texts.every((t) => wide(t, px) <= bw - 1));
    let s = grid;
    series.forEach((se, j) => se.values.forEach((v, i) => {
      const x = left + i * band + gap / 2 + j * bw, mid = x + (bw - 3) / 2, y0 = y(0);
      if (v === null) {
        const none = size && [NONE, "n/a"].find((t) => wide(t, size) <= bw - 1);
        if (none) s += `<text class="tick" style="font-size:${size}px" x="${mid}" y="${y0 - 6}" text-anchor="middle">${none}</text>`;
        return;
      }
      const y1 = y(v);
      s += `<rect x="${x}" y="${Math.min(y0, y1)}" width="${Math.max(bw - 3, 1)}" height="${Math.max(Math.abs(y0 - y1), 1)}" rx="2" fill="${col(j)}"><title>${esc(se.name)}, ${esc(labels[i])}: ${esc(f(v))}</title></rect>`;
      if (size) s += `<text class="val" style="font-size:${size}px" x="${mid}" y="${v >= 0 ? y1 - 6 : y1 + size + 4}" text-anchor="middle">${esc(f(v))}</text>`;
    }));
    s += categories(labels, band, (i) => left + i * band + band / 2, bottom + 20);
    return { body: s, h: H, legend: series.map((se) => se.name) };
  }

  function hbar(o, w) {
    const { labels, values } = o, f = formatter(values, o);
    const lw = Math.min(190, w * 0.4), names = labels.map((l) => wrap(l, lw - 10));
    const row = names.some((n) => n.length > 1) ? 44 : 34, h = labels.length * row + 8;
    const valueWidth = Math.max(...values.map((v) => wide(f(v)))) + 12;
    const max = Math.max(...values) || 1;
    let s = "";
    labels.forEach((lab, i) => {
      const v = values[i], bw = ((w - lw - valueWidth) * v) / max, top = 4 + i * row, mid = top + row / 2;
      // Set apart: the accent among quieter bars.
      const fill = col(o.highlight === undefined || o.highlight === i ? 0 : 1);
      s += label(names[i], lw - 10, mid + 4 - ((names[i].length - 1) * (FONT + 2)) / 2, "end");
      if (v === null) s += `<text class="tick" x="${lw}" y="${mid + 4}">${NONE}</text>`;
      else s += `<rect x="${lw}" y="${top + 6}" width="${Math.max(bw, 1)}" height="${row - 12}" rx="2" fill="${fill}"><title>${esc(lab)}: ${esc(f(v))}</title></rect>`
        + `<text class="val" x="${lw + bw + 8}" y="${mid + 4}">${esc(f(v))}</text>`;
    });
    return { body: s, h };
  }

  function line(o, w) {
    const { labels, series } = o, f = formatter(series.flatMap((s) => s.values), o);
    const { y, grid, left, right, bottom } = scale(series, o, w);
    const n = labels.length, x = (i) => (n === 1 ? (left + right) / 2 : left + 24 + (i * (right - left - 48)) / (n - 1));
    const band = n === 1 ? right - left : (right - left - 48) / (n - 1);
    // The first series' value labels: all, at 12 or 10 px, where each fits between its points; else every kth.
    const first = series[0].values.map((v) => (v === null ? "" : f(v)));
    const size = [FONT, 10].find((px) => first.every((t) => wide(t, px) <= band - 4)) ?? 10;
    const k = stride(n, (k) => first.every((t, i) => i % k || wide(t, size) <= k * band - 4));
    let s = grid;
    series.forEach((se, j) => {
      // A line through each run of points with figures; a null breaks it.
      const runs = [[]];
      se.values.forEach((v, i) => (v === null ? runs.push([]) : runs.at(-1).push(`${x(i)},${y(v)}`)));
      s += runs.filter((r) => r.length > 1).map((r) => `<polyline fill="none" stroke="${col(j)}" stroke-width="2.5" stroke-linejoin="round" points="${r.join(" ")}"/>`).join("");
      se.values.forEach((v, i) => {
        if (v === null) return;
        s += `<circle cx="${x(i)}" cy="${y(v)}" r="4" fill="${col(j)}"><title>${esc(se.name)}, ${esc(labels[i])}: ${esc(f(v))}</title></circle>`;
        if (j === 0 && i % k === 0) s += `<text class="val" style="font-size:${size}px" x="${x(i)}" y="${y(v) - 10}" text-anchor="middle">${esc(f(v))}</text>`;
      });
    });
    s += categories(labels, band, x, bottom + 20);
    return { body: s, h: H, legend: series.map((se) => se.name) };
  }

  function donut(o, w) {
    const { labels, values } = o, f = formatter(values, o), total = values.reduce((a, b) => a + b, 0);
    // Beside the ring where there is room, else under it.
    const side = w >= 520, r = side ? 120 : 100, ring = 38, cx = side ? 150 : w / 2, cy = r + 20;
    const kx = side ? 330 : 16, ky = side ? 40 : 2 * r + 50;
    const share = (v) => { const p = (v / total) * 100; return p > 0 && p < 0.5 ? "<1%" : `${Math.round(p)}%`; };
    const shares = values.map((v) => (total ? `${f(v)} · ${share(v)}` : f(v)));
    const names = labels.map((l, i) => wrap(l, w - kx - 36 - wide(shares[i])));
    const row = names.some((n) => n.length > 1) ? 40 : 30, h = Math.max(side ? H + 20 : 0, ky + labels.length * row);
    const pt = (a, rr) => `${cx + rr * Math.cos(a)},${cy + rr * Math.sin(a)}`;
    // With nothing to divide, an empty ring.
    let a = -Math.PI / 2, s = total ? "" : `<circle cx="${cx}" cy="${cy}" r="${r - ring / 2}" fill="none" stroke="var(--line)" stroke-width="${ring}"/>`;
    values.forEach((v, i) => {
      const da = total ? Math.min((v / total) * 2 * Math.PI, 2 * Math.PI - 1e-4) : 0, b = a + da, big = da > Math.PI ? 1 : 0;
      if (da) s += `<path d="M${pt(a, r)} A${r},${r} 0 ${big} 1 ${pt(b, r)} L${pt(b, r - ring)} A${r - ring},${r - ring} 0 ${big} 0 ${pt(a, r - ring)} Z" fill="${col(i)}"><title>${esc(labels[i])}: ${esc(f(v))}</title></path>`;
      const y = ky + i * row;
      s += `<rect x="${kx}" y="${y}" width="12" height="12" rx="2" fill="${col(i)}"/>`
        + label(names[i], kx + 20, y + 11, "start")
        + `<text class="val" x="${w - 8}" y="${y + 11}" text-anchor="end">${esc(shares[i])}</text>`;
      a = b;
    });
    // The total at 28 px, or smaller where it would run over the ring.
    const sum = f(total), size = Math.min(28, (2 * (r - ring) - 12) / (sum.length * 0.6));
    s += `<text class="big" style="font-size:${size.toFixed(1)}px" x="${cx}" y="${cy + 6}" text-anchor="middle">${esc(sum)}</text>`
      + `<text class="tick" x="${cx}" y="${cy + 28}" text-anchor="middle">${esc(o.totalLabel)}</text>`;
    return { body: s, h };
  }

  // The kinds a figure's data-chart names; no other key, not even an Object's, is one.
  const DRAW = { __proto__: null, bar, hbar, line, donut };

  // Fixed with every attribute given: a property a named element made keeps any attribute left out.
  const fixed = { configurable: false, enumerable: false, writable: false };
  Object.defineProperty(globalThis, "HouseChart", { ...fixed, value: Object.freeze({ draw }) });
  if (read(document, "readyState") === "loading") call(document, "addEventListener", "DOMContentLoaded", () => draw());
  else draw();
})();
