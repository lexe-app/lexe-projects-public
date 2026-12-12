// Code in colour: highlight.js's grammars of the languages an assistant
// writes most, ported to Dart by re_highlight. Its tokens become text spans
// here, each coloured by its scope's kind or not at all, as on the web.

import 'package:flutter/painting.dart';
import 'package:lexe_bot/style.dart' show LxCodeColors;
import 'package:re_highlight/languages/bash.dart' show langBash;
import 'package:re_highlight/languages/c.dart' show langC;
import 'package:re_highlight/languages/cpp.dart' show langCpp;
import 'package:re_highlight/languages/csharp.dart' show langCsharp;
import 'package:re_highlight/languages/css.dart' show langCss;
import 'package:re_highlight/languages/diff.dart' show langDiff;
import 'package:re_highlight/languages/dockerfile.dart' show langDockerfile;
import 'package:re_highlight/languages/go.dart' show langGo;
import 'package:re_highlight/languages/ini.dart' show langIni;
import 'package:re_highlight/languages/java.dart' show langJava;
import 'package:re_highlight/languages/javascript.dart' show langJavascript;
import 'package:re_highlight/languages/json.dart' show langJson;
import 'package:re_highlight/languages/kotlin.dart' show langKotlin;
import 'package:re_highlight/languages/makefile.dart' show langMakefile;
import 'package:re_highlight/languages/markdown.dart' show langMarkdown;
import 'package:re_highlight/languages/php.dart' show langPhp;
import 'package:re_highlight/languages/python.dart' show langPython;
import 'package:re_highlight/languages/ruby.dart' show langRuby;
import 'package:re_highlight/languages/rust.dart' show langRust;
import 'package:re_highlight/languages/shell.dart' show langShell;
import 'package:re_highlight/languages/sql.dart' show langSql;
import 'package:re_highlight/languages/swift.dart' show langSwift;
import 'package:re_highlight/languages/typescript.dart' show langTypescript;
import 'package:re_highlight/languages/xml.dart' show langXml;
import 'package:re_highlight/languages/yaml.dart' show langYaml;
import 'package:re_highlight/re_highlight.dart'
    show DataNode, Highlight, HighlightRenderer;

/// The longest code coloured; longer code shows plain.
const int maxColoured = 50000;

// Each with its aliases, as `sh`, `py`, `ts`, `html` and `toml`.
final Highlight _languages = Highlight()
  ..registerLanguages({
    "bash": langBash,
    "c": langC,
    "cpp": langCpp,
    "csharp": langCsharp,
    "css": langCss,
    "diff": langDiff,
    "dockerfile": langDockerfile,
    "go": langGo,
    "ini": langIni,
    "java": langJava,
    "javascript": langJavascript,
    "json": langJson,
    "kotlin": langKotlin,
    "makefile": langMakefile,
    "markdown": langMarkdown,
    "php": langPhp,
    "python": langPython,
    "ruby": langRuby,
    "rust": langRust,
    "shell": langShell,
    "sql": langSql,
    "swift": langSwift,
    "typescript": langTypescript,
    "xml": langXml,
    "yaml": langYaml,
  });

/// `code` as coloured tokens of `lang`, a language's name or alias; null if
/// `lang` isn't a language here, the code is longer than [maxColoured], or
/// the grammar broke on it.
TextSpan? highlight(String? lang, String code, LxCodeColors colors) {
  if (lang == null || code.length > maxColoured) return null;
  if (_languages.getLanguage(lang) == null) return null;
  final result = _languages.highlight(code: code, language: lang);
  // The tokens stop where the grammar failed, so the code shows plain.
  if (result.errorRaised != null) return null;
  final spans = _Spans(colors);
  result.render(spans);
  return spans.stack.single.single as TextSpan;
}

/// Builds the tokens' spans, a list of children per open token.
class _Spans implements HighlightRenderer {
  _Spans(this.colors);

  final LxCodeColors colors;
  final List<List<InlineSpan>> stack = [[]];

  @override
  void addText(String text) => this.stack.last.add(TextSpan(text: text));

  @override
  void openNode(DataNode node) => this.stack.add([]);

  @override
  void closeNode(DataNode node) {
    final children = this.stack.removeLast();
    final scope = node.scope;
    final style = scope == null ? null : _style(scope, this.colors);
    this.stack.last.add(TextSpan(children: children, style: style));
  }
}

/// A token's style by its scope's kind: `title.function` is a `title`.
TextStyle? _style(String scope, LxCodeColors c) =>
    switch (scope.split(".").first) {
      "keyword" ||
      "doctag" ||
      "selector-tag" ||
      "template-tag" => TextStyle(color: c.keyword),
      "string" ||
      "regexp" ||
      "char" ||
      "link" ||
      "code" ||
      "addition" => TextStyle(color: c.string),
      "number" ||
      "literal" ||
      "symbol" ||
      "bullet" ||
      "built_in" ||
      "type" ||
      "attr" ||
      "attribute" ||
      "property" ||
      "selector-attr" ||
      "selector-pseudo" => TextStyle(color: c.number),
      "title" ||
      "section" ||
      "selector-id" ||
      "selector-class" => TextStyle(color: c.title),
      "name" ||
      "variable" ||
      "template-variable" ||
      "deletion" => TextStyle(color: c.name),
      "comment" ||
      "quote" => TextStyle(color: c.comment, fontStyle: FontStyle.italic),
      "meta" => TextStyle(color: c.meta),
      _ => null,
    };
