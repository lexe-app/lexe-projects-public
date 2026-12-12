/**
 * Code in colour: highlight.js's grammars of the languages an assistant
 * writes most, through lowlight, which gives a tree of tokens, never HTML.
 * The tree becomes text nodes, and spans whose class is a key of `SCOPES`.
 * This module is its own chunk, loaded once a code block shows.
 */

import bash from "highlight.js/lib/languages/bash";
import c from "highlight.js/lib/languages/c";
import cpp from "highlight.js/lib/languages/cpp";
import csharp from "highlight.js/lib/languages/csharp";
import css from "highlight.js/lib/languages/css";
import diff from "highlight.js/lib/languages/diff";
import dockerfile from "highlight.js/lib/languages/dockerfile";
import go from "highlight.js/lib/languages/go";
import ini from "highlight.js/lib/languages/ini";
import java from "highlight.js/lib/languages/java";
import javascript from "highlight.js/lib/languages/javascript";
import json from "highlight.js/lib/languages/json";
import kotlin from "highlight.js/lib/languages/kotlin";
import makefile from "highlight.js/lib/languages/makefile";
import markdown from "highlight.js/lib/languages/markdown";
import php from "highlight.js/lib/languages/php";
import python from "highlight.js/lib/languages/python";
import ruby from "highlight.js/lib/languages/ruby";
import rust from "highlight.js/lib/languages/rust";
import shell from "highlight.js/lib/languages/shell";
import sql from "highlight.js/lib/languages/sql";
import swift from "highlight.js/lib/languages/swift";
import typescript from "highlight.js/lib/languages/typescript";
import xml from "highlight.js/lib/languages/xml";
import yaml from "highlight.js/lib/languages/yaml";
import { createLowlight } from "lowlight";

// Each with its aliases, as `sh`, `py`, `ts`, `html` and `toml`.
const lowlight = createLowlight({
  bash,
  c,
  cpp,
  csharp,
  css,
  diff,
  dockerfile,
  go,
  ini,
  java,
  javascript,
  json,
  kotlin,
  makefile,
  markdown,
  php,
  python,
  ruby,
  rust,
  shell,
  sql,
  swift,
  typescript,
  xml,
  yaml,
});

/** The scopes of highlight.js that are coloured, by the colour's class. */
const SCOPES = {
  "tok-keyword": ["keyword", "doctag", "selector-tag", "template-tag"],
  "tok-string": ["string", "regexp", "char", "link", "code", "addition"],
  "tok-number": [
    "number",
    "literal",
    "symbol",
    "bullet",
    "built_in",
    "type",
    "attr",
    "attribute",
    "property",
    "selector-attr",
    "selector-pseudo",
  ],
  "tok-title": ["title", "section", "selector-id", "selector-class"],
  "tok-name": ["name", "variable", "template-variable", "deletion"],
  "tok-comment": ["comment", "quote"],
  "tok-meta": ["meta"],
};

/** The class of a span by its first class in the tree, e.g. `hljs-title`. */
const CLASSES = new Map(
  Object.entries(SCOPES).flatMap(([kind, scopes]) =>
    scopes.map((scope): [string, string] => [`hljs-${scope}`, kind]),
  ),
);

type Tree = ReturnType<typeof lowlight.highlight>;
type TreeNode = Tree["children"][number];

/**
 * Puts `text` in `code` as coloured tokens of `lang`, a name or an alias,
 * if it is a language here and its grammar reads the text; else leaves
 * `code` as it is.
 */
export function highlight(code: Element, lang: string, text: string): void {
  const name = lang.toLowerCase();
  if (!lowlight.registered(name)) return;
  let tree: Tree;
  try {
    tree = lowlight.highlight(name, text);
  } catch {
    // The grammar failed on this text, so the code stays plain.
    return;
  }
  const doc = code.ownerDocument;
  const fragment = doc.createDocumentFragment();
  append(doc, fragment, tree.children);
  code.replaceChildren(fragment);
}

/** Appends `tree` to `parent` as text, and spans for the coloured tokens. */
function append(
  doc: Document,
  parent: ParentNode,
  tree: readonly TreeNode[],
): void {
  for (const node of tree) {
    if (node.type === "text") {
      parent.append(node.value);
    } else if (node.type === "element") {
      const scope = node.properties.className;
      const kind = Array.isArray(scope) && CLASSES.get(String(scope[0]));
      if (!kind) {
        append(doc, parent, node.children);
        continue;
      }
      const span = doc.createElement("span");
      span.className = kind;
      append(doc, span, node.children);
      parent.append(span);
    }
  }
}
