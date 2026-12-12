// What a web tool's call gave back, as a chat shows it: what a finished one
// found, and the words a failed one ends with.

import 'dart:convert' show jsonDecode;

import 'package:app_rs_dart/ffi/lexe_bot_client.dart' show ToolStatus;
import 'package:lexe_bot/widget/markdown.dart' show pageLink;

/// `json` decoded, or null if it isn't JSON.
Object? _decode(String json) {
  try {
    return jsonDecode(json);
  } on FormatException {
    return null;
  }
}

/// `text` on one line, its runs of white space each one space.
String _oneLine(String text) => text.replaceAll(_space, " ").trim();

final _space = RegExp(r"\s+");

/// What a finished web call found, as a person reads it.
sealed class WebResult {
  const WebResult();
}

/// The pages a search found.
final class FoundPages extends WebResult {
  const FoundPages(this.pages);

  final List<Found> pages;
}

/// A page read: its title if it has one, its address, its text or what the
/// tool said of it, and which of its lines the text holds, as `1-2 of 2`.
final class ReadPage extends WebResult {
  const ReadPage({
    this.title,
    required this.address,
    required this.text,
    this.lines,
  });

  final String? title;
  final Address address;
  final String text;
  final String? lines;
}

/// A page a search found, as a person reads it: its title and text as prose.
typedef Found = ({String title, Address address, String? text});

/// A page's address, as a person reads it: as shown, where a link to it goes
/// if one may, and its host, or else the address.
typedef Address = ({String url, String? link, String site});

/// A finished web call's `output`, as a person reads it. Null for any other
/// call, or an output not of the shape `lexebot` writes, which shows as its
/// text.
WebResult? webResult(String? name, ToolStatus status, String output) {
  if (status != ToolStatus.done || !_webTools.contains(name)) return null;
  return switch ((name, _decode(output))) {
    ("web_search", {"results": final List<dynamic> results}) => _foundPages(
      results,
    ),
    ("read_page", final Map<String, dynamic> page) => _readPage(page),
    _ => null,
  };
}

/// A failed web call's `output`, with the framed server words that `lexebot`
/// ends it with unframed and quoted, as `… said: “…”`. Any other output as it
/// is.
String failureText(String? name, ToolStatus status, String output) {
  if (status != ToolStatus.failed || !_webTools.contains(name)) return output;
  final at = output.indexOf("{");
  final words = at < 0 ? null : _unframed(_decode(output.substring(at)));
  return words == null ? output : "${output.substring(0, at)}“$words”";
}

/// Why a failed call failed, on a line, from its `text`; null if it doesn't
/// say. A command's text ends with its status as its last paragraph, which
/// is the line, unless that is the exit status `exitCode` that labels the
/// call; then the line is from what came before.
String? whyFailed(String? name, int? exitCode, String text) {
  if (name != "shell") return failureLine(text);
  final end = text.lastIndexOf("\n\n");
  final (before, status) = end < 0
      ? ("", text)
      : (text.substring(0, end), text.substring(end + 2));
  return failureLine(exitCode == null ? status : before);
}

/// The most characters of a failure's line, which a card clips besides.
const _failureChars = 200;

/// A line's start, up to one char past [_failureChars], past blank lines.
final _failureLine = RegExp(r"\S[^\n]{0,200}", unicode: true);

/// The first line of `text`, a failed call's, that isn't blank, which its
/// card shows under its title, cut to [_failureChars] characters; null if
/// none.
String? failureLine(String text) {
  final line = _failureLine.firstMatch(text)?[0]?.trimRight();
  if (line == null || line.isEmpty) return null;
  final chars = line.runes;
  if (chars.length <= _failureChars) return line;
  return "${String.fromCharCodes(chars.take(_failureChars - 1))}…";
}

/// The tools that look at the web.
const _webTools = {"web_search", "read_page"};

/// Text from outside, such as a page's title, which `lexebot` frames for the
/// model as `{"untrusted": text}`, with a `cut` note if it shortened it.
typedef _Outside = ({String text, bool cut});

/// `value`, unless it isn't such a frame.
_Outside? _outside(Object? value) => switch (value) {
  {"untrusted": final String text, "cut": String()} => (text: text, cut: true),
  {"untrusted": final String text} => (text: text, cut: false),
  _ => null,
};

/// `text` as shown: ending in "…" if cut.
String _shown(_Outside text) => text.cut ? "${text.text}…" : text.text;

/// `value`'s text as shown, unless it isn't a frame.
String? _unframed(Object? value) => switch (_outside(value)) {
  final text? => _shown(text),
  null => null,
};

/// A search's results, unless one lacks a title or an address.
FoundPages? _foundPages(List<dynamic> results) {
  final pages = results.map(_found).nonNulls.toList();
  return pages.length == results.length ? FoundPages(pages) : null;
}

Found? _found(Object? result) {
  if (result is! Map<String, dynamic>) return null;
  final title = _unframed(result["title"]);
  final url = _outside(result["url"]);
  if (title == null || url == null) return null;
  final text = _unframed(result["description"]);
  return (
    title: unmarked(title),
    address: _address(url),
    text: text == null ? null : unmarked(text),
  );
}

/// `text` as prose, with its markdown's marks dropped and its white space run
/// together. A search result's title and text are cut from pages as markdown.
/// A mark is dropped, never acted on, so no link is made and HTML stays as it
/// is. What may not be a mark stays, as in `#hashtag` and `C#`, and so does a
/// text of marks alone.
String unmarked(String text) {
  var prose = text
      .replaceAll(_rule, "")
      .replaceAll(_lineMarks, "")
      .replaceAllMapped(_tableRow, (row) => row[0]!.replaceAll("|", " "));
  // Twice, for marks inside marks, as in `**_both_**` or a linked image.
  for (var i = 0; i < 2; i++) {
    prose = prose
        .replaceAllMapped(_link, (link) => link[1]!)
        .replaceAllMapped(_emphasis, (marked) => "${marked[1]}${marked[3]}");
  }
  final shown = _oneLine(prose.replaceAllMapped(_code, (code) => code[1]!));
  return shown.isEmpty ? _oneLine(text) : shown;
}

/// A line of marks alone: a rule, or the line under a table's head.
final _rule = RegExp(
  r"^[ \t]*(?:[-*_=][ \t]*){3,}$|^(?=.*\|)(?=.*-)[ \t|:-]+$",
  multiLine: true,
);

/// Quote marks at a line's start, then a heading's or a list's.
final _lineMarks = RegExp(
  r"^[ \t]*(?:>[ \t]?)*(?:#{1,6}(?:[ \t]+|$)|[-*+][ \t]+)?",
  multiLine: true,
);

/// A table's row, whose pipes go.
final _tableRow = RegExp(r"^\|.*$", multiLine: true);

/// A link, or an image, as `[text](address)` or `![alt](address "title")`.
final _link = RegExp(
  r'!?\[([^[\]\n]*)\]\((?:[^()\s]|\([^()\s]*\))*(?:[ \t]+"[^"\n]*")?\)',
);

/// Emphasis marks paired around words, but not inside a word or a file's
/// name, as in `snake_case` or `__init__.py`, nor before a space, as in
/// `2 * 3`, nor against a code mark.
final _emphasis = RegExp(
  r"(^|[^\p{L}\p{N}_*`\\])(\*\*|__|\*|_)(\S(?:.*?\S)?)\2"
  r"(?![\p{L}\p{N}_*`]|\.[\p{L}\p{N}])",
  multiLine: true,
  unicode: true,
);

final _code = RegExp(r"`([^`\n]+)`");

ReadPage? _readPage(Map<String, dynamic> page) {
  final url = _outside(page["url"]);
  if (url == null) return null;
  // A page without text says why in words of the tool's own.
  final said = [page["empty"], page["unread"]].whereType<String>().firstOrNull;
  return ReadPage(
    title: _unframed(page["title"]),
    address: _address(url),
    text: _unframed(page["text"]) ?? said ?? "",
    lines: switch (page["lines"]) {
      final String lines => lines,
      _ => null,
    },
  );
}

/// `url` as a person reads it. A cut address isn't the page's, so no link.
Address _address(_Outside url) {
  final shown = _shown(url);
  final host = Uri.tryParse(url.text)?.host ?? "";
  return (
    url: shown,
    link: url.cut ? null : pageLink(url.text),
    site: host.isEmpty ? shown : host,
  );
}
