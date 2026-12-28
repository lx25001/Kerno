import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useRef,
} from "react";
import {
  defaultKeymap,
  history,
  historyKeymap,
  indentWithTab,
} from "@codemirror/commands";
import { markdown, markdownLanguage } from "@codemirror/lang-markdown";
import {
  HighlightStyle,
  bracketMatching,
  syntaxHighlighting,
} from "@codemirror/language";
import { languages } from "@codemirror/language-data";
import { search, searchKeymap } from "@codemirror/search";
import { Compartment, EditorState } from "@codemirror/state";
import {
  EditorView,
  drawSelection,
  dropCursor,
  highlightActiveLine,
  keymap,
  lineNumbers,
  placeholder,
} from "@codemirror/view";
import { tags } from "@lezer/highlight";
import {
  docPathFacet,
  focusModeFacet,
  livePreviewExtension,
  themeFacet,
} from "../lib/livePreview";
import { openExternalUrl, savePastedImage } from "../lib/tauri";
import type { EditorMode, FontFamilyPref, ResolvedTheme } from "../types";

export type FormatAction =
  | "bold"
  | "italic"
  | "strike"
  | "code"
  | "codeblock"
  | "h1"
  | "h2"
  | "h3"
  | "quote"
  | "ul"
  | "ol"
  | "task"
  | "link"
  | "math"
  | "table"
  | "hr";

export interface MarkdownEditorHandle {
  scrollToLine: (lineNumber: number) => void;
  applyFormat: (action: FormatAction) => void;
  focus: () => void;
}

interface MarkdownEditorProps {
  docId: string;
  openDocIds: string[];
  docPath: string | null;
  value: string;
  mode: EditorMode;
  theme: ResolvedTheme;
  focusMode: boolean;
  typewriterMode: boolean;
  fontSize: number;
  fontFamily: FontFamilyPref;
  onChange: (value: string) => void;
  onScrollRatio?: (ratio: number) => void;
  onActiveLineChange?: (line: number) => void;
  onOpenWikiLink?: (target: string) => void;
  onNotify?: (message: string) => void;
}

const kernoHighlightStyle = HighlightStyle.define([
  { tag: tags.heading, color: "var(--fg-strong)", fontWeight: "650" },
  { tag: tags.strong, color: "var(--fg-strong)", fontWeight: "650" },
  { tag: tags.emphasis, fontStyle: "italic" },
  { tag: tags.strikethrough, textDecoration: "line-through", color: "var(--fg-muted)" },
  { tag: tags.link, color: "var(--accent)" },
  { tag: tags.url, color: "var(--fg-muted)" },
  { tag: tags.monospace, color: "var(--code-fg)" },
  { tag: tags.quote, color: "var(--fg-muted)" },
  { tag: tags.processingInstruction, color: "var(--fg-faint)" },
  { tag: tags.punctuation, color: "var(--fg-faint)" },
  { tag: tags.keyword, color: "var(--syn-keyword)" },
  { tag: tags.string, color: "var(--syn-string)" },
  { tag: tags.number, color: "var(--syn-number)" },
  { tag: tags.comment, color: "var(--fg-faint)", fontStyle: "italic" },
  { tag: tags.function(tags.variableName), color: "var(--syn-fn)" },
  { tag: tags.typeName, color: "var(--syn-type)" },
]);

function wrapSelection(view: EditorView, before: string, after: string, fallback: string) {
  const { from, to } = view.state.selection.main;
  const selected = view.state.doc.sliceString(from, to) || fallback;
  const insert = `${before}${selected}${after}`;
  view.dispatch({
    changes: { from, to, insert },
    selection: {
      anchor: from + before.length,
      head: from + before.length + selected.length,
    },
  });
  view.focus();
}

function prefixCurrentLine(view: EditorView, prefix: string) {
  const { from } = view.state.selection.main;
  const line = view.state.doc.lineAt(from);
  view.dispatch({
    changes: { from: line.from, to: line.from, insert: prefix },
    selection: { anchor: line.from + prefix.length },
  });
  view.focus();
}

function runFormat(view: EditorView, action: FormatAction) {
  switch (action) {
    case "bold":
      wrapSelection(view, "**", "**", "粗体文本");
      break;
    case "italic":
      wrapSelection(view, "*", "*", "斜体文本");
      break;
    case "strike":
      wrapSelection(view, "~~", "~~", "删除线");
      break;
    case "code":
      wrapSelection(view, "`", "`", "code");
      break;
    case "codeblock":
      wrapSelection(view, "\n```rust\n", "\n```\n", 'fn main() {\n    println!("Hello Kerno");\n}');
      break;
    case "h1":
      prefixCurrentLine(view, "# ");
      break;
    case "h2":
      prefixCurrentLine(view, "## ");
      break;
    case "h3":
      prefixCurrentLine(view, "### ");
      break;
    case "quote":
      prefixCurrentLine(view, "> ");
      break;
    case "ul":
      prefixCurrentLine(view, "- ");
      break;
    case "ol":
      prefixCurrentLine(view, "1. ");
      break;
    case "task":
      prefixCurrentLine(view, "- [ ] ");
      break;
    case "link":
      wrapSelection(view, "[", "](https://)", "链接文字");
      break;
    case "math":
      wrapSelection(view, "\n$$\n", "\n$$\n", "E = mc^2");
      break;
    case "table": {
      const snippet =
        "\n| 列 1 | 列 2 | 列 3 |\n| :--- | :---: | ---: |\n| 内容 | 内容 | 内容 |\n";
      const { from, to } = view.state.selection.main;
      view.dispatch({ changes: { from, to, insert: snippet } });
      view.focus();
      break;
    }
    case "hr": {
      const { from, to } = view.state.selection.main;
      view.dispatch({ changes: { from, to, insert: "\n---\n" } });
      view.focus();
      break;
    }
  }
}

export const MarkdownEditor = forwardRef<MarkdownEditorHandle, MarkdownEditorProps>(
  function MarkdownEditor(
    {
      docId,
      openDocIds,
      docPath,
      value,
      mode,
      theme,
      focusMode,
      typewriterMode,
      fontSize,
      fontFamily,
      onChange,
      onScrollRatio,
      onActiveLineChange,
      onOpenWikiLink,
      onNotify,
    },
    ref
  ) {
    const hostRef = useRef<HTMLDivElement | null>(null);
    const viewRef = useRef<EditorView | null>(null);
    const stateCacheRef = useRef<
      Map<string, { state: EditorState; scrollTop: number }>
    >(new Map());
    const activeDocIdRef = useRef<string>(docId);
    const modeCompartmentRef = useRef(new Compartment());
    const metaCompartmentRef = useRef(new Compartment());
    const onChangeRef = useRef(onChange);
    onChangeRef.current = onChange;
    const onScrollRatioRef = useRef(onScrollRatio);
    onScrollRatioRef.current = onScrollRatio;
    const onActiveLineRef = useRef(onActiveLineChange);
    onActiveLineRef.current = onActiveLineChange;
    const docPathRef = useRef(docPath);
    docPathRef.current = docPath;
    const onNotifyRef = useRef(onNotify);
    onNotifyRef.current = onNotify;
    const onOpenWikiLinkRef = useRef(onOpenWikiLink);
    onOpenWikiLinkRef.current = onOpenWikiLink;
    const typewriterRef = useRef(typewriterMode);
    typewriterRef.current = typewriterMode;

    const getModeExtensions = (m: EditorMode) => {
      // Split mode uses clean source on left + rendered preview on right
      if (m === "source" || m === "split") {
        return [lineNumbers(), highlightActiveLine()];
      }
      return [livePreviewExtension];
    };

    const createDocState = (initialText: string) => {
      const formatKeymap = keymap.of([
        { key: "Mod-b", run: (v) => (runFormat(v, "bold"), true) },
        { key: "Mod-i", run: (v) => (runFormat(v, "italic"), true) },
        { key: "Mod-e", run: (v) => (runFormat(v, "code"), true) },
        { key: "Mod-k", run: (v) => (runFormat(v, "link"), true) },
        { key: "Mod-1", run: (v) => (runFormat(v, "h1"), true) },
        { key: "Mod-2", run: (v) => (runFormat(v, "h2"), true) },
        { key: "Mod-3", run: (v) => (runFormat(v, "h3"), true) },
      ]);

      return EditorState.create({
        doc: initialText,
        extensions: [
          history(),
          drawSelection(),
          dropCursor(),
          bracketMatching(),
          EditorState.phrases.of({
            Find: "查找",
            Replace: "替换",
            next: "下一个",
            previous: "上一个",
            all: "全部",
            "match case": "区分大小写",
            "by word": "全词匹配",
            regexp: "正则",
            replace: "替换",
            "replace all": "全部替换",
            close: "关闭",
          }),
          search({ top: true }),
          EditorView.lineWrapping,
          placeholder("开始书写… 输入 # 标题、**粗体**、$公式$ 或 ```mermaid"),
          markdown({
            base: markdownLanguage,
            codeLanguages: languages,
          }),
          syntaxHighlighting(kernoHighlightStyle),
          formatKeymap,
          keymap.of([indentWithTab, ...defaultKeymap, ...historyKeymap, ...searchKeymap]),
          modeCompartmentRef.current.of(getModeExtensions(mode)),
          metaCompartmentRef.current.of([
            docPathFacet.of(docPath),
            focusModeFacet.of(focusMode),
            themeFacet.of(theme),
          ]),
          EditorView.domEventHandlers({
            mousedown(event) {
              if (!(event.ctrlKey || event.metaKey)) return false;
              const target = event.target as HTMLElement | null;
              const wikiEl = target?.closest<HTMLElement>("[data-wikilink]");
              if (wikiEl?.dataset.wikilink) {
                event.preventDefault();
                onOpenWikiLinkRef.current?.(wikiEl.dataset.wikilink);
                return true;
              }
              const linkEl = target?.closest<HTMLElement>("[data-url]");
              if (linkEl?.dataset.url) {
                event.preventDefault();
                openExternalUrl(linkEl.dataset.url).catch((err) =>
                  onNotifyRef.current?.(String(err))
                );
                return true;
              }
              return false;
            },
            paste(event, view) {
              const items = event.clipboardData?.items;
              if (!items) return false;
              for (const item of Array.from(items)) {
                if (item.type.startsWith("image/")) {
                  const file = item.getAsFile();
                  if (!file) continue;
                  event.preventDefault();
                  const ext = item.type.split("/")[1] || "png";
                  const reader = new FileReader();
                  reader.onload = async () => {
                    const result = String(reader.result || "");
                    const base64 = result.split(",")[1];
                    if (!base64) return;
                    try {
                      const relPath = await savePastedImage(
                        docPathRef.current,
                        base64,
                        ext
                      );
                      const { from, to } = view.state.selection.main;
                      view.dispatch({
                        changes: {
                          from,
                          to,
                          insert: `![image](${relPath})`,
                        },
                      });
                      onNotifyRef.current?.("图片已保存并插入");
                    } catch (err) {
                      onNotifyRef.current?.(String(err));
                    }
                  };
                  reader.readAsDataURL(file);
                  return true;
                }
              }
              return false;
            },
          }),
          EditorView.updateListener.of((update) => {
            if (update.docChanged) {
              onChangeRef.current(update.state.doc.toString());
            }
            if (update.selectionSet || update.docChanged) {
              const line = update.state.doc.lineAt(update.state.selection.main.head).number;
              onActiveLineRef.current?.(line);
            }
            if (
              typewriterRef.current &&
              (update.selectionSet || update.docChanged) &&
              update.view.hasFocus
            ) {
              const head = update.state.selection.main.head;
              requestAnimationFrame(() => {
                update.view.dispatch({
                  effects: EditorView.scrollIntoView(head, { y: "center" }),
                });
              });
            }
          }),
        ],
      });
    };

    // Mount ONE EditorView for the lifetime of the editor (no destroy/recreate on tab switch)
    useEffect(() => {
      if (!hostRef.current) return;
      const view = new EditorView({
        state: createDocState(value),
        parent: hostRef.current,
      });
      viewRef.current = view;
      activeDocIdRef.current = docId;

      const onScroll = () => {
        const scroller = view.scrollDOM;
        const maxScroll = scroller.scrollHeight - scroller.clientHeight;
        if (maxScroll > 0) {
          onScrollRatioRef.current?.(scroller.scrollTop / maxScroll);
        }
      };
      view.scrollDOM.addEventListener("scroll", onScroll, { passive: true });

      return () => {
        view.scrollDOM.removeEventListener("scroll", onScroll);
        view.destroy();
        viewRef.current = null;
      };
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, []);

    // Switch EditorState smoothly when docId changes, preserving per-tab Undo/Redo & scrollTop
    useEffect(() => {
      const view = viewRef.current;
      if (!view || activeDocIdRef.current === docId) return;

      // Save outgoing tab state & scroll position
      stateCacheRef.current.set(activeDocIdRef.current, {
        state: view.state,
        scrollTop: view.scrollDOM.scrollTop,
      });

      const cached = stateCacheRef.current.get(docId);
      if (cached && cached.state.doc.toString() === value) {
        view.setState(cached.state);
        view.dispatch({
          effects: [
            modeCompartmentRef.current.reconfigure(getModeExtensions(mode)),
            metaCompartmentRef.current.reconfigure([
              docPathFacet.of(docPath),
              focusModeFacet.of(focusMode),
              themeFacet.of(theme),
            ]),
          ],
        });
        requestAnimationFrame(() => {
          view.scrollDOM.scrollTop = cached.scrollTop;
        });
      } else {
        view.setState(createDocState(value));
        requestAnimationFrame(() => {
          view.scrollDOM.scrollTop = 0;
        });
      }
      activeDocIdRef.current = docId;
      // eslint-disable-next-line react-hooks/exhaustive-deps
    }, [docId]);

    // Prune closed tabs from EditorState cache to prevent memory leaks
    useEffect(() => {
      const openSet = new Set(openDocIds);
      for (const cachedId of Array.from(stateCacheRef.current.keys())) {
        if (!openSet.has(cachedId)) {
          stateCacheRef.current.delete(cachedId);
        }
      }
    }, [openDocIds]);

    // Sync external content changes (e.g., reload) without resetting cursor unnecessarily
    useEffect(() => {
      const view = viewRef.current;
      if (!view) return;
      const current = view.state.doc.toString();
      if (current !== value) {
        view.dispatch({
          changes: { from: 0, to: current.length, insert: value },
        });
      }
    }, [value]);

    // Reconfigure livePreview / source mode dynamically
    useEffect(() => {
      const view = viewRef.current;
      if (!view) return;
      view.dispatch({
        effects: modeCompartmentRef.current.reconfigure(getModeExtensions(mode)),
      });
    }, [mode]);

    // Sync docPath, focusMode, and theme facets dynamically (re-renders Mermaid & tables cleanly)
    useEffect(() => {
      const view = viewRef.current;
      if (!view) return;
      view.dispatch({
        effects: metaCompartmentRef.current.reconfigure([
          docPathFacet.of(docPath),
          focusModeFacet.of(focusMode),
          themeFacet.of(theme),
        ]),
      });
    }, [docPath, focusMode, theme]);

    useImperativeHandle(ref, () => ({
      scrollToLine(lineNumber: number) {
        const view = viewRef.current;
        if (!view) return;
        const clamped = Math.max(1, Math.min(lineNumber, view.state.doc.lines));
        const line = view.state.doc.line(clamped);
        view.dispatch({
          selection: { anchor: line.from },
          effects: EditorView.scrollIntoView(line.from, { y: "center" }),
        });
        view.focus();
      },
      applyFormat(action: FormatAction) {
        if (viewRef.current) {
          runFormat(viewRef.current, action);
        }
      },
      focus() {
        viewRef.current?.focus();
      },
    }));

    return (
      <div
        ref={hostRef}
        style={{ "--kerno-font-size": `${fontSize}px` } as React.CSSProperties}
        className={`kerno-editor-host font-${fontFamily} ${
          mode === "source" || mode === "split" ? "is-source" : "is-wysiwyg"
        } ${focusMode ? "is-focus-mode" : ""} ${
          typewriterMode ? "is-typewriter" : ""
        }`}
      />
    );
  }
);
