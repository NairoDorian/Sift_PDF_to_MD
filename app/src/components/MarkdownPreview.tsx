import type { JSX } from "@solidjs/web";
import { createEffect, createSignal, For, Show } from "solid-js";
import type { PreviewImage } from "../lib/api";
import { Icon } from "./Icon";

/* Zero-dependency, XSS-safe Markdown preview with a Raw .md / Rendered switcher.
   Never uses innerHTML on converted PDF or model text: headings, paragraphs, inline formatting,
   lists, GFM pipe tables, Sift HTML merged-cell tables, and paired `![alt](images/...)` +
   `> **Image description:**` cards are parsed into structured SolidJS nodes.

   When a newly finished conversion loads, the viewer starts on `Raw .md` so the user sees the
   clean Markdown source first, then automatically switches to `Rendered` after 3.5 seconds unless
   the user clicks either tab manually. */

type InlineNode =
  | { kind: "text"; text: string }
  | { kind: "bold"; text: string }
  | { kind: "italic"; text: string }
  | { kind: "code"; text: string }
  | { kind: "sup"; text: string }
  | { kind: "sub"; text: string };

type TableCell = { text: string; header: boolean; colSpan: number; rowSpan: number };
type TableRow = { cells: TableCell[]; inHead: boolean };

type BlockNode =
  | { kind: "heading"; level: number; text: string }
  | { kind: "paragraph"; text: string }
  | { kind: "list"; ordered: boolean; items: string[] }
  | { kind: "table"; rows: TableRow[] }
  | { kind: "quote"; lines: string[] }
  | { kind: "figure"; alt: string; src: string; caption?: string; description?: string[] }
  | { kind: "hr" };

const ENTITIES: Record<string, string> = {
  "&lt;": "<",
  "&gt;": ">",
  "&amp;": "&",
  "&quot;": "\"",
  "&#39;": "'",
  "&nbsp;": " ",
  "&times;": "×",
  "&plusmn;": "±",
  "&deg;": "°",
  "&le;": "≤",
  "&ge;": "≥",
  "&mu;": "μ",
  "&Omega;": "Ω",
};

function decodeEntities(s: string): string {
  return s.replace(/&(?:lt|gt|amp|quot|#39|nbsp|times|plusmn|deg|le|ge|mu|Omega);/g, (m) => ENTITIES[m] ?? m);
}

function unescapeMd(s: string): string {
  return s.replace(/\\([\\`*_{}[\]()#+\-.!|])/g, "$1");
}

function parseInline(raw: string): InlineNode[] {
  const s = decodeEntities(raw).replace(/<br\s*\/?>/gi, " ");
  const out: InlineNode[] = [];
  const re = /(\*\*((?:[^*\\]|\\.)+)\*\*|<b>([^<]+)<\/b>|`([^`]+)`|<sup>([^<]+)<\/sup>|<sub>([^<]+)<\/sub>|\*((?:[^*\\\n]|\\.)+)\*)/gi;
  let last = 0;
  let m: RegExpExecArray | null;
  while ((m = re.exec(s)) !== null) {
    if (m.index > last) out.push({ kind: "text", text: unescapeMd(s.slice(last, m.index)) });
    if (m[2] !== undefined) out.push({ kind: "bold", text: unescapeMd(m[2]) });
    else if (m[3] !== undefined) out.push({ kind: "bold", text: unescapeMd(m[3]) });
    else if (m[4] !== undefined) out.push({ kind: "code", text: m[4] });
    else if (m[5] !== undefined) out.push({ kind: "sup", text: unescapeMd(m[5]) });
    else if (m[6] !== undefined) out.push({ kind: "sub", text: unescapeMd(m[6]) });
    else if (m[7] !== undefined) out.push({ kind: "italic", text: unescapeMd(m[7]) });
    last = re.lastIndex;
  }
  if (last < s.length) out.push({ kind: "text", text: unescapeMd(s.slice(last)) });
  return out;
}

function InlineText(props: { text: string }): JSX.Element {
  return (
    <For each={parseInline(props.text)}>
      {(n) => {
        switch (n.kind) {
          case "bold":
            return <strong>{n.text}</strong>;
          case "italic":
            return <em>{n.text}</em>;
          case "code":
            return <code>{n.text}</code>;
          case "sup":
            return <sup>{n.text}</sup>;
          case "sub":
            return <sub>{n.text}</sub>;
          default:
            return <>{n.text}</>;
        }
      }}
    </For>
  );
}

function splitPipeRow(line: string): string[] {
  const trimmed = line.trim().replace(/^\|/, "").replace(/\|$/, "");
  return trimmed.split("|").map((c) => c.trim());
}

function isPipeSep(line: string): boolean {
  const trimmed = line.trim();
  return /^\|?[\s:]*-{3,}[\s:]*(\|[\s:]*-{3,}[\s:]*)+\|?$/.test(trimmed);
}

function parseHtmlTable(html: string): TableRow[] {
  const rows: TableRow[] = [];
  const headMatch = html.match(/<thead[^>]*>([\s\S]*?)<\/thead>/i);
  const headRegion = headMatch ? headMatch[1] : "";
  const trRe = /<tr[^>]*>([\s\S]*?)<\/tr>/gi;
  const cellRe = /<(th|td)([^>]*)>([\s\S]*?)<\/\1>/gi;
  let tr: RegExpExecArray | null;
  while ((tr = trRe.exec(html)) !== null) {
    const inner = tr[1];
    const inHead = headRegion.length > 0 && headRegion.includes(tr[0]);
    const cells: TableCell[] = [];
    let c: RegExpExecArray | null;
    while ((c = cellRe.exec(inner)) !== null) {
      const tag = c[1].toLowerCase();
      const attrs = c[2];
      const cs = Number(attrs.match(/colspan\s*=\s*"?(\d+)"?/i)?.[1] ?? "1") || 1;
      const rs = Number(attrs.match(/rowspan\s*=\s*"?(\d+)"?/i)?.[1] ?? "1") || 1;
      // Strip residual HTML tags except <sup>/<sub> which parseInline renders safely.
      const text = c[3]
        .replace(/<br\s*\/?>/gi, " ")
        .replace(/<(?!\/?(?:sup|sub)\b)[^>]+>/gi, "")
        .replace(/\s+/g, " ")
        .trim();
      cells.push({ text, header: tag === "th" || inHead, colSpan: Math.min(cs, 24), rowSpan: Math.min(rs, 64) });
    }
    if (cells.length > 0) rows.push({ cells, inHead: inHead || cells.every((x) => x.header) });
  }
  return rows;
}

function parseMarkdown(text: string): BlockNode[] {
  const lines = text.replace(/\r\n/g, "\n").split("\n");
  const blocks: BlockNode[] = [];
  let i = 0;

  while (i < lines.length && blocks.length < 140) {
    const line = lines[i];
    const trimmed = line.trim();
    if (!trimmed) {
      i++;
      continue;
    }

    // Horizontal rule
    if (/^([-*_]){3,}$/.test(trimmed)) {
      blocks.push({ kind: "hr" });
      i++;
      continue;
    }

    // Heading (# .. ######)
    const hm = trimmed.match(/^(#{1,6})\s+(.+)$/);
    if (hm) {
      blocks.push({ kind: "heading", level: hm[1].length, text: hm[2].trim() });
      i++;
      continue;
    }

    // Sift HTML <table> block (used for merged cells)
    if (trimmed.toLowerCase().startsWith("<table")) {
      const buf = [line];
      i++;
      while (i < lines.length && !buf[buf.length - 1].toLowerCase().includes("</table>")) {
        buf.push(lines[i]);
        i++;
      }
      const rows = parseHtmlTable(buf.join("\n"));
      if (rows.length > 0) blocks.push({ kind: "table", rows });
      continue;
    }

    // GFM pipe table
    if (trimmed.includes("|") && i + 1 < lines.length && isPipeSep(lines[i + 1])) {
      const header = splitPipeRow(trimmed);
      const rows: TableRow[] = [{ cells: header.map((t) => ({ text: t, header: true, colSpan: 1, rowSpan: 1 })), inHead: true }];
      i += 2;
      while (i < lines.length && lines[i].trim().includes("|") && !lines[i].trim().startsWith(">")) {
        const vals = splitPipeRow(lines[i]);
        rows.push({ cells: vals.map((t) => ({ text: t, header: false, colSpan: 1, rowSpan: 1 })), inHead: false });
        i++;
      }
      blocks.push({ kind: "table", rows });
      continue;
    }

    // Image `![alt](src)` — pair automatically with immediately following `> Image description:` quote
    const im = trimmed.match(/^!\[([^\]]*)\]\(([^)]+)\)$/);
    if (im) {
      const alt = im[1].trim();
      const src = im[2].trim();
      i++;
      let j = i;
      while (j < lines.length && !lines[j].trim()) j++;
      let description: string[] | undefined;
      if (j < lines.length && lines[j].trim().startsWith(">")) {
        description = [];
        while (j < lines.length && lines[j].trim().startsWith(">")) {
          description.push(lines[j].trim().replace(/^>\s?/, ""));
          j++;
        }
        i = j;
      }
      // Optional bold figure caption line immediately after the description (e.g. `**Figure 1 ...**`)
      let k = i;
      while (k < lines.length && !lines[k].trim()) k++;
      let caption: string | undefined;
      if (k < lines.length) {
        const capMatch = lines[k].trim().match(/^\*\*(Figure\b[^*]+)\*\*$/i);
        if (capMatch) {
          caption = capMatch[1].trim();
          i = k + 1;
        }
      }
      blocks.push({ kind: "figure", alt, src, caption, description });
      continue;
    }

    // Blockquote
    if (trimmed.startsWith(">")) {
      const q: string[] = [];
      while (i < lines.length && lines[i].trim().startsWith(">")) {
        q.push(lines[i].trim().replace(/^>\s?/, ""));
        i++;
      }
      blocks.push({ kind: "quote", lines: q });
      continue;
    }

    // Unordered list
    if (/^[-*+]\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^[-*+]\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^[-*+]\s+/, ""));
        i++;
      }
      blocks.push({ kind: "list", ordered: false, items });
      continue;
    }

    // Ordered list
    if (/^\d+[.)]\s+/.test(trimmed)) {
      const items: string[] = [];
      while (i < lines.length && /^\d+[.)]\s+/.test(lines[i].trim())) {
        items.push(lines[i].trim().replace(/^\d+[.)]\s+/, ""));
        i++;
      }
      blocks.push({ kind: "list", ordered: true, items });
      continue;
    }

    // Paragraph (coalesce contiguous plain lines)
    const para: string[] = [trimmed];
    i++;
    while (
      i < lines.length &&
      lines[i].trim() !== "" &&
      !/^#{1,6}\s/.test(lines[i].trim()) &&
      !lines[i].trim().startsWith(">") &&
      !lines[i].trim().startsWith("<table") &&
      !lines[i].trim().startsWith("![") &&
      !/^[-*+]\s+/.test(lines[i].trim()) &&
      !/^\d+[.)]\s+/.test(lines[i].trim()) &&
      !(lines[i].trim().includes("|") && i + 1 < lines.length && isPipeSep(lines[i + 1]))
    ) {
      para.push(lines[i].trim());
      i++;
    }
    blocks.push({ kind: "paragraph", text: para.join(" ") });
  }

  return blocks;
}

function RenderedDoc(props: { text: string; images: PreviewImage[] }): JSX.Element {
  const imageMap = () => {
    const m = new Map<string, string>();
    for (const img of props.images) m.set(img.path, img.data_url);
    return m;
  };
  const blocks = () => parseMarkdown(props.text);

  return (
    <div class="md-sheet md-rendered">
      <For each={blocks()}>
        {(b) => {
          switch (b.kind) {
            case "heading":
              return (
                <div class={["mdr-h", `h${Math.min(b.level, 5)}`]}>
                  <InlineText text={b.text} />
                </div>
              );
            case "paragraph":
              return (
                <p class="mdr-p">
                  <InlineText text={b.text} />
                </p>
              );
            case "hr":
              return <hr class="mdr-hr" />;
            case "list":
              return (
                <Show
                  when={b.ordered}
                  fallback={
                    <ul class="mdr-list">
                      <For each={b.items}>{(it) => <li><InlineText text={it} /></li>}</For>
                    </ul>
                  }
                >
                  <ol class="mdr-list">
                    <For each={b.items}>{(it) => <li><InlineText text={it} /></li>}</For>
                  </ol>
                </Show>
              );
            case "table": {
              const headRows = () => b.rows.filter((r) => r.inHead);
              const bodyRows = () => b.rows.filter((r) => !r.inHead);
              return (
                <div class="mdr-table-wrap">
                  <table class="mdr-table">
                    <Show when={headRows().length > 0}>
                      <thead>
                        <For each={headRows()}>
                          {(r) => (
                            <tr>
                              <For each={r.cells}>
                                {(c) => (
                                  <th colspan={c.colSpan > 1 ? c.colSpan : undefined} rowspan={c.rowSpan > 1 ? c.rowSpan : undefined}>
                                    <InlineText text={c.text} />
                                  </th>
                                )}
                              </For>
                            </tr>
                          )}
                        </For>
                      </thead>
                    </Show>
                    <tbody>
                      <For each={bodyRows()}>
                        {(r) => (
                          <tr>
                            <For each={r.cells}>
                              {(c) =>
                                c.header ? (
                                  <th colspan={c.colSpan > 1 ? c.colSpan : undefined} rowspan={c.rowSpan > 1 ? c.rowSpan : undefined}>
                                    <InlineText text={c.text} />
                                  </th>
                                ) : (
                                  <td colspan={c.colSpan > 1 ? c.colSpan : undefined} rowspan={c.rowSpan > 1 ? c.rowSpan : undefined}>
                                    <InlineText text={c.text} />
                                  </td>
                                )
                              }
                            </For>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              );
            }
            case "figure": {
              const dataUrl = () => imageMap().get(b.src);
              const descLines = () => (b.description ?? []).filter((l) => l.trim().length > 0);
              return (
                <div class={["mdr-figure", { "with-desc": descLines().length > 0 }]}>
                  <div class="mdr-fig-media">
                    <Show
                      when={dataUrl()}
                      fallback={
                        <div class="mdr-fig-missing">
                          <span class="mono small muted">{b.src}</span>
                        </div>
                      }
                    >
                      {(url) => <img src={url()} alt={b.alt || b.src} />}
                    </Show>
                    <div class="mdr-fig-cap">{b.caption || b.alt || b.src}</div>
                  </div>
                  <Show when={descLines().length > 0}>
                    <div class="mdr-fig-desc">
                      <For each={descLines().slice(0, 14)}>
                        {(line) => (
                          <div class="mdr-desc-line">
                            <InlineText text={line} />
                          </div>
                        )}
                      </For>
                      <Show when={descLines().length > 14}>
                        <div class="small muted">… ({descLines().length - 14} more lines in full Markdown)</div>
                      </Show>
                    </div>
                  </Show>
                </div>
              );
            }
            case "quote":
              return (
                <blockquote class="mdr-quote">
                  <For each={b.lines.filter((l) => l.trim().length > 0)}>
                    {(l) => (
                      <div>
                        <InlineText text={l} />
                      </div>
                    )}
                  </For>
                </blockquote>
              );
          }
        }}
      </For>
    </div>
  );
}

export function MarkdownPreview(props: { text: string; images: PreviewImage[]; previewKey: string }): JSX.Element {
  const [mode, setMode] = createSignal<"raw" | "rendered">("raw");
  const [autoPending, setAutoPending] = createSignal(false);
  let autoTimer: ReturnType<typeof setTimeout> | undefined;

  const cancelAuto = () => {
    if (autoTimer !== undefined) {
      clearTimeout(autoTimer);
      autoTimer = undefined;
    }
    setAutoPending(false);
  };

  // Whenever a newly converted file's preview arrives, start on `Raw .md` so the Markdown syntax
  // is shown first, then smoothly switch to `Rendered` 3.5 seconds later unless clicked manually.
  createEffect(
    () => props.previewKey,
    (key) => {
      cancelAuto();
      if (!key) return;
      setMode("raw");
      setAutoPending(true);
      autoTimer = setTimeout(() => {
        autoTimer = undefined;
        setMode("rendered");
        setAutoPending(false);
      }, 3500);
      return cancelAuto;
    },
  );

  const choose = (next: "raw" | "rendered") => {
    cancelAuto();
    setMode(next);
  };

  const rawLines = () => props.text.split("\n").slice(0, 90);

  return (
    <div class="md-preview-wrap">
      <div class="md-preview-bar">
        <span class="md-preview-title">Preview</span>
        <Show when={autoPending() && mode() === "raw"}>
          <span class="md-auto-hint">Switching to rendered view…</span>
        </Show>
        <span class="spacer" />
        <div class="seg" role="group" aria-label="Markdown preview mode">
          <button type="button" aria-pressed={mode() === "raw" ? "true" : "false"} onClick={() => choose("raw")}>
            <Icon name="code" size={12} /> Raw .md
          </button>
          <button type="button" aria-pressed={mode() === "rendered" ? "true" : "false"} onClick={() => choose("rendered")}>
            <Icon name="eye" size={12} /> Rendered
          </button>
        </div>
      </div>

      <Show
        when={mode() === "rendered"}
        fallback={
          <div class="md-sheet md-raw">
            <For each={rawLines()}>
              {(l) => <div class={/^#{1,6}\s/.test(l) ? "h" : l.startsWith(">") ? "q" : undefined}>{l || " "}</div>}
            </For>
          </div>
        }
      >
        <RenderedDoc text={props.text} images={props.images} />
      </Show>
    </div>
  );
}
