# Documents

Text the user asks for in the chat, such as a summary, a draft or
a table, is answered in the chat. This skill is for a file to show
someone: a designed report or brief, a dashboard or slides, as one
HTML file in the house style.

## The kit

Reading this skill wrote the kit to `{kit}/`:

- page.html: a document, a report or a brief.
- dashboard.html: figures at a glance, as KPIs and charts.
- deck.html: slides, one idea each.
- house.css, chart.js and deck.js: the style, the charts, and the
  slides' keys and buttons. Use them as they are.
- inline.py: makes the filled template one file.

Read the template you use, and the head of chart.js for the
charts' kinds and fields.

lexe.bot shows the page with the page's own scripts off, running
only the kit's charts and deck. So whatever must show there uses
them; a script of the page's own runs only when the file is opened
by itself.

## Making one

1. Copy the template to `{kit}/work/<name>.html`, `<name>` short
   and hyphenated, such as `q3-brief`. Fill every `{{SLOT: ...}}`
   as its hint says, and keep the template's classes. In a slot's
   text, write & as `&amp;` and < as `&lt;`.
2. Declare each chart as a figure holding its data, its kind in
   `data-chart`: bar, line, hbar or donut.

   ```html
   <figure class="chart" data-chart="bar">
     <script type="application/json">
       {"title": "Revenue, USD k", "labels": ["Q2", "Q3"],
        "series": [{"name": "Revenue", "values": [1110, 1200]}]}
     </script>
   </figure>
   ```

   The data is JSON: double quotes, no comments, no trailing
   commas, and each < in a string written `\u003c` (an & stays &).
   One message per chart, said in its title. Chart small series
   apart from large ones: income beside revenue shows as no bar, so
   give it a chart of its own. A chart that can't be drawn says why
   in its place.
3. Run `python3 {kit}/inline.py {kit}/work/<name>.html
   {made}/<name>.html`. It puts the kit into the file, so that it
   opens anywhere with no network. If a slot is left, a chart's
   data is not JSON or names no kind, or anything would be loaded
   from elsewhere, it writes nothing and names each: fix them and
   run it again.
4. Link the file in your reply, as
   [Q3 brief]({made}/q3-brief.html), with a line or two on what it
   says. On the web the link shows the page. In the app it shows
   the file's source; say that Download, then opening the file,
   shows the page.

On a Mac, `/usr/bin/python3` opens an install dialog until the
command line tools are installed, so run `xcode-select -p` first.
Where that fails or `python3` is missing, say so, then inline by hand:
house.css in a `<style>` in place of its `<link>`, and chart.js
and deck.js each in a `<script data-kit>` in place of its
`<script src>`.

## Figures

- State each figure as the source states it, in its units. Never
  round, restate or fill one in to tidy a page. Say which figures
  you worked out yourself, and how.
- Where sources disagree, show both and say which you used. A
  total that doesn't match its lines, a restated period or a
  changed definition goes in a callout, its figure flagged.

## Changes

A change edits the same file in place, so the link stays good:
edit the work copy and run inline.py again to the same file, or
edit the file itself if the work copy is gone. Make a new file only
when the user asks for one.

## Exports

Only when the user asks:

- For PDF, try once. Use `brave` if `command -v brave` finds it.
  Otherwise on a Mac, use the first of Brave Browser, Google
  Chrome, Microsoft Edge or Chromium you find at
  `/Applications/<app>.app/Contents/MacOS/<app>`.
  Use `mktemp -d` for `<profile>`. Set `shell`'s `timeout` to 30
  seconds and run `"<browser>" --headless
  --user-data-dir="<profile>" --no-pdf-header-footer
  --print-to-pdf="<file>.pdf" "file://<file>.html"` with absolute
  paths. In a separate call, remove the profile even on timeout.
  Never use `--no-sandbox`, the open browser or its DevTools port.
  Never stop, kill or restart anything. Don't search for other
  tools or install anything. Link the PDF only if the print made
  a nonempty file. If there's no browser or no such PDF, link the
  HTML and say that opening it and printing to PDF gives the same
  page. A deck prints a slide a page.
- PowerPoint: build it with python-pptx from the same figures, a
  slide for each of the deck's, its charts as the program's own.

Link the export as you link the file.
