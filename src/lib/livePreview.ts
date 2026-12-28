import { syntaxTree } from "@codemirror/language";
import {
  Facet,
  RangeSetBuilder,
  StateField,
  type EditorState,
  type Extension,
} from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  ViewPlugin,
  type ViewUpdate,
  WidgetType,
} from "@codemirror/view";
import katex from "katex";
import { resolveImageSrc } from "./tauri";
import type { ResolvedTheme } from "../types";

export const docPathFacet = Facet.define<string | null, string | null>({
  combine: (vals) => (vals.length ? vals[vals.length - 1] : null),
});

export const focusModeFacet = Facet.define<boolean, boolean>({
  combine: (vals) => vals.some(Boolean),
});

export const themeFacet = Facet.define<ResolvedTheme, ResolvedTheme>({
  combine: (vals) => (vals.length ? vals[vals.length - 1] : "light"),
});

function selectionTouchesRange(state: EditorState, from: number, to: number): boolean {
  for (const range of state.selection.ranges) {
    if (range.from <= to && range.to >= from) {
      return true;
    }
  }
  return false;
}

function selectionTouchesLine(state: EditorState, pos: number): boolean {
  const line = state.doc.lineAt(pos);
  return selectionTouchesRange(state, line.from, line.to);
}

function isSameLine(state: EditorState, from: number, to: number): boolean {
  return state.doc.lineAt(from).number === state.doc.lineAt(to).number;
}

class CheckboxWidget extends WidgetType {
  constructor(
    readonly checked: boolean,
    readonly pos: number
  ) {
    super();
  }

  eq(other: CheckboxWidget): boolean {
    return other.checked === this.checked && other.pos === this.pos;
  }

  toDOM(view: EditorView): HTMLElement {
    const input = document.createElement("input");
    input.type = "checkbox";
    input.checked = this.checked;
    input.className = "kerno-cm-checkbox";
    input.setAttribute("aria-label", "Toggle task item");
    input.addEventListener("mousedown", (e) => {
      e.preventDefault();
      const next = this.checked ? "[ ]" : "[x]";
      view.dispatch({
        changes: { from: this.pos, to: this.pos + 3, insert: next },
      });
    });
    return input;
  }

  ignoreEvent(): boolean {
    return true;
  }
}

class ImageWidget extends WidgetType {
  constructor(
    readonly src: string,
    readonly alt: string
  ) {
    super();
  }

  eq(other: ImageWidget): boolean {
    return other.src === this.src && other.alt === this.alt;
  }

  toDOM(): HTMLElement {
    const figure = document.createElement("span");
    figure.className = "kerno-cm-image-wrap";
    const img = document.createElement("img");
    img.src = this.src;
    img.alt = this.alt;
    img.className = "kerno-cm-image";
    img.loading = "lazy";
    figure.appendChild(img);
    if (this.alt) {
      const caption = document.createElement("span");
      caption.className = "kerno-cm-image-caption";
      caption.textContent = this.alt;
      figure.appendChild(caption);
    }
    return figure;
  }

  ignoreEvent(): boolean {
    return false;
  }
}

class HorizontalRuleWidget extends WidgetType {
  eq(): boolean {
    return true;
  }

  toDOM(): HTMLElement {
    const hr = document.createElement("div");
    hr.className = "kerno-cm-hr";
    return hr;
  }
}

class MathWidget extends WidgetType {
  constructor(
    readonly formula: string,
    readonly displayMode: boolean
  ) {
    super();
  }

  eq(other: MathWidget): boolean {
    return other.formula === this.formula && other.displayMode === this.displayMode;
  }

  toDOM(): HTMLElement {
    const wrapper = document.createElement(this.displayMode ? "div" : "span");
    wrapper.className = this.displayMode
      ? "kerno-cm-math-block"
      : "kerno-cm-math-inline";
    try {
      katex.render(this.formula, wrapper, {
        displayMode: this.displayMode,
        throwOnError: false,
      });
    } catch {
      wrapper.textContent = this.formula;
    }
    return wrapper;
  }

  ignoreEvent(): boolean {
    return false;
  }
}

class MermaidWidget extends WidgetType {
  constructor(
    readonly code: string,
    readonly isDark: boolean
  ) {
    super();
  }

  eq(other: MermaidWidget): boolean {
    return other.code === this.code && other.isDark === this.isDark;
  }

  toDOM(): HTMLElement {
    const container = document.createElement("div");
    container.className = "kerno-cm-mermaid";
    container.textContent = "Rendering diagram...";

    const id = `kerno-mmd-${Math.random().toString(36).slice(2, 9)}`;

    import("mermaid")
      .then(async ({ default: mermaid }) => {
        mermaid.initialize({
          startOnLoad: false,
          theme: this.isDark ? "dark" : "neutral",
          securityLevel: "strict",
          fontFamily:
            '-apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", sans-serif',
        });
        const { svg } = await mermaid.render(id, this.code);
        container.innerHTML = svg;
      })
      .catch(() => {
        container.textContent = "Mermaid 语法有误，点击图表以编辑源码";
        container.classList.add("is-error");
      });

    return container;
  }

  ignoreEvent(): boolean {
    return false;
  }
}

function splitTableRow(line: string): string[] {
  const trimmed = line.trim().replace(/^\|/, "").replace(/\|$/, "");
  return trimmed.split("|").map((cell) => cell.trim());
}

function parseAlignments(sepLine: string): ("left" | "center" | "right")[] {
  return splitTableRow(sepLine).map((cell) => {
    const left = cell.startsWith(":");
    const right = cell.endsWith(":");
    if (left && right) return "center";
    if (right) return "right";
    return "left";
  });
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

function renderCellInline(raw: string): string {
  let html = escapeHtml(raw);
  html = html.replace(/`([^`]+)`/g, '<code class="kerno-cm-inline-code">$1</code>');
  html = html.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  html = html.replace(/~~([^~]+)~~/g, "<del>$1</del>");
  html = html.replace(/\*([^*]+)\*/g, "<em>$1</em>");
  return html;
}

class TableWidget extends WidgetType {
  constructor(readonly raw: string) {
    super();
  }

  eq(other: TableWidget): boolean {
    return other.raw === this.raw;
  }

  toDOM(): HTMLElement {
    const wrap = document.createElement("div");
    wrap.className = "kerno-cm-table-wrap";
    const lines = this.raw.trim().split("\n");
    if (lines.length < 2) {
      wrap.textContent = this.raw;
      return wrap;
    }

    const headers = splitTableRow(lines[0]);
    const aligns = parseAlignments(lines[1]);
    const bodyRows = lines.slice(2).map(splitTableRow);

    const table = document.createElement("table");
    table.className = "kerno-cm-table";

    const thead = document.createElement("thead");
    const trHead = document.createElement("tr");
    headers.forEach((h, i) => {
      const th = document.createElement("th");
      th.style.textAlign = aligns[i] || "left";
      th.innerHTML = renderCellInline(h);
      trHead.appendChild(th);
    });
    thead.appendChild(trHead);
    table.appendChild(thead);

    const tbody = document.createElement("tbody");
    for (const row of bodyRows) {
      const tr = document.createElement("tr");
      headers.forEach((_, i) => {
        const td = document.createElement("td");
        td.style.textAlign = aligns[i] || "left";
        td.innerHTML = renderCellInline(row[i] ?? "");
        tr.appendChild(td);
      });
      tbody.appendChild(tr);
    }
    table.appendChild(tbody);
    wrap.appendChild(table);
    return wrap;
  }

  ignoreEvent(): boolean {
    return false;
  }
}

interface DecoItem {
  from: number;
  to: number;
  deco: Decoration;
  isReplace?: boolean;
}

function finalizeDecorations(items: DecoItem[]): DecorationSet {
  items.sort((a, b) => {
    if (a.from !== b.from) return a.from - b.from;
    const sideDiff = a.deco.startSide - b.deco.startSide;
    if (sideDiff !== 0) return sideDiff;
    return a.to - b.to;
  });

  const builder = new RangeSetBuilder<Decoration>();
  let lastReplaceEnd = -1;
  for (const item of items) {
    if (item.isReplace) {
      if (item.from < lastReplaceEnd) continue;
      lastReplaceEnd = item.to;
    }
    builder.add(item.from, item.to, item.deco);
  }
  return builder.finish();
}

interface CachedBlockSpan {
  from: number;
  to: number;
  kind: "math" | "mermaid" | "table";
  payload: string;
}

/**
 * Scans block structures ($$...$$, ```mermaid```, GFM tables) ONLY when the document changes.
 * Avoids full-document string copies and regex scans on every cursor/selection movement.
 */
function scanBlockSpans(state: EditorState): CachedBlockSpan[] {
  const spans: CachedBlockSpan[] = [];
  const fullText = state.doc.toString();

  const blockMathRe = /(^|\n)\$\$\n([\s\S]+?)\n\$\$(?=\n|$)/g;
  let bm: RegExpExecArray | null;
  while ((bm = blockMathRe.exec(fullText)) !== null) {
    const formula = bm[2].trim();
    if (formula) {
      spans.push({
        from: bm.index + bm[1].length,
        to: bm.index + bm[0].length,
        kind: "math",
        payload: formula,
      });
    }
  }

  const mermaidRe = /(^|\n)```mermaid[ \t]*\n([\s\S]+?)\n```(?=\n|$)/gi;
  let mm: RegExpExecArray | null;
  while ((mm = mermaidRe.exec(fullText)) !== null) {
    const code = mm[2].trim();
    if (code) {
      spans.push({
        from: mm.index + mm[1].length,
        to: mm.index + mm[0].length,
        kind: "mermaid",
        payload: code,
      });
    }
  }

  const tableRe = /(^|\n)(\|[^\n]+\|\n\|[ \t:|-]+\|(?:\n\|[^\n]+\|)*)(?=\n|$)/g;
  let tm: RegExpExecArray | null;
  while ((tm = tableRe.exec(fullText)) !== null) {
    spans.push({
      from: tm.index + tm[1].length,
      to: tm.index + tm[0].length,
      kind: "table",
      payload: tm[2],
    });
  }

  return spans;
}

const blockSpansField = StateField.define<CachedBlockSpan[]>({
  create(state) {
    return scanBlockSpans(state);
  },
  update(spans, tr) {
    return tr.docChanged ? scanBlockSpans(tr.state) : spans;
  },
});

function buildBlockDecorations(state: EditorState): DecorationSet {
  const spans = state.field(blockSpansField);
  if (spans.length === 0) return Decoration.none;

  const items: DecoItem[] = [];
  const isDark = state.facet(themeFacet) === "dark";

  for (const span of spans) {
    if (selectionTouchesRange(state, span.from, span.to)) continue;
    let widget: WidgetType;
    if (span.kind === "math") {
      widget = new MathWidget(span.payload, true);
    } else if (span.kind === "mermaid") {
      widget = new MermaidWidget(span.payload, isDark);
    } else {
      widget = new TableWidget(span.payload);
    }
    items.push({
      from: span.from,
      to: span.to,
      deco: Decoration.replace({ widget, block: true }),
      isReplace: true,
    });
  }

  return finalizeDecorations(items);
}

const liveBlockPreviewField = StateField.define<DecorationSet>({
  create(state) {
    return buildBlockDecorations(state);
  },
  update(decos, tr) {
    if (tr.docChanged || tr.selection || tr.reconfigured) {
      return buildBlockDecorations(tr.state);
    }
    return decos;
  },
  provide: (f) => EditorView.decorations.from(f),
});

/**
 * ViewPlugin for single-line inline & line decorations.
 */
function buildInlineDecorations(view: EditorView): DecorationSet {
  const { state } = view;
  const items: DecoItem[] = [];
  const hiddenMark = Decoration.replace({});
  const codeRanges: Array<[number, number]> = [];
  const isInsideCode = (a: number, b: number) =>
    codeRanges.some(([cFrom, cTo]) => a < cTo && b > cFrom);

  for (const { from, to } of view.visibleRanges) {
    syntaxTree(state).iterate({
      from,
      to,
      enter(node) {
        const name = node.name;
        const nFrom = node.from;
        const nTo = node.to;

        // ATX Headings
        if (/^ATXHeading[1-6]$/.test(name)) {
          const level = Number(name.slice(-1));
          const line = state.doc.lineAt(nFrom);
          items.push({
            from: line.from,
            to: line.from,
            deco: Decoration.line({ class: `kerno-cm-h${level}` }),
          });
          if (!selectionTouchesLine(state, nFrom)) {
            const m = /^(#{1,6}\s+)/.exec(line.text);
            if (m) {
              items.push({
                from: line.from,
                to: line.from + m[1].length,
                deco: hiddenMark,
                isReplace: true,
              });
            }
          }
          return;
        }

        // Blockquote
        if (name === "Blockquote") {
          const startLine = state.doc.lineAt(nFrom).number;
          const endLine = state.doc.lineAt(nTo).number;
          for (let ln = startLine; ln <= endLine; ln++) {
            const line = state.doc.line(ln);
            items.push({
              from: line.from,
              to: line.from,
              deco: Decoration.line({ class: "kerno-cm-quote" }),
            });
            if (!selectionTouchesLine(state, line.from)) {
              const m = /^(\s*>\s?)/.exec(line.text);
              if (m) {
                items.push({
                  from: line.from,
                  to: line.from + m[1].length,
                  deco: hiddenMark,
                  isReplace: true,
                });
              }
            }
          }
          return;
        }

        // Horizontal rule
        if (name === "HorizontalRule" && isSameLine(state, nFrom, nTo)) {
          if (!selectionTouchesLine(state, nFrom)) {
            items.push({
              from: nFrom,
              to: nTo,
              deco: Decoration.replace({ widget: new HorizontalRuleWidget() }),
              isReplace: true,
            });
          }
          return;
        }

        // Fenced code blocks
        if (name === "FencedCode") {
          codeRanges.push([nFrom, nTo]);
          const startLine = state.doc.lineAt(nFrom).number;
          const endLine = state.doc.lineAt(nTo).number;
          for (let ln = startLine; ln <= endLine; ln++) {
            const line = state.doc.line(ln);
            const cls =
              ln === startLine
                ? "kerno-cm-codeblock kerno-cm-codeblock-start"
                : ln === endLine
                  ? "kerno-cm-codeblock kerno-cm-codeblock-end"
                  : "kerno-cm-codeblock";
            items.push({
              from: line.from,
              to: line.from,
              deco: Decoration.line({ class: cls }),
            });
          }
          return;
        }

        // Strong
        if (name === "StrongEmphasis") {
          items.push({
            from: nFrom,
            to: nTo,
            deco: Decoration.mark({ class: "kerno-cm-strong" }),
          });
          if (
            isSameLine(state, nFrom, nTo) &&
            !selectionTouchesRange(state, nFrom, nTo) &&
            nTo - nFrom >= 4
          ) {
            items.push({ from: nFrom, to: nFrom + 2, deco: hiddenMark, isReplace: true });
            items.push({ from: nTo - 2, to: nTo, deco: hiddenMark, isReplace: true });
          }
          return;
        }

        // Emphasis
        if (name === "Emphasis") {
          items.push({
            from: nFrom,
            to: nTo,
            deco: Decoration.mark({ class: "kerno-cm-em" }),
          });
          if (
            isSameLine(state, nFrom, nTo) &&
            !selectionTouchesRange(state, nFrom, nTo) &&
            nTo - nFrom >= 2
          ) {
            items.push({ from: nFrom, to: nFrom + 1, deco: hiddenMark, isReplace: true });
            items.push({ from: nTo - 1, to: nTo, deco: hiddenMark, isReplace: true });
          }
          return;
        }

        // Strikethrough
        if (name === "Strikethrough") {
          items.push({
            from: nFrom,
            to: nTo,
            deco: Decoration.mark({ class: "kerno-cm-strike" }),
          });
          if (
            isSameLine(state, nFrom, nTo) &&
            !selectionTouchesRange(state, nFrom, nTo) &&
            nTo - nFrom >= 4
          ) {
            items.push({ from: nFrom, to: nFrom + 2, deco: hiddenMark, isReplace: true });
            items.push({ from: nTo - 2, to: nTo, deco: hiddenMark, isReplace: true });
          }
          return;
        }

        // Inline code
        if (name === "InlineCode") {
          codeRanges.push([nFrom, nTo]);
          items.push({
            from: nFrom,
            to: nTo,
            deco: Decoration.mark({ class: "kerno-cm-inline-code" }),
          });
          if (
            isSameLine(state, nFrom, nTo) &&
            !selectionTouchesRange(state, nFrom, nTo) &&
            nTo - nFrom >= 2
          ) {
            const raw = state.doc.sliceString(nFrom, nTo);
            const m = /^(`+)/.exec(raw);
            if (m && nTo - nFrom > m[1].length * 2) {
              const tickLen = m[1].length;
              items.push({
                from: nFrom,
                to: nFrom + tickLen,
                deco: hiddenMark,
                isReplace: true,
              });
              items.push({
                from: nTo - tickLen,
                to: nTo,
                deco: hiddenMark,
                isReplace: true,
              });
            }
          }
          return;
        }

        // Task list checkbox: hide preceding "- " / "* " list marker too so no double bullet
        if (name === "TaskMarker" && isSameLine(state, nFrom, nTo)) {
          const text = state.doc.sliceString(nFrom, nTo);
          const checked = text.toLowerCase() === "[x]";
          if (!selectionTouchesRange(state, nFrom, nTo)) {
            const line = state.doc.lineAt(nFrom);
            const prefix = state.doc.sliceString(line.from, nFrom);
            const dashMatch = /([-*+]\s+)$/.exec(prefix);
            if (dashMatch && !selectionTouchesLine(state, nFrom)) {
              items.push({
                from: nFrom - dashMatch[1].length,
                to: nFrom,
                deco: hiddenMark,
                isReplace: true,
              });
            }
            items.push({
              from: nFrom,
              to: nTo,
              deco: Decoration.replace({
                widget: new CheckboxWidget(checked, nFrom),
              }),
              isReplace: true,
            });
          }
          return;
        }

        // Images ![alt](src)
        if (name === "Image" && isSameLine(state, nFrom, nTo)) {
          if (!selectionTouchesRange(state, nFrom, nTo)) {
            const raw = state.doc.sliceString(nFrom, nTo);
            const m = /^!\[([^\]]*)\]\(([^)\s]+)(?:\s+"[^"]*")?\)$/.exec(raw);
            if (m) {
              const resolved = resolveImageSrc(m[2], state.facet(docPathFacet));
              items.push({
                from: nFrom,
                to: nTo,
                deco: Decoration.replace({
                  widget: new ImageWidget(resolved, m[1]),
                }),
                isReplace: true,
              });
            }
          }
          return;
        }

        // Markdown links [label](url) with data-url attribute for Mod+Click
        if (name === "Link") {
          const raw = state.doc.sliceString(nFrom, nTo);
          const m = /^\[([^\]]+)\]\(([^)]+)\)$/.exec(raw);
          items.push({
            from: nFrom,
            to: nTo,
            deco: Decoration.mark({
              class: "kerno-cm-link",
              attributes: m ? { "data-url": m[2], title: `按住 Ctrl/⌘ 点击打开: ${m[2]}` } : {},
            }),
          });
          if (
            m &&
            isSameLine(state, nFrom, nTo) &&
            !selectionTouchesRange(state, nFrom, nTo)
          ) {
            items.push({ from: nFrom, to: nFrom + 1, deco: hiddenMark, isReplace: true });
            items.push({
              from: nFrom + 1 + m[1].length,
              to: nTo,
              deco: hiddenMark,
              isReplace: true,
            });
          }
        }
      },
    });

    const slice = state.doc.sliceString(from, to);

    // Inline KaTeX math ($...$) — skip code blocks and inline code
    const inlineMathRe = /(?<!\$)\$(?!\$)([^$\n]+?)(?<!\$)\$(?!\$)/g;
    let im: RegExpExecArray | null;
    while ((im = inlineMathRe.exec(slice)) !== null) {
      const mFrom = from + im.index;
      const mTo = mFrom + im[0].length;
      if (
        !isInsideCode(mFrom, mTo) &&
        isSameLine(state, mFrom, mTo) &&
        !selectionTouchesRange(state, mFrom, mTo)
      ) {
        const formula = im[1].trim();
        if (formula) {
          items.push({
            from: mFrom,
            to: mTo,
            deco: Decoration.replace({
              widget: new MathWidget(formula, false),
            }),
            isReplace: true,
          });
        }
      }
    }

    // Wikilinks [[Target]] or [[Target|Alias]] — skip code blocks and inline code
    const wikiRe = /\[\[([^\]|\n]+)(?:\|([^\]\n]+))?\]\]/g;
    let wm: RegExpExecArray | null;
    while ((wm = wikiRe.exec(slice)) !== null) {
      const wFrom = from + wm.index;
      const wTo = wFrom + wm[0].length;
      if (isInsideCode(wFrom, wTo)) continue;
      const target = wm[1].trim();
      items.push({
        from: wFrom,
        to: wTo,
        deco: Decoration.mark({
          class: "kerno-cm-wikilink",
          attributes: {
            "data-wikilink": target,
            title: `按住 Ctrl/⌘ 点击跳转到「${target}」`,
          },
        }),
      });
      if (isSameLine(state, wFrom, wTo) && !selectionTouchesRange(state, wFrom, wTo)) {
        items.push({ from: wFrom, to: wFrom + 2, deco: hiddenMark, isReplace: true });
        items.push({ from: wTo - 2, to: wTo, deco: hiddenMark, isReplace: true });
      }
    }
  }

  // Focus mode: mark active line
  if (state.facet(focusModeFacet)) {
    const activeLine = state.doc.lineAt(state.selection.main.head);
    items.push({
      from: activeLine.from,
      to: activeLine.from,
      deco: Decoration.line({ class: "kerno-cm-focus-active" }),
    });
  }

  return finalizeDecorations(items);
}

const liveInlinePreviewPlugin = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = buildInlineDecorations(view);
    }
    update(update: ViewUpdate) {
      if (update.docChanged || update.viewportChanged || update.selectionSet) {
        this.decorations = buildInlineDecorations(update.view);
      }
    }
  },
  {
    decorations: (v) => v.decorations,
  }
);

export const livePreviewExtension: Extension = [
  blockSpansField,
  liveBlockPreviewField,
  liveInlinePreviewPlugin,
];
