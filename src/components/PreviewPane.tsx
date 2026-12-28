import { useEffect, useRef, useState } from "react";
import katex from "katex";
import { openExternalUrl, renderMarkdownHtml, resolveImageSrc } from "../lib/tauri";
import type { ResolvedTheme } from "../types";

interface PreviewPaneProps {
  content: string;
  docPath: string | null;
  theme: ResolvedTheme;
  scrollRatio?: number;
}

export function PreviewPane({
  content,
  docPath,
  theme,
  scrollRatio,
}: PreviewPaneProps) {
  const [html, setHtml] = useState("");
  const paneRef = useRef<HTMLDivElement | null>(null);
  const containerRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (scrollRatio === undefined || !paneRef.current) return;
    const el = paneRef.current;
    const maxScroll = el.scrollHeight - el.clientHeight;
    if (maxScroll > 0) {
      el.scrollTop = scrollRatio * maxScroll;
    }
  }, [scrollRatio]);

  useEffect(() => {
    let active = true;
    const timer = window.setTimeout(() => {
      renderMarkdownHtml(content).then((rendered) => {
        if (active) setHtml(rendered);
      });
    }, 90);
    return () => {
      active = false;
      window.clearTimeout(timer);
    };
  }, [content]);

  // Enhance rendered HTML: resolve local images, external links, Mermaid, and KaTeX
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;

    // 1. Rewrite local relative image paths to Tauri asset URLs
    const imgs = el.querySelectorAll<HTMLImageElement>("img[src]");
    for (const img of Array.from(imgs)) {
      const raw = img.getAttribute("src") || "";
      if (raw) {
        img.src = resolveImageSrc(raw, docPath);
      }
    }

    // 2. Render Mermaid fenced code blocks (with cancellation guard for rapid edits)
    let cancelled = false;
    const mermaidBlocks = el.querySelectorAll<HTMLElement>("pre > code.language-mermaid");
    if (mermaidBlocks.length > 0) {
      import("mermaid").then(async ({ default: mermaid }) => {
        if (cancelled) return;
        mermaid.initialize({
          startOnLoad: false,
          theme: theme === "dark" ? "dark" : "neutral",
          securityLevel: "strict",
        });
        for (const codeEl of Array.from(mermaidBlocks)) {
          if (cancelled) return;
          const pre = codeEl.parentElement;
          if (!pre || !pre.isConnected) continue;
          const src = codeEl.textContent || "";
          const id = `kerno-prev-mmd-${Math.random().toString(36).slice(2, 9)}`;
          try {
            const { svg } = await mermaid.render(id, src);
            if (cancelled || !pre.isConnected) return;
            const wrapper = document.createElement("div");
            wrapper.className = "kerno-cm-mermaid";
            wrapper.innerHTML = svg;
            pre.replaceWith(wrapper);
          } catch {
            // Keep source block if invalid
          }
        }
      });
    }

    // 3. Render $$...$$ and $...$ math inside text nodes
    const walker = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    const textNodes: Text[] = [];
    let current = walker.nextNode();
    while (current) {
      const parentTag = current.parentElement?.tagName;
      if (parentTag !== "CODE" && parentTag !== "PRE" && current.nodeValue?.includes("$")) {
        textNodes.push(current as Text);
      }
      current = walker.nextNode();
    }

    for (const node of textNodes) {
      const text = node.nodeValue || "";
      const re = /(\$\$[\s\S]+?\$\$|(?<!\$)\$(?!\$)[^$\n]+?(?<!\$)\$(?!\$))/g;
      if (!re.test(text)) continue;
      re.lastIndex = 0;

      const frag = document.createDocumentFragment();
      let lastIndex = 0;
      let match: RegExpExecArray | null;
      while ((match = re.exec(text)) !== null) {
        if (match.index > lastIndex) {
          frag.appendChild(document.createTextNode(text.slice(lastIndex, match.index)));
        }
        const raw = match[0];
        const isBlock = raw.startsWith("$$");
        const formula = isBlock ? raw.slice(2, -2).trim() : raw.slice(1, -1).trim();
        const span = document.createElement(isBlock ? "div" : "span");
        span.className = isBlock ? "kerno-cm-math-block" : "kerno-cm-math-inline";
        try {
          katex.render(formula, span, { displayMode: isBlock, throwOnError: false });
        } catch {
          span.textContent = raw;
        }
        frag.appendChild(span);
        lastIndex = re.lastIndex;
      }
      if (lastIndex < text.length) {
        frag.appendChild(document.createTextNode(text.slice(lastIndex)));
      }
      node.replaceWith(frag);
    }

    return () => {
      cancelled = true;
    };
  }, [html, docPath, theme]);

  return (
    <div
      ref={paneRef}
      className="kerno-preview-pane"
      onClick={(e) => {
        const anchor = (e.target as HTMLElement | null)?.closest("a");
        if (anchor?.getAttribute("href")) {
          e.preventDefault();
          openExternalUrl(anchor.getAttribute("href")!).catch(() => {});
        }
      }}
    >
      <article
        ref={containerRef}
        className="kerno-preview-content"
        dangerouslySetInnerHTML={{ __html: html }}
      />
    </div>
  );
}
