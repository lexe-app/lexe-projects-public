#!/usr/bin/env python3
"""Inline the house kit into a filled template, so the file opens whole with no network.

    python3 inline.py <filled.html> <out.html>

Puts house.css in place of its <link>, and chart.js and deck.js in place of their <script src>, and writes
<out.html> only if no slot is left unfilled, each chart's data is JSON naming a kind chart.js draws, and
nothing would be loaded from elsewhere; else it names each, writes nothing and exits 1. The check is for a
file that opens whole offline. It is no security boundary: the page that shows the file is."""
import html.parser
import json
import pathlib
import re
import sys

KIT = pathlib.Path(__file__).resolve().parent
LINK = re.compile(r"""<link\b[^>]*\bhref\s*=\s*["']?[^"'\s>]*house\.css["']?[^>]*>""", re.I)
SCRIPT = re.compile(r"""<script\b[^>]*\bsrc\s*=\s*["']?[^"'\s>]*\b(chart|deck)\.js["']?[^>]*>\s*</script\s*>""", re.I)
SLOT = re.compile(r"\{\{SLOT:\s*([\w-]+)")
KINDS = ("bar", "line", "hbar", "donut")

# Attributes a browser loads a file from, by tag; "*" for every tag.
LOADS = {
    "*": {"background", "poster", "src", "srcset"},
    "feimage": {"href", "xlink:href"},
    "image": {"href", "xlink:href"},
    "link": {"href"},
    "object": {"data"},
    "use": {"href", "xlink:href"},
}
STYLE_LOADS = re.compile(r"""(?:@import\s+(?:url\(\s*)?|url\(\s*)["']?(?!data:|#)([^"')\s;]+)""", re.I)
REQUEST = re.compile(
    r"\b(?:fetch|EventSource|WebSocket|XMLHttpRequest|Worker|SharedWorker|sendBeacon|importScripts)\s*\("
    r"|\bimport\b\s*[(\"'{*\w$]|\bfrom\s*[\"']"
)
# A script's string literals and comments, emptied so that prose in its strings reads as no code.
LITERAL = re.compile(r"""(["'`])(?:\\.|(?!\1).)*\1|//[^\n]*|/\*.*?\*/""", re.S)


class Check(html.parser.HTMLParser):
    """Names what a page would load from elsewhere, and each chart that can't be drawn."""

    def __init__(self):
        super().__init__()
        self.problems = []
        # "script", "style" or "json" (a data block) while in one, with its text so far.
        self.inside = None
        self.text = ""
        # The figures open, each a chart's {name, kind, data} or None, and the charts so far.
        self.figures = []
        self.charts = 0

    def handle_starttag(self, tag, attrs):
        named = {name: value or "" for name, value in attrs}
        self.inside = tag if tag in ("script", "style") else None
        self.text = ""
        if tag == "script" and named.get("type", "").strip().lower() == "application/json":
            self.inside = "json"
            self.block_line = self.getpos()[0]
        if tag == "figure":
            chart = None
            if "chart" in named.get("class", "").split():
                self.charts += 1
                name = f"chart {self.charts} (line {self.getpos()[0]})"
                chart = {"name": name, "kind": named.get("data-chart"), "data": False}
            self.figures.append(chart)
        for name, value in attrs:
            value = (value or "").strip()
            if name in LOADS["*"] | LOADS.get(tag, set()):
                if value and not value.lower().startswith(("#", "data:")):
                    self.problems.append(f"a file it loads: <{tag} {name}> {value}")
            elif name == "style":
                self.css(value)
            elif name.startswith("on"):
                self.js(value)
        if tag == "meta":
            refresh, content = named.get("http-equiv", "").lower(), named.get("content", "")
            if refresh == "refresh" and "url=" in content.lower():
                self.problems.append(f"a page it loads: <meta refresh> {content}")

    def handle_endtag(self, tag):
        if self.inside == "json":
            self.data_block()
        self.inside = None
        if tag == "figure" and self.figures:
            self.figure_closed(self.figures.pop())

    def close(self):
        super().close()
        if self.inside == "json":
            self.data_block()
        for chart in self.figures:
            self.figure_closed(chart)

    def handle_data(self, data):
        if self.inside == "script":
            self.js(data)
        elif self.inside == "style":
            self.css(data)
        elif self.inside == "json":
            self.text += data

    def figure_closed(self, chart):
        if chart and not chart["data"]:
            self.problems.append(f'{chart["name"]}: it has no data; write its JSON in a <script type="application/json"> inside it')

    # A data block: data, whose chart is the figure it is in. One in no chart's figure is the page's own.
    def data_block(self):
        chart = next((f for f in reversed(self.figures) if f), None)
        if not chart or chart["data"]:
            return
        chart["data"] = True
        name, kind = chart["name"], chart["kind"]

        def constant(c):
            raise ValueError(f"{c} is no JSON number")

        try:
            json.loads(self.text, parse_constant=constant)
        except json.JSONDecodeError as e:
            line = self.block_line + e.lineno - 1
            ended = "; a </script> in its text ends it, so write each < as \\u003c" if e.msg.startswith("Unterminated string") else ""
            self.problems.append(f"{name}: its data is not JSON ({e.msg}, line {line}){ended}")
        except ValueError as e:
            self.problems.append(f"{name}: its data is not JSON ({e})")
        if "<" in self.text:
            self.problems.append(f"{name}: its data has a <; write each < in its text as \\u003c")
        if kind not in KINDS:
            given = "missing" if kind is None else f'"{kind}"'
            self.problems.append(f"{name}: data-chart is {given}; write bar, line, hbar or donut")

    def css(self, text):
        self.problems += [f"a file a style loads: {u}" for u in STYLE_LOADS.findall(text)]

    def js(self, text):
        code = LITERAL.sub(lambda m: m[1] * 2 if m[1] else " ", text)
        self.problems += [f"a request in a script: {r}" for r in REQUEST.findall(code)]


def main():
    src, out = (pathlib.Path(a).expanduser() for a in sys.argv[1:3])
    page = src.read_text()
    ends = {"house.css": "</style", "chart.js": "</script", "deck.js": "</script"}
    kit = {name: (KIT / name).read_text() for name in ends}

    # The kit goes in whole, so it must not close its own element early.
    problems = [f"{name} contains {end}, which would end it early" for name, end in ends.items() if end in kit[name].lower()]

    # The page is checked without the kit's references, which the kit replaces; their line breaks stay, so
    # that a problem's line is the page's.
    def breaks(m):
        return "\n" * m[0].count("\n")

    check = Check()
    check.feed(SCRIPT.sub(breaks, LINK.sub(breaks, page)))
    check.close()
    problems += check.problems + [f"a slot not filled: {s}" for s in SLOT.findall(page)]
    if problems:
        print(f"Nothing written to {out}. Fix each of these and run again:")
        for p in problems:
            print(f"  {p}")
        sys.exit(1)

    page = LINK.sub(lambda m: f"<style>\n{kit['house.css']}</style>", page)
    page = SCRIPT.sub(lambda m: f"<script data-kit>\n{kit[m[1].lower() + '.js']}</script>", page)
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(page)
    print(f"wrote {out} ({len(page.encode())} bytes)")


main()
