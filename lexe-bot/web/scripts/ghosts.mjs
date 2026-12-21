// Bots' ghosts from one source: the six outlines and the eight colors, which
// `node scripts/ghosts.mjs` writes for the web and the app, and which
// `src/ui/ghosts.test.ts` checks are as written.
//
// Each outline is built upright in the frame of lexe.bot's mark,
// `brand/lexe.bot/mark.svg`: a head over straight sides and a hem, with the
// mark's eyes cut out unchanged. Every point is then turned 8° about the
// head's centre, as the mark leans, and every arc is written as cubics, so
// that a path is only absolute M, L, C and Z, which both clients read as it
// is. The eyes wind against the outline, so that they are holes under
// either fill rule.

import { writeFileSync } from "node:fs";
import { pathToFileURL } from "node:url";

/** The head's centre, as the mark's semicircle has it. */
const HX = 21.085;
const HY = 18;
/** The mark's lean, in degrees clockwise. */
const TILT = 8;
/** The mark's sides. */
const L = 3.08;
const R = 39.09;
/** The mark's viewBox's width and height. */
const MARK = [39.09, 48.03];

/** The colors, in core's order: each one's name, light and dark. */
const COLORS = [
  ["lime", "#5f9205", "#a2dd5c"],
  ["aqua", "#0f919c", "#56d2df"],
  ["sky", "#0a8fd1", "#6cc4ff"],
  ["blue", "#2a5cda", "#6e9bfb"],
  ["ink", "#323a96", "#525fd5"],
  ["orchid", "#b131b7", "#e377e7"],
  ["plum", "#7b2564", "#b55b9a"],
  ["pink", "#e44d9c", "#ff90c5"],
];

const rad = (a) => (a * Math.PI) / 180;
const deg = (a) => (a * 180) / Math.PI;

/** `v` to two decimals at most, as a path writes it. */
const num = (v) =>
  Math.abs(v) < 0.005 ? "0" : v.toFixed(2).replace(/\.?0+$/, "");

/** Upright point `p`, leaning as the mark does. */
function turn([x, y]) {
  const t = rad(TILT);
  const dx = x - HX;
  const dy = y - HY;
  return [
    HX + dx * Math.cos(t) - dy * Math.sin(t),
    HY + dx * Math.sin(t) + dy * Math.cos(t),
  ];
}

/** Upright point `p` as a path writes it, turned. */
const point = (p) => turn(p).map(num).join(" ");

/** An upright path, written turned, with points along it for its bounds. */
class Path {
  constructor(start) {
    this.d = `M${point(start)}`;
    this.points = [start];
    this.at = start;
  }

  line(p) {
    this.d += `L${point(p)}`;
    this.points.push(p);
    this.at = p;
    return this;
  }

  cubic(c1, c2, p) {
    this.d += `C${point(c1)} ${point(c2)} ${point(p)}`;
    const p0 = this.at;
    for (let k = 1; k <= 16; k++) {
      const t = k / 16;
      const u = 1 - t;
      const along = (i) =>
        u * u * u * p0[i] +
        3 * u * u * t * c1[i] +
        3 * u * t * t * c2[i] +
        t * t * t * p[i];
      this.points.push([along(0), along(1)]);
    }
    this.at = p;
    return this;
  }

  /**
   * An arc of the ellipse about `c` with radii `rx` and `ry`, from angle
   * `a0` to `a1` in degrees, the angle rising when `cw`, as a cubic for
   * each quarter turn or less.
   */
  arc(c, rx, ry, a0, a1, cw = true) {
    const turns = ((((cw ? a1 - a0 : a0 - a1) % 360) + 360) % 360) / 90;
    const n = Math.max(1, Math.ceil(turns - 1e-9));
    const step = ((cw ? 90 : -90) * turns) / n;
    const k = (4 / 3) * Math.tan(rad(step) / 4);
    const at = (a) => [
      c[0] + rx * Math.cos(rad(a)),
      c[1] + ry * Math.sin(rad(a)),
    ];
    // Each cubic's handles follow the ellipse's tangent at its ends.
    const tangent = (a) => [-rx * Math.sin(rad(a)), ry * Math.cos(rad(a))];
    for (let i = 0; i < n; i++) {
      const a = a0 + i * step;
      const b = a + step;
      const [p0, p1] = [at(a), at(b)];
      const [t0, t1] = [tangent(a), tangent(b)];
      this.cubic(
        [p0[0] + k * t0[0], p0[1] + k * t0[1]],
        [p1[0] - k * t1[0], p1[1] - k * t1[1]],
        p1,
      );
    }
    return this;
  }

  close() {
    this.d += "Z";
    return this;
  }
}

/**
 * The centre of the fillet of radius `f` that joins circles `a` and `b`
 * below them, in the notch, touching both from outside.
 */
function filletCentre(a, ra, b, rb, f) {
  const [x1, y1] = a;
  const [x2, y2] = b;
  const r1 = ra + f;
  const r2 = rb + f;
  const dx = x2 - x1;
  const dy = y2 - y1;
  const d = Math.hypot(dx, dy);
  const t = (r1 * r1 - r2 * r2 + d * d) / (2 * d);
  const h = Math.sqrt(r1 * r1 - t * t);
  const mx = x1 + (t * dx) / d;
  const my = y1 + (t * dy) / d;
  const p1 = [mx + (h * dy) / d, my - (h * dx) / d];
  const p2 = [mx - (h * dy) / d, my + (h * dx) / d];
  return p1[1] > p2[1] ? p1 : p2;
}

const angleTo = (c, p) => deg(Math.atan2(p[1] - c[1], p[0] - c[0]));

/**
 * Lobes from right to left, each `[centre, r]`, joined by fillets of radius
 * `f`: the first starts at angle `a0`, and the last ends at `a1`.
 */
function lobes(path, list, f, a0 = 0, a1 = 180) {
  let start = a0;
  list.forEach(([c, r], i) => {
    if (i === list.length - 1) {
      path.arc(c, r, r, start, a1);
      return;
    }
    const [c2, r2] = list[i + 1];
    const p = filletCentre(c, r, c2, r2, f);
    path.arc(c, r, r, start, angleTo(c, p));
    path.arc(p, f, f, angleTo(p, c), angleTo(p, c2), false);
    start = angleTo(c2, p);
  });
}

/**
 * `n` lobes of the mark's kind between sides at `l` and `r`, whose hem
 * starts at `y`, the middle ones `drop` lower.
 */
function markLobes(path, l, r, y, n = 3, drop = 1) {
  const gap = 1.5;
  const lr = (r - l - gap * (n - 1)) / (2 * n);
  const list = [];
  for (let i = 0; i < n; i++) {
    const cx = r - lr - i * (2 * lr + gap);
    const middle = i > 0 && i < n - 1;
    list.push([[cx, y + (middle ? drop : 0)], lr]);
  }
  lobes(path, list, 1.4);
}

/** A head of half-width `rx` and height `ry` over sides at HX ± `rx`. */
function dome(rx, ry) {
  return new Path([HX - rx, HY]).arc([HX, HY], rx, ry, 180, 360);
}

/** Each shape's outline, in the order core offers them. */
const SHAPES = {
  // One circle wider than the mark's head, narrowing to a smaller hem, each
  // outer lobe meeting the circle where they touch.
  round() {
    const m = [HX, 21.5];
    const big = 21.5;
    const r = 5.4;
    const beta = 52;
    const off = big - r;
    const right = [
      m[0] + off * Math.cos(rad(beta)),
      m[1] + off * Math.sin(rad(beta)),
    ];
    const left = [m[0] - off * Math.cos(rad(beta)), right[1]];
    const start = [
      m[0] + big * Math.cos(rad(180 - beta)),
      m[1] + big * Math.sin(rad(180 - beta)),
    ];
    const p = new Path(start).arc(m, big, big, 180 - beta, 360 + beta);
    const hem = [
      [right, r],
      [[HX, right[1] + 1.2], r],
      [left, r],
    ];
    lobes(p, hem, 1.4, beta, 180 - beta);
    return p.close();
  },
  // The head a half ellipse 25 high, and the sides 4 longer.
  tall() {
    const p = dome(18.005, 25).line([R, 45]);
    markLobes(p, L, R, 45);
    return p.line([L, HY]).close();
  },
  // 46 across, with a lower head and four of the mark's lobes.
  wide() {
    const rx = 23;
    const p = dome(rx, 15).line([HX + rx, 38]);
    markLobes(p, HX - rx, HX + rx, 38, 4, 0.8);
    return p.line([HX - rx, HY]).close();
  },
  // A flat top with rounded corners in place of the dome.
  square() {
    const rc = 9;
    const p = new Path([L, HY]).line([L, rc]);
    p.arc([L + rc, rc], rc, rc, 180, 270).line([R - rc, 0]);
    p.arc([R - rc, rc], rc, rc, 270, 360).line([R, 41.01]);
    markLobes(p, L, R, 41.01);
    return p.line([L, HY]).close();
  },
  // The hem in two broad waves, crest to trough with level tangents.
  waves() {
    const n = 2;
    const a = 3;
    const base = 42.5;
    const w = (R - L) / n;
    const p = dome(18.005, 18).line([R, base - a - 1]);
    // Into the first crest, round at the corner.
    p.cubic([R, base + a - 1], [R - w * 0.25, base + a], [R - w / 2, base + a]);
    for (let i = 0; i < n - 1; i++) {
      const x = R - w / 2 - i * w;
      p.cubic(
        [x - w / 6, base + a],
        [x - w / 3, base - a],
        [x - w / 2, base - a],
      );
      p.cubic(
        [x - (w * 2) / 3, base - a],
        [x - (w * 5) / 6, base + a],
        [x - w, base + a],
      );
    }
    p.cubic([L + w * 0.25, base + a], [L, base + a - 1], [L, base - a - 1]);
    return p.line([L, HY]).close();
  },
  // The hem in four points, the outer two at the sides.
  points() {
    const a = 3.3;
    const base = 43;
    const w = (R - L) / 3;
    const p = dome(18.005, 18).line([R, base + a]);
    for (let i = 0; i < 3; i++) {
      const x = R - i * w;
      p.line([x - w / 2, base - a]).line([x - w, base + a]);
    }
    return p.line([L, HY]).close();
  },
};

/** The mark's eyes, two rounded bars, wound against the outline. */
function eyes() {
  const eye = (x0) => {
    const x1 = x0 + 5.395;
    const y0 = 16.51;
    const y1 = 27.51;
    const r = 1.795;
    const p = new Path([x0 + r, y0]);
    p.arc([x0 + r, y0 + r], r, r, 270, 180, false).line([x0, y1 - r]);
    p.arc([x0 + r, y1 - r], r, r, 180, 90, false).line([x1 - r, y1]);
    p.arc([x1 - r, y1 - r], r, r, 90, 0, false).line([x1, y0 + r]);
    p.arc([x1 - r, y0 + r], r, r, 360, 270, false);
    return p.close().d;
  };
  return eye(12.385) + eye(26.385);
}

/**
 * Each shape's path, and the box that every shape shares, so that the eyes
 * sit alike in each: a square about the union of their bounds.
 */
function shapes() {
  const paths = {};
  const xs = [];
  const ys = [];
  for (const [name, build] of Object.entries(SHAPES)) {
    const p = build();
    paths[name] = p.d + eyes();
    for (const q of p.points.map(turn)) {
      xs.push(q[0]);
      ys.push(q[1]);
    }
  }
  const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
  const [y0, y1] = [Math.min(...ys), Math.max(...ys)];
  const side = Number(num(Math.max(x1 - x0, y1 - y0)));
  const box = [(x0 + x1 - side) / 2, (y0 + y1 - side) / 2, side, side];
  // The mark, centred in a box of that size.
  const mark = [(MARK[0] - side) / 2, (MARK[1] - side) / 2, side, side];
  return { paths, box: box.map(num), mark: mark.map(num) };
}

const HEADER = "Generated by `web/scripts/ghosts.mjs`; don't edit.";

/** The files, by their paths from `web/`, and what each holds. */
export function generate() {
  const { paths, box, mark } = shapes();
  const entries = Object.entries(paths);

  const ts = [
    `// ${HEADER}`,
    "",
    'import type { GhostShape } from "../../wasm/lexe_bot_wasm.js";',
    "",
    "/** The viewBox that every shape shares, so that the eyes sit alike. */",
    `export const GHOST_BOX = "${box.join(" ")}";`,
    "",
    "/** The viewBox that draws lexe.bot's own ghost, centred, at that scale. */",
    `export const MARK_BOX = "${mark.join(" ")}";`,
    "",
    "/** Each shape's outline, leaning as the mark does, with its eyes. */",
    "export const GHOST_PATHS: Record<GhostShape, string> = {",
    // Biome keeps a key shorter than 5 beside its value, however long.
    ...entries.map(([name, d]) =>
      name.length < 5 ? `  ${name}: "${d}",` : `  ${name}:\n    "${d}",`,
    ),
    "};",
    "",
  ].join("\n");

  const vars = (i) =>
    COLORS.map((c) => `  --ghost-${c[0]}: ${c[i]};`).join("\n");
  const css = [
    `/* ${HEADER} */`,
    "",
    "/* The bots' ghosts' colors, for the light theme and the dark one. */",
    ":root {",
    vars(1),
    "}",
    "",
    ':root[data-theme="dark"] {',
    vars(2),
    "}",
    "",
  ].join("\n");

  const rect = (b) => `Rect.fromLTWH(${b.join(", ")})`;
  const argb = (hex) => `0xff${hex.slice(1)}`;
  const dart = [
    `// ${HEADER}`,
    "",
    "import 'package:app_rs_dart/ffi/lexe_bot_client.dart'",
    "    show GhostColor, GhostShape;",
    "import 'package:flutter/material.dart';",
    "",
    "/// The box that every shape shares, so that the eyes sit alike.",
    `const Rect ghostBox = ${rect(box)};`,
    "",
    "/// The box that draws lexe.bot's own ghost, centred, at that scale.",
    `const Rect markBox = ${rect(mark)};`,
    "",
    "/// `shape`'s outline, leaning as the mark does, with its eyes.",
    "String ghostPath(GhostShape shape) => switch (shape) {",
    ...entries.map(([name, d]) => `  GhostShape.${name} =>\n    "${d}",`),
    "};",
    "",
    "/// `color` on a background of `brightness`.",
    "Color ghostColor(GhostColor color, Brightness brightness) {",
    "  final (light, dark) = switch (color) {",
    ...COLORS.map(
      ([name, l, d]) => `    GhostColor.${name} => (${argb(l)}, ${argb(d)}),`,
    ),
    "  };",
    "  return Color(brightness == Brightness.light ? light : dark);",
    "}",
    "",
  ].join("\n");

  return {
    "src/ui/ghosts.ts": ts,
    "src/ui/ghosts.css": css,
    "../app/lib/widget/ghost_shapes.dart": dart,
  };
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  for (const [file, text] of Object.entries(generate())) {
    writeFileSync(new URL(`../${file}`, import.meta.url), text);
  }
}
