import mermaid from "mermaid";
import { cssVar, isDarkNow } from "./theme";

export interface Palette {
  bg: string; fg: string; muted: string; border: string; surface: string;
  accent: string; success: string; danger: string; attention: string; done: string;
  accentBg: string; successBg: string; dangerBg: string; attentionBg: string; neutralBg: string;
  dark: boolean;
}

/** Read the live Primer tokens so diagrams follow the active theme. */
export function readPalette(): Palette {
  return {
    bg: cssVar("--bgColor-default", "#ffffff"),
    fg: cssVar("--fgColor-default", "#1f2328"),
    muted: cssVar("--fgColor-muted", "#59636e"),
    border: cssVar("--borderColor-default", "#d1d9e0"),
    surface: cssVar("--bgColor-muted", "#f6f8fa"),
    accent: cssVar("--fgColor-accent", "#0969da"),
    success: cssVar("--fgColor-success", "#1a7f37"),
    danger: cssVar("--fgColor-danger", "#d1242f"),
    attention: cssVar("--fgColor-attention", "#9a6700"),
    done: cssVar("--fgColor-done", "#8250df"),
    accentBg: cssVar("--bgColor-accent-muted", "#ddf4ff"),
    successBg: cssVar("--bgColor-success-muted", "#dafbe1"),
    dangerBg: cssVar("--bgColor-danger-muted", "#ffebe9"),
    attentionBg: cssVar("--bgColor-attention-muted", "#fff8c5"),
    neutralBg: cssVar("--bgColor-neutral-muted", "#eaeef2"),
    dark: isDarkNow(),
  };
}

/** Text safe inside a quoted Mermaid label, hard-wrapped on word boundaries. */
export function label(s: string, max = 34, lines = 3): string {
  const clean = s.replace(/["<>`\[\]{}|]/g, "'").replace(/#/g, "#35;").replace(/\s+/g, " ").trim();
  const words = clean.split(" ");
  const out: string[] = [];
  let cur = "";
  for (const w of words) {
    if ((cur + " " + w).trim().length > max && cur) { out.push(cur); cur = w; } else cur = (cur + " " + w).trim();
  }
  if (cur) out.push(cur);
  if (out.length > lines) {
    const kept = out.slice(0, lines);
    kept[lines - 1] = Array.from(kept[lines - 1]).slice(0, max - 1).join("") + "…";
    return kept.join("<br/>");
  }
  return out.map((l) => (Array.from(l).length > max ? Array.from(l).slice(0, max - 1).join("") + "…" : l)).join("<br/>");
}

let seq = 0;

/** `securityLevel: "strict"` stays on: clicks are handled by the caller from the rendered SVG, not by Mermaid. */
export async function renderMermaid(code: string, p: Palette): Promise<string> {
  mermaid.initialize({
    startOnLoad: false,
    securityLevel: "strict",
    theme: "base",
    fontFamily: cssVar("--fontStack-system", "system-ui"),
    themeVariables: {
      darkMode: p.dark, background: p.bg, primaryColor: p.surface, primaryTextColor: p.fg,
      primaryBorderColor: p.border, lineColor: p.muted, textColor: p.fg, mainBkg: p.surface,
      nodeBorder: p.border, clusterBkg: p.bg, clusterBorder: p.border, edgeLabelBackground: p.bg,
    },
    flowchart: { curve: "basis", nodeSpacing: 22, rankSpacing: 70 },
  });
  const { svg } = await mermaid.render(`mmd-${++seq}`, code);
  return svg;
}

/**
 * Our node id from a rendered `g.node`. Mermaid 13 puts it in `data-id`; older releases ended the element id with
 * `flowchart-<id>-<n>`. Both are read so a diagram still maps a click back to its node after an upgrade.
 */
export function nodeIdOf(g: { id: string; getAttribute(name: string): string | null } | null | undefined): string | null {
  if (!g) return null;
  const data = g.getAttribute("data-id");
  if (data) return data;
  const m = g.id.match(/flowchart-(.+)-\d+$/);
  return m ? m[1] : null;
}
