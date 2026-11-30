/**
 * Sift's icons and brand art, regenerated from the one geometry in app/src/lib/brand.ts (the
 * window draws the same paths), ZER0's way (its scripts/gen-icons.ts):
 *
 *   bun scripts/gen-icons.ts
 *
 * 1. app/src-tauri/icons/: the app tile as an SVG handed to `tauri icon`, the bundler's own tool,
 *    which writes every size and the ICO container itself. Sift is Windows-only for now, so the
 *    files nothing reads (mobile, macOS, Store logos) are removed again.
 * 2. docs/brand/: the mark and the README banner (dark and light), an SVG that plays the same
 *    PDF -> sieve -> Markdown motion as the Convert page (CSS only; it stays still for readers
 *    who ask for reduced motion).
 *
 * No image library: `tauri icon` rasterises, everything else is SVG text.
 */
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { BOWL, BOWL_AREA, BRAND, NET, RIM, STROKE, markSvg } from "../app/src/lib/brand";

const ROOT = join(import.meta.dir, "..");
const APP = join(ROOT, "app");
const ICONS = join(APP, "src-tauri", "icons");
const DOCS = join(ROOT, "docs", "brand");
/** What tauri.conf.json's bundle.icon lists, plus the 1024 master `tauri icon` names icon.png. */
const KEEP = new Set(["32x32.png", "64x64.png", "128x128.png", "128x128@2x.png", "icon.png", "icon.ico", "icon.icns"]);

// ---- 1. app icons ------------------------------------------------------------------------------
const staging = mkdtempSync(join(tmpdir(), "sift-icon-"));
try {
  const src = join(staging, "sift.svg");
  writeFileSync(src, markSvg({ tile: true, size: 1024 }));
  const r = spawnSync("bun", ["x", "tauri", "icon", src, "-o", ICONS], { cwd: APP, stdio: "inherit", shell: process.platform === "win32" });
  if (r.status !== 0) {
    console.error("tauri icon failed");
    process.exit(r.status ?? 1);
  }
} finally {
  rmSync(staging, { recursive: true, force: true });
}
for (const f of readdirSync(ICONS)) if (!KEEP.has(f)) rmSync(join(ICONS, f), { recursive: true, force: true });
console.log(`app/src-tauri/icons: ${[...KEEP].join(", ")}`);

// ---- 2. brand art --------------------------------------------------------------------------------
type Theme = {
  bg: string;
  bg2: string;
  edge: string;
  ink: string;
  muted: string;
  accent: string;
  fill: string;
  fillInk: string;
  sunken: string;
  line: string;
  badgeBg: string;
  badgeEdge: string;
  grid: string;
  glow: number;
};
const THEMES: Record<"dark" | "light", Theme> = {
  dark: {
    bg: "#0b0d10",
    bg2: "#101318",
    edge: "#ece7de24",
    ink: "#f2ede4",
    muted: "#9599a2",
    accent: BRAND.accent,
    fill: BRAND.accent,
    fillInk: "#1b1305",
    sunken: "#090b0e",
    line: "#ece7de30",
    badgeBg: "#151921",
    badgeEdge: "#f5a52448",
    grid: "#ece7de",
    glow: 0.14,
  },
  light: {
    bg: "#f5f3ef",
    bg2: "#edeae3",
    edge: "#16171a22",
    ink: "#16171a",
    muted: "#5f636b",
    accent: BRAND.accentInk,
    fill: BRAND.accent,
    fillInk: "#1b1305",
    sunken: "#eae7e0",
    line: "#16171a2c",
    badgeBg: "#ffffff",
    badgeEdge: "#b45f0640",
    grid: "#16171a",
    glow: 0.1,
  },
};
const FONT = `'Segoe UI Variable Display','Segoe UI',-apple-system,BlinkMacSystemFont,'Helvetica Neue',Arial,sans-serif`;
const MONO = `'Cascadia Mono',Consolas,'SF Mono',Menlo,monospace`;
const r1 = (n: number) => Math.round(n * 10) / 10;

/** The banner: embellished architectural frame, lockup + copy on the left, live PDF -> sieve -> MD flow on the right. */
function banner(t: Theme): string {
  const W = 1280;
  const H = 400;
  // Right-side animation column centered cleanly at CX = 1096 so left typography has generous room
  const CX = 1096;
  const RIM_Y = 172;
  const RX = 68;
  const RY = 50;
  const bowl = `M${CX - RX} ${RIM_Y}A${RX} ${RY} 0 0 0 ${CX + RX} ${RIM_Y}`;
  const net: string[] = [];
  for (let k = -11; k <= 11; k++) {
    const c = CX - (RIM_Y + 24) + k * 11;
    const d = CX + (RIM_Y + 24) + k * 11;
    net.push(`M${c + 144} 144L${c + 240} 240M${d - 144} 144L${d - 240} 240`);
  }
  const bowlY = (x: number) => RIM_Y + RY * Math.sqrt(Math.max(0, 1 - ((x - CX) / RX) ** 2));
  const chars = "#|-*a1e`>t[]_sx#n|o";
  const glyphs: string[] = [];
  [-38, -23, -8, 8, 23, 38].forEach((dx, c) => {
    for (let k = 0; k < 3; k++) {
      const x = CX + dx;
      const y = r1(bowlY(x) + 6);
      const delay = (-(k * 0.6 + c * 0.27)).toFixed(2);
      glyphs.push(`<text class="g" x="${x}" y="${y}" style="--f:${r1(302 - y)}px;--s:${r1(((302 - y) * (k + 0.5)) / 3)}px;animation-delay:${delay}s">${chars[(c * 3 + k * 5) % chars.length]}</text>`);
    }
  });
  // Symmetrical PDF feed bars centered around CX = 1096, falling straight vertically into the sieve
  const feeds = [
    [-26, 16, 0],
    [-4, 22, -0.5],
    [16, 14, -1],
    [-16, 12, -0.75],
    [6, 18, -0.25],
  ]
    .map(([dx, w, d]) => `<rect class="feed" x="${r1(CX + dx - w / 2)}" y="114" width="${w}" height="3" style="animation-delay:${d}s"/>`)
    .join("");
  const mdX = CX - 35; // 1061 (width 70 -> centered on 1096)
  const pdfX = CX - 31; // 1065 (width 62 -> centered on 1096)
  const mdLines = [44, 30, 40, 26, 36]
    .map((w, i) => `<rect class="ln" x="${mdX + 12}" y="${318 + i * 11}" width="${w}" height="${i === 0 ? 4 : 3}" fill="${i === 0 ? t.accent : t.muted}" style="animation-delay:${(i * 0.5).toFixed(1)}s"/>`)
    .join("");
  const markScale = 4.9;
  const aria = "Sift: PDFs to Markdown MD for Free on your own Computer. Linux, MacOS &amp; Windows. Every value checked against the PDF. Every image kept and described. All local.";
  return `<svg xmlns="http://www.w3.org/2000/svg" width="${W}" height="${H}" viewBox="0 0 ${W} ${H}" role="img" aria-label="${aria}">
<style>
.sv{transform-box:fill-box;transform-origin:50% 35%;animation:shake .42s ease-in-out infinite alternate}
@keyframes shake{from{transform:translateX(-2.4px) rotate(-1.1deg)}to{transform:translateX(2.4px) rotate(1.1deg)}}
.g{fill:${t.accent};font:600 15px ${MONO};text-anchor:middle;opacity:0;animation:fall 1.8s linear infinite}
@keyframes fall{0%{transform:translateY(0);opacity:0}12%{opacity:.95}80%{opacity:.85}100%{transform:translateY(var(--f));opacity:0}}
.feed{fill:${t.muted};opacity:0;animation:feed 1.5s ease-in infinite}
@keyframes feed{0%{transform:translateY(-6px);opacity:0}25%{opacity:.72}100%{transform:translateY(44px);opacity:0}}
.ln{transform-box:fill-box;transform-origin:left;animation:type 2.5s ease-out infinite}
@keyframes type{0%{transform:scaleX(0)}40%,100%{transform:scaleX(1)}}
.aura{animation:pulse 3.2s ease-in-out infinite alternate}
@keyframes pulse{from{opacity:.72}to{opacity:1}}
@media (prefers-reduced-motion:reduce){.sv,.g,.feed,.ln,.aura{animation:none}.feed{opacity:0}.g{opacity:.8;transform:translateY(var(--s))}}
</style>
<defs>
<linearGradient id="bg" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="${t.bg}"/><stop offset="100%" stop-color="${t.bg2}"/></linearGradient>
<radialGradient id="glowR" cx="50%" cy="50%" r="50%"><stop offset="0%" stop-color="${BRAND.accent}" stop-opacity="${t.glow}"/><stop offset="62%" stop-color="${BRAND.accent}" stop-opacity="${r1(t.glow * 0.25)}"/><stop offset="100%" stop-color="${BRAND.accent}" stop-opacity="0"/></radialGradient>
<radialGradient id="glowL" cx="50%" cy="50%" r="50%"><stop offset="0%" stop-color="${BRAND.accent}" stop-opacity="${r1(t.glow * 0.45)}"/><stop offset="100%" stop-color="${BRAND.accent}" stop-opacity="0"/></radialGradient>
<linearGradient id="div" x1="0" y1="0" x2="0" y2="1"><stop offset="0%" stop-color="${t.ink}" stop-opacity="0"/><stop offset="22%" stop-color="${t.ink}" stop-opacity=".14"/><stop offset="78%" stop-color="${t.ink}" stop-opacity=".14"/><stop offset="100%" stop-color="${t.ink}" stop-opacity="0"/></linearGradient>
<linearGradient id="topBar" x1="0" y1="0" x2="1" y2="0"><stop offset="0%" stop-color="${BRAND.accent}" stop-opacity=".95"/><stop offset="45%" stop-color="${BRAND.accent}" stop-opacity=".28"/><stop offset="100%" stop-color="${BRAND.accent}" stop-opacity="0"/></linearGradient>
<pattern id="dots" width="24" height="24" patternUnits="userSpaceOnUse"><circle cx="1.5" cy="1.5" r="1" fill="${t.grid}" opacity=".055"/></pattern>
<clipPath id="m"><path d="${BOWL_AREA}"/></clipPath>
<clipPath id="b"><path d="${bowl}Z"/></clipPath>
</defs>
<rect x=".5" y=".5" width="${W - 1}" height="${H - 1}" fill="url(#bg)" stroke="${t.edge}"/>
<rect x="1" y="1" width="${W - 2}" height="${H - 2}" fill="url(#dots)"/>
<rect x="0" y="0" width="${W}" height="2.5" fill="url(#topBar)"/>
<ellipse class="aura" cx="${CX}" cy="202" rx="195" ry="170" fill="url(#glowR)"/>
<ellipse cx="148" cy="146" rx="145" ry="115" fill="url(#glowL)"/>
<path d="M14 28V14H28M${W - 28} 14H${W - 14}V28M14 ${H - 28}V${H - 14}H28M${W - 28} ${H - 14}H${W - 14}V${H - 28}" fill="none" stroke="${t.accent}" stroke-width="1.4" opacity=".55"/>
<line x1="948" y1="30" x2="948" y2="${H - 30}" stroke="url(#div)" stroke-width="1"/>
<g transform="translate(70 68) scale(${markScale})">
<g clip-path="url(#m)"><path d="${NET}" fill="none" stroke="${t.ink}" stroke-width="${STROKE.net}" stroke-opacity=".84"/></g>
<path d="${RIM}${BOWL}" fill="none" stroke="${t.ink}" stroke-width="${STROKE.frame}" stroke-linecap="round" stroke-linejoin="round"/>
</g>
<text x="258" y="164" fill="${t.ink}" style="font:700 108px ${FONT};letter-spacing:-2.5px">Sift</text>
<rect x="262" y="180" width="52" height="3" fill="${t.accent}"/>
<text x="262" y="226" fill="${t.ink}" style="font:600 26px ${FONT};letter-spacing:-0.2px">PDFs to Markdown <tspan fill="${t.accent}" style="font:700 24px ${MONO}">MD</tspan> for Free on your own Computer.</text>
<g transform="translate(262 246)">
<rect x="0" y="0" width="248" height="34" fill="${t.badgeBg}" stroke="${t.badgeEdge}" stroke-width="1"/>
<rect x="0" y="0" width="3.5" height="34" fill="${t.accent}"/>
<text x="125" y="22.5" fill="${t.ink}" text-anchor="middle" style="font:600 16px ${MONO};letter-spacing:.35px">Linux, MacOS &amp; Windows</text>
</g>
<text x="262" y="324" fill="${t.muted}" style="font:400 18px ${FONT}">Every value checked against the PDF. Every image kept and described. All local.</text>
<g>
<path d="M${pdfX} 30h48l14 14v62h-62z" fill="${t.sunken}" stroke="${t.line}" stroke-width="1.5"/>
<path d="M${pdfX + 48} 30v14h14" fill="none" stroke="${t.line}" stroke-width="1.5"/>
<path d="M${pdfX + 10} 56h34M${pdfX + 10} 66h42M${pdfX + 10} 76h38M${pdfX + 10} 86h26" stroke="${t.muted}" stroke-width="3" opacity=".55"/>
<rect x="${pdfX - 6}" y="88" width="30" height="14" fill="#e5484d"/><text x="${pdfX + 9}" y="99" fill="#fff" style="font:700 10px ${FONT};text-anchor:middle">PDF</text>
</g>
${feeds}
<g class="sv">
<path d="${bowl}Z" fill="${t.accent}" opacity=".07"/>
<g clip-path="url(#b)"><path d="${net.join("")}" fill="none" stroke="${t.ink}" stroke-width="1.35" opacity=".38"/></g>
<path d="M${CX - RX - 14} ${RIM_Y}H${CX + RX + 14}${bowl}" fill="none" stroke="${t.ink}" stroke-width="4.5" stroke-linecap="round" stroke-linejoin="round"/>
</g>
${glyphs.join("")}
<g>
<path d="M${mdX} 300h56l14 14v74h-70z" fill="${t.sunken}" stroke="${t.line}" stroke-width="1.5"/>
<path d="M${mdX + 56} 300v14h14" fill="none" stroke="${t.line}" stroke-width="1.5"/>
<line x1="${mdX}" y1="300.75" x2="${mdX + 56}" y2="300.75" stroke="${t.accent}" stroke-width="1.5" opacity=".7"/>
${mdLines}
<rect x="${mdX - 6}" y="370" width="28" height="14" fill="${t.fill}"/><text x="${mdX + 8}" y="381" fill="${t.fillInk}" style="font:700 10px ${FONT};text-anchor:middle">MD</text>
</g>
</svg>
`;
}

mkdirSync(DOCS, { recursive: true });
writeFileSync(join(DOCS, "sift-icon.svg"), markSvg({ tile: true, size: 256, id: "sift-icon" }));
writeFileSync(join(DOCS, "sift-mark-dark.svg"), markSvg({ ink: THEMES.dark.ink, size: 128, id: "sift-mark" }));
writeFileSync(join(DOCS, "sift-mark-light.svg"), markSvg({ ink: THEMES.light.ink, size: 128, id: "sift-mark" }));
writeFileSync(join(DOCS, "banner-dark.svg"), banner(THEMES.dark));
writeFileSync(join(DOCS, "banner-light.svg"), banner(THEMES.light));
console.log("docs/brand: sift-icon.svg, sift-mark-dark.svg, sift-mark-light.svg, banner-dark.svg, banner-light.svg");
