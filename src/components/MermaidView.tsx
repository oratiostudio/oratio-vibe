import { useEffect, useRef, useState } from "react";
import { Flash } from "@primer/react";
import { readPalette, renderMermaid, type Palette } from "../lib/mermaid";

/**
 * Renders Mermaid code and makes every node clickable and keyboard-focusable.
 * Mermaid stays in `strict` mode: the SVG nodes are `g.node` elements whose id ends in `flowchart-<id>-<n>`,
 * so one delegated listener maps a click back to our own node id.
 */
export function MermaidView({ build, themeTick, onNode, onEdgeLabel }: { build: (p: Palette) => string; themeTick: number; onNode: (nodeId: string) => void; onEdgeLabel?: (text: string) => void }) {
  const [svg, setSvg] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);
  const [code, setCode] = useState("");
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    let live = true;
    const p = readPalette();
    const src = build(p);
    setCode(src);
    renderMermaid(src, p)
      .then((s) => { if (live) { setSvg(s); setErr(null); } })
      .catch((e) => { if (live) setErr(String(e?.message ?? e)); });
    return () => { live = false; };
  }, [build, themeTick]);

  const nodeIdOf = (el: Element | null): string | null => {
    const g = el?.closest("g.node");
    const m = g?.id.match(/flowchart-(.+)-\d+$/);
    return m ? m[1] : null;
  };

  useEffect(() => {
    box.current?.querySelectorAll("g.node").forEach((g) => {
      g.setAttribute("tabindex", "0");
      g.setAttribute("role", "button");
      g.setAttribute("aria-label", g.textContent?.trim() ?? "node");
    });
    if (onEdgeLabel) {
      box.current?.querySelectorAll("g.edgeLabel").forEach((g) => {
        if (!g.textContent?.trim()) return;
        g.setAttribute("tabindex", "0");
        g.setAttribute("role", "button");
        g.setAttribute("aria-label", `Link ${g.textContent.trim()}`);
      });
    }
  }, [svg, onEdgeLabel]);

  if (err) return <div><Flash variant="danger">Could not draw the diagram: {err}</Flash><pre className="cmds">{code}</pre></div>;
  if (!svg) return <div className="empty">Drawing…</div>;
  return (
    <div
      ref={box}
      className="diagram"
      onClick={(e) => {
        const t = e.target as Element;
        const id = nodeIdOf(t);
        if (id) { onNode(id); return; }
        const edge = onEdgeLabel ? t.closest("g.edgeLabel") : null;
        if (edge?.textContent) onEdgeLabel?.(edge.textContent);
      }}
      onKeyDown={(e) => {
        if (e.key === "Enter" || e.key === " ") {
          const t = e.target as Element;
          const id = nodeIdOf(t);
          if (id) { e.preventDefault(); onNode(id); return; }
          const edge = onEdgeLabel ? t.closest("g.edgeLabel") : null;
          if (edge?.textContent) { e.preventDefault(); onEdgeLabel?.(edge.textContent); }
        }
      }}
      dangerouslySetInnerHTML={{ __html: svg }}
    />
  );
}
