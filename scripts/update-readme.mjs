#!/usr/bin/env node
/**
 * README marker injector and strict Humanizer linter for AegisDroid.
 * Implements blader/humanizer v5.0.2 + ORIGINAL_REQUEST.md:158 rules.
 *
 * Usage:
 *   node scripts/update-readme.mjs                 # Inject metrics & media markers into README.md
 *   node scripts/update-readme.mjs --check         # Verify README markers are fresh & lint all docs/templates
 *   node scripts/update-readme.mjs --stdin-commit  # Lint a commit message from stdin
 *   node scripts/update-readme.mjs --release-notes <path>  # Lint release notes + 7 disclosures
 */

import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const __filename = fileURLToPath(import.meta.url);
const __dirname = path.dirname(__filename);
const REPO_ROOT = path.resolve(__dirname, "..");

const METRICS_START = "<!-- aegis:metrics:start -->";
const METRICS_END = "<!-- aegis:metrics:end -->";
const MEDIA_START = "<!-- aegis:media:start -->";
const MEDIA_END = "<!-- aegis:media:end -->";

const BANNED_ERROR_WORDS = [
  { name: "delve", re: /\bdelv(?:e|es|ed|ing)\b/gi },
  { name: "tapestry", re: /\btapestr(?:y|ies)\b/gi },
  { name: "testament", re: /\btestament(?:s)?\b/gi },
  { name: "landscape", re: /\blandscape(?:s)?\b/gi, allowLandscapeOrientation: true },
  { name: "paradigm", re: /\bparadigm(?:s)?\b/gi },
  { name: "foster", re: /\bfoster(?:s|ed|ing)?\b/gi },
  { name: "spearhead", re: /\bspearhead(?:s|ed|ing)?\b/gi },
  { name: "underscore", re: /\bunderscor(?:e|es|ed|ing)\b/gi },
  { name: "showcase", re: /\bshowcas(?:e|es|ed|ing)\b/gi },
  { name: "pivotal", re: /\bpivotal\b/gi },
  { name: "crucial", re: /\bcrucial\b/gi },
  { name: "intricate", re: /\bintricate(?:ly)?\b/gi },
  { name: "multifaceted", re: /\bmultifaceted\b/gi },
  { name: "bolster", re: /\bbolster(?:s|ed|ing)?\b/gi },
  { name: "harness", re: /\bharness(?:es|ed|ing)?\b/gi },
  { name: "leverage", re: /\bleverag(?:e|es|ed|ing)\b/gi },
  { name: "navigate", re: /\bnavigat(?:e|es|ed|ing)\b/gi },
  { name: "realm", re: /\brealm(?:s)?\b/gi },
  { name: "beacon", re: /\bbeacon(?:s)?\b/gi },
  { name: "catalyst", re: /\bcatalyst(?:s)?\b/gi },
  { name: "game-changing", re: /\bgame-?chang(?:er|ing)\b/gi },
  { name: "revolutionary", re: /\brevolutionar(?:y|ily)\b/gi },
  { name: "seamless", re: /\bseamless(?:ly)?\b/gi },
  { name: "elevate", re: /\belevat(?:e|es|ed|ing)\b/gi },
  // SKILL.md §16 sales words
  { name: "breathtaking", re: /\bbreathtaking\b/gi },
  { name: "nestled in the heart of", re: /\bnestled\s+in\s+the\s+heart\s+of\b/gi },
  { name: "groundbreaking", re: /\bgroundbreaking\b/gi },
  { name: "must-visit", re: /\bmust-visit\b/gi },
  { name: "unmatched", re: /\bunmatched\b/gi },
  { name: "cutting-edge", re: /\bcutting-edge\b/gi },
  { name: "world-class", re: /\bworld-class\b/gi },
  { name: "best-in-class", re: /\bbest-in-class\b/gi },
  { name: "next-level", re: /\bnext-level\b/gi },
];

const BANNED_WARN_WORDS = [
  { name: "additionally", re: /\badditionally\b/gi },
  { name: "enduring", re: /\benduring\b/gi },
  { name: "meaningful", re: /\bmeaningful\b/gi },
  { name: "quietly", re: /\bquietly\b/gi },
  { name: "robust", re: /\brobust\b/gi },
];

const ERROR_PATTERNS = [
  { rule: "§1-not-just-but", re: /\bnot\s+(?:just|only|merely)\s+[^.!?\n]{1,80},?\s*(?:but|it(?:'s|\s+is))\b/gi },
  { rule: "§1-less-more", re: /\bless\s+[a-z][a-z\s]{1,30},\s+more\s+[a-z]/gi },
  { rule: "§1-rather-than-simply", re: /\brather\s+than\s+simply\b/gi },
  { rule: "§1-no-x-no-y", re: /\bno\s+\w+\.\s+no\s+\w+\./gi },
  { rule: "§2-real-win", re: /\bthat(?:'s|\s+is)\s+the\s+real\s+win\b/gi },
  { rule: "§2-sink-in", re: /\blet\s+that\s+sink\s+in\b/gi },
  { rule: "§2-matters-because", re: /\bthis\s+matters\s+because\b/gi },
  { rule: "§2-dramatic-closer", re: /(?:^|[.!?]\s+)(?:Overall|Ultimately)[,.]\s/gm },
  { rule: "§3-deep-saying", re: /\b(?:at\s+its\s+core|what\s+really\s+matters|the\s+deeper\s+issue|the\s+currency\s+of|the\s+architecture\s+of)\b/gi },
  { rule: "§4-thrilled", re: /\b(?:i(?:'m|\s+am)|we(?:'re|\s+are))\s+thrilled\s+to\s+(?:announce|unveil|share)\b/gi },
  { rule: "§4-dive-in", re: /\blet(?:'s|\s+us)\s+dive\s+(?:in|into)\b/gi },
  { rule: "§4-heres-thing", re: /\bhere(?:'s|\s+is)\s+(?:the\s+thing|what\s+you\s+need\s+to\s+know)\b/gi },
  { rule: "§4-honestly", re: /(?:^|[.!?]\s+)Honestly\?/gm },
  { rule: "§4-part-nobody", re: /\bthe\s+part\s+(?:nobody\s+tells\s+you|worth\s+sharing)\b/gi },
  { rule: "§9-stacked-qualifier", re: /\b(?:could\s+potentially|might\s+arguably|may\s+possibly|potentially\s+might|arguably\s+could|might\s+potentially)\b/gi },
  { rule: "§13-inflated-sig", re: /\b(?:changes\s+how\s+\w+\s+think|marks\s+a\s+new\s+era|sweeping\s+transformation|poised\s+to)\b/gi },
  { rule: "§15-shallow-ing", re: /,\s*(?:highlighting|underscoring|reflecting|symbolizing|showcasing)\b/gi },
  { rule: "§17-borrowed-auth", re: /\b(?:industry\s+experts|experts)\s+say\b/gi },
  { rule: "§18-verb-swap", re: /\b(?:serves\s+as|stands\s+as|boasts)\b/gi },
  { rule: "§20-emoji-heading", re: /^#{1,6}\s+.*[\p{Extended_Pictographic}]/gmu },
  { rule: "§21-curly-quote", re: /[\u2018\u2019\u201C\u201D]/g },
  { rule: "§22-chatbot-residue", re: /\b(?:great\s+question|you(?:'re|\s+are)\s+absolutely\s+right|i\s+hope\s+this\s+helps|want\s+me\s+to\s+go\s+deeper|let\s+me\s+know\s+if\s+you(?:'d|\s+would)\s+like|certainly!|sure\s+thing!)\b/gi },
  { rule: "§23-cutoff-disclaimer", re: /\b(?:as\s+of\s+my\s+knowledge\s+cutoff|as\s+an\s+ai|training\s+cutoff|not\s+publicly\s+available,\s+suggesting)\b/gi },
];

const WARN_PATTERNS = [
  { rule: "§5-arguing-no-one", re: /\b(?:i(?:'m|\s+am)\s+not\s+saying|don(?:'t|\s+do\s+not)\s+get\s+me\s+wrong|some\s+might\s+say|a\s+tempting\s+approach\s+would\s+be)\b/gi },
  { rule: "§14-vague-link", re: /\b(?:associated\s+with|connected\s+to|linked\s+to)\b/gi },
  { rule: "§18-features-a", re: /\bfeatures\s+(?:a|an|built-in)\b/gi },
  { rule: "§25-meta-narration", re: /\b(?:the\s+table\s+below\s+compares|the\s+following\s+table|compiled\s+from|was\s+added\s+to\s+replace)\b/gi },
  { rule: "§26-preamble", re: /\bas\s+you\s+know,/gi },
];

const ABSTRACT_TRIAD_WORDS = new Set([
  "speed", "scale", "simplicity", "power", "precision", "clarity", "craft",
  "innovation", "collaboration", "connection", "community", "flexibility",
  "reliability", "performance", "efficiency", "productivity", "elegance", "agility",
]);

const KNOWN_LIMITATION_CHECKS = [
  {
    name: "unsigned-smartscreen",
    label: "Unsigned binaries & Windows SmartScreen notice",
    groups: [/smartscreen/i, /unsigned|code-?sign|not\s+signed/i, /sha256sums|provenance|checksum/i],
  },
  {
    name: "whpx-requirement",
    label: "Windows Hypervisor Platform (WHPX) requirement",
    groups: [/whpx|windows\s+hypervisor\s+platform/i, /windows\s+10|windows\s+11/i, /dx12|directx\s+12|vulkan/i],
  },
  {
    name: "arm-translation",
    label: "ARM64-to-x86_64 translation compatibility",
    groups: [/arm64|arm\b/i, /libhoudini|libndk_translation|proprietary/i, /opt-in|sha-?256/i],
  },
  {
    name: "pending-whpx-benchmarks",
    label: "Pending live-WHPX hardware verification",
    groups: [/pending_windows_whpx_hardware|pending.{0,24}whpx/i, /bluestacks|fabricat|unmeasured|null/i],
  },
  {
    name: "pre-release-status",
    label: "Pre-release v0.1.0-alpha.1 status",
    groups: [/v0\.1\.0-alpha\.1/i, /pre-?release/i],
  },
  {
    name: "external-downloads",
    label: "External first-run downloads",
    groups: [/aosp|cuttlefish/i, /bliss/i, /llama-server|whisper\.cpp/i, /sha-?256|sha-?1/i],
  },
  {
    name: "offline-voice-caveat",
    label: "Offline/voice Web Speech caveat",
    groups: [/telemetry|offline/i, /web\s+speech/i, /whisper\.cpp/i],
  },
];

function blankPreserveNewlines(str) {
  return str.replace(/[^\n]/g, " ");
}

function maskRange(buf, start, end) {
  for (let i = start; i < end; i++) {
    if (buf[i] !== "\n") buf[i] = " ";
  }
}

function maskProtectedSpans(rawText, isYaml = false) {
  const chars = Array.from(rawText);
  const applyRe = (re, transform = null) => {
    re.lastIndex = 0;
    let m;
    while ((m = re.exec(rawText)) !== null) {
      if (m[0].length === 0) break;
      if (transform) transform(m);
      else maskRange(chars, m.index, m.index + m[0].length);
    }
  };

  if (isYaml) {
    // Blank YAML comments and structural key lines except human-readable prose values.
    const lines = rawText.split("\n");
    let offset = 0;
    for (const line of lines) {
      const trimmed = line.trimStart();
      if (trimmed.startsWith("#")) {
        maskRange(chars, offset, offset + line.length);
      } else {
        const kv = line.match(/^(\s*-?\s*(?:label|description|placeholder|value|title|name|about):\s*)(.*)$/);
        if (kv) {
          maskRange(chars, offset, offset + kv[1].length);
          // Also blank quoted outer markers only isn't necessary; URLs/flags masked below.
        } else {
          // Keep plain block scalar prose lines indented under description/value/body, mask structural keys.
          if (/^\s*(?:id|type|validations|required|multiple|attributes|options|labels|assignees|blank_issues_enabled|contact_links|url|body):\s*/.test(line)) {
            maskRange(chars, offset, offset + line.length);
          } else if (/^\s*-\s+["']?[^:]+["']?\s*$/.test(line) && !trimmed.includes(" ")) {
            maskRange(chars, offset, offset + line.length);
          }
        }
      }
      offset += line.length + 1;
    }
    const afterYaml = chars.join("");
    // Mask inline code and URLs inside YAML prose.
    const yamlOut = Array.from(afterYaml);
    for (const re of [/`[^`\n]+`/g, /https?:\/\/[^\s)>"']+/g, /(?<=\s|^)--[a-z][a-z0-9-]*/g, /\d+[–-]\d+/g]) {
      re.lastIndex = 0;
      let m;
      while ((m = re.exec(afterYaml)) !== null) {
        maskRange(yamlOut, m.index, m.index + m[0].length);
      }
    }
    return yamlOut.join("");
  }

  // 1. YAML frontmatter
  applyRe(/^---\n[\s\S]*?\n---(?:\n|$)/);
  // 2. Fenced code blocks
  applyRe(/^(`{3,}|~{3,})[^\n]*\n[\s\S]*?^\1[ \t]*$/gm);
  // 3. HTML comments
  applyRe(/<!--[\s\S]*?-->/g);
  // 4. Inline code spans
  applyRe(/`[^`\n]+`/g);
  // 5. Markdown link/image destinations & bare URLs
  applyRe(/(?<=\]\()[^)\s]+(?=\))/g);
  applyRe(/https?:\/\/[^\s)>]+/g);
  // 6. Blockquote lines
  applyRe(/^>.*$/gm);
  // 7. Markdown table separator rows
  applyRe(/^\|[\s:|-]+\|$/gm);
  // 8. CLI flags & numeric/date ranges
  applyRe(/(?<=\s|^)--[a-z][a-z0-9-]*/g);
  applyRe(/\bpp\.\s*\d+[–-]\d+/g);
  applyRe(/\d+[–-]\d+/g);

  return chars.join("");
}

function indexToLineCol(text, idx) {
  let line = 1;
  let lastNl = -1;
  for (let i = 0; i < idx; i++) {
    if (text[i] === "\n") {
      line++;
      lastNl = i;
    }
  }
  return { line, col: idx - lastNl };
}

function excerptAround(text, idx, len) {
  const start = Math.max(0, idx - 18);
  const end = Math.min(text.length, idx + len + 18);
  return text.slice(start, end).replace(/\s+/g, " ").trim();
}

function lintText(rawText, filePath, opts = {}) {
  const isYaml = filePath.endsWith(".yml") || filePath.endsWith(".yaml");
  const isCommit = Boolean(opts.isCommit);
  const masked = maskProtectedSpans(rawText, isYaml);
  const findings = [];

  const push = (severity, rule, idx, len, msg) => {
    const { line, col } = indexToLineCol(rawText, idx);
    findings.push({
      file: filePath,
      line,
      col,
      severity,
      rule,
      message: msg,
      excerpt: excerptAround(rawText, idx, len),
    });
  };

  // Banned ERROR words
  for (const w of BANNED_ERROR_WORDS) {
    w.re.lastIndex = 0;
    let m;
    while ((m = w.re.exec(masked)) !== null) {
      if (w.allowLandscapeOrientation) {
        const ctx = masked.slice(Math.max(0, m.index - 20), Math.min(masked.length, m.index + m[0].length + 24));
        if (/\blandscape\s+(?:mode|orientation|aspect|video|16:9)\b/i.test(ctx) || /\b(?:mode|orientation|aspect|video|16:9)\s+landscape\b/i.test(ctx)) {
          continue;
        }
      }
      push("ERROR", `§12-banned-word:${w.name}`, m.index, m[0].length, `Banned word "${m[0]}"`);
    }
  }

  // Banned WARN words
  const warnWordHits = [];
  for (const w of BANNED_WARN_WORDS) {
    w.re.lastIndex = 0;
    let m;
    while ((m = w.re.exec(masked)) !== null) {
      warnWordHits.push({ name: w.name, index: m.index, len: m[0].length, text: m[0] });
    }
  }
  if (warnWordHits.length >= 2) {
    for (const h of warnWordHits) {
      push("WARN", `§12-warn-word:${h.name}`, h.index, h.len, `Overused word "${h.text}" (${warnWordHits.length} hits in file)`);
    }
  }

  // ERROR_PATTERNS
  for (const p of ERROR_PATTERNS) {
    p.re.lastIndex = 0;
    let m;
    while ((m = p.re.exec(masked)) !== null) {
      push("ERROR", p.rule, m.index, m[0].length, `Disallowed phrasing: "${m[0].trim()}"`);
    }
  }

  // WARN_PATTERNS
  for (const p of WARN_PATTERNS) {
    p.re.lastIndex = 0;
    let m;
    while ((m = p.re.exec(masked)) !== null) {
      push("WARN", p.rule, m.index, m[0].length, `Review phrasing: "${m[0].trim()}"`);
    }
  }

  // §8 Em-dash & spaced -- density checks
  const wordTokens = masked.match(/[A-Za-z0-9]+(?:'[A-Za-z]+)?/g) || [];
  const dashCap = Math.max(1, Math.floor(wordTokens.length / 300));
  const dashMatches = [];
  const dashRe = /\u2014|\s--\s/g;
  let dm;
  while ((dm = dashRe.exec(masked)) !== null) {
    dashMatches.push({ index: dm.index, len: dm[0].length, text: dm[0] });
  }
  if (dashMatches.length > dashCap) {
    push(
      "ERROR",
      "§8-em-dash-density",
      dashMatches[dashCap].index,
      dashMatches[dashCap].len,
      `Found ${dashMatches.length} em-dashes/spaced double-hyphens (max ${dashCap} for ${wordTokens.length} words)`,
    );
  }
  // Check >= 2 em-dashes in one paragraph
  const paras = masked.split(/\n{2,}/);
  let pOffset = 0;
  for (const para of paras) {
    const pDashes = (para.match(/\u2014|\s--\s/g) || []).length;
    if (pDashes >= 2) {
      const first = para.search(/\u2014|\s--\s/);
      push("ERROR", "§8-em-dash-paragraph", pOffset + Math.max(0, first), 1, `${pDashes} dashes in a single paragraph`);
    }
    pOffset += para.length + 2;
  }
  // Headings & commit subject: zero em-dashes
  const lines = masked.split("\n");
  let lOffset = 0;
  lines.forEach((ln, idx) => {
    const isHeading = !isYaml && /^#{1,6}\s/.test(ln);
    const isSubject = isCommit && idx === 0;
    if ((isHeading || isSubject) && /\u2014|\s--\s/.test(ln)) {
      const pos = ln.search(/\u2014|\s--\s/);
      push("ERROR", "§8-em-dash-heading", lOffset + pos, 1, isSubject ? "Em-dash forbidden in commit subject" : "Em-dash forbidden in heading");
    }
    lOffset += ln.length + 1;
  });

  // §6 Abstract triad padding
  const triadRe = /\b([a-z]+),\s+([a-z]+),?\s+and\s+([a-z]+)\b/gi;
  const abstractTriads = [];
  let tm;
  while ((tm = triadRe.exec(masked)) !== null) {
    const trio = [tm[1], tm[2], tm[3]].map((w) => w.toLowerCase());
    if (trio.filter((w) => ABSTRACT_TRIAD_WORDS.has(w)).length >= 2) {
      abstractTriads.push({ index: tm.index, len: tm[0].length, text: tm[0] });
    }
  }
  if (abstractTriads.length >= 2) {
    for (const t of abstractTriads) {
      push("ERROR", "§6-abstract-triad", t.index, t.len, `Repeated abstract triad "${t.text}"`);
    }
  } else if (abstractTriads.length === 1) {
    push("WARN", "§6-abstract-triad", abstractTriads[0].index, abstractTriads[0].len, `Abstract triad "${abstractTriads[0].text}"`);
  }

  // §7 Repeated sentence openings (prose paragraphs)
  if (!isYaml) {
    let paraPos = 0;
    for (const para of paras) {
      if (/^\s*(?:[#|*-]|\d+\.)/.test(para)) {
        paraPos += para.length + 2;
        continue;
      }
      const sentences = para.split(/(?<=[.!?])\s+/).map((s) => s.trim()).filter((s) => s.length > 0);
      let streak = 1;
      let prevOpener = "";
      for (const s of sentences) {
        const openerMatch = s.match(/^([A-Za-z]+)/);
        const opener = openerMatch ? openerMatch[1].toLowerCase() : "";
        if (opener && opener === prevOpener) {
          streak++;
          if (streak === 3) {
            push("WARN", "§7-repeated-opener", paraPos, Math.min(24, s.length), `3 consecutive sentences start with "${opener}"`);
          }
        } else {
          streak = 1;
          prevOpener = opener;
        }
      }
      paraPos += para.length + 2;
    }
  }

  // §19 Bold-label bullet clusters where label repeats first noun
  if (!isYaml) {
    let streak = 0;
    let curOff = 0;
    for (const ln of lines) {
      const m = ln.match(/^\s*[-*]\s+\*\*([^*]{1,32}):\*\*\s+([A-Za-z]+)/);
      if (m) {
        const labelFirst = m[1].trim().split(/\s+/)[0].toLowerCase();
        if (labelFirst === m[2].toLowerCase()) streak++;
        else streak = 0;
        if (streak === 4) {
          push("WARN", "§19-bold-label-bullet", curOff, ln.length, "4+ bold-label bullets repeating their own label");
        }
      } else if (ln.trim() !== "") {
        streak = 0;
      }
      curOff += ln.length + 1;
    }
  }

  // §20 Title-case heading warning (>3 non-acronym capitalized words) & §24 first-sentence echo
  if (!isYaml) {
    let curOff = 0;
    let h1Title = "";
    for (let i = 0; i < lines.length; i++) {
      const ln = lines[i];
      const hm = ln.match(/^(#{1,6})\s+(.+)$/);
      if (hm) {
        const headingText = hm[2].trim();
        if (hm[1] === "#") h1Title = headingText.toLowerCase();
        else if (h1Title && headingText.toLowerCase() === h1Title) {
          push("WARN", "§20-repeated-title", curOff, ln.length, "Subheading repeats H1 title");
        }
        const words = headingText.replace(/[^A-Za-z0-9\s/-]/g, "").split(/\s+/).filter(Boolean);
        const titleCaps = words.filter((w, wi) => wi > 0 && /^[A-Z][a-z]+$/.test(w) && !["Windows", "Linux", "Android", "Rust", "GitHub", "Ollama", "Studio", "Jan", "Bliss", "Cuttlefish", "Google", "Apache", "Chrome", "WebGPU", "Sakuga", "Kites", "Motion", "Liquid", "Glass", "AegisDroid", "SmartScreen"].includes(w));
        if (titleCaps.length > 3) {
          push("WARN", "§20-title-case-heading", curOff, ln.length, `Prefer sentence case in heading ("${headingText}")`);
        }
        // Check §24 first-sentence echo
        for (let j = i + 1; j < Math.min(lines.length, i + 4); j++) {
          const next = lines[j].trim();
          if (!next) continue;
          const firstSent = next.split(/[.!?]/)[0].trim();
          const sentWords = firstSent.split(/\s+/).filter(Boolean);
          if (sentWords.length <= 5 && /\b(matters|is\s+critical|is\s+important|is\s+essential)\b/i.test(firstSent)) {
            push("WARN", "§24-heading-echo", curOff, ln.length, `Short echo sentence after heading: "${firstSent}"`);
          }
          break;
        }
      }
      curOff += ln.length + 1;
    }
  }

  return findings;
}

function checkKnownLimitations(rawText, filePath, requireHeading = true) {
  const findings = [];
  let section = rawText;
  if (requireHeading) {
    const match = rawText.match(/^##\s+Known limitations\s*$([\s\S]*?)(?=^##\s+|(?![\s\S]))/mi);
    if (!match) {
      findings.push({
        file: filePath,
        line: 1,
        col: 1,
        severity: "ERROR",
        rule: "known-limitations-missing-section",
        message: 'Missing required "## Known limitations" heading',
        excerpt: "",
      });
      return findings;
    }
    section = match[1];
  }

  for (const req of KNOWN_LIMITATION_CHECKS) {
    const missing = req.groups.some((re) => !re.test(section));
    if (missing) {
      findings.push({
        file: filePath,
        line: 1,
        col: 1,
        severity: "ERROR",
        rule: `known-limitations:${req.name}`,
        message: `Missing disclosure: ${req.label}`,
        excerpt: "",
      });
    }
  }
  return findings;
}

function fmtCell(metric) {
  if (!metric || metric.value === null || metric.value === undefined) {
    return "Pending";
  }
  return metric.unit ? `${metric.value} ${metric.unit}` : `${metric.value}`;
}

function buildMetricsBlock(bench) {
  const ui = bench.measuredHostUiMetrics || {};
  const whpx = bench.whpxHypervisorMetrics || {};
  const lines = [
    METRICS_START,
    `Snapshot generated: \`${bench.generatedAt}\` | Overall status: \`${bench.status}\``,
    "",
    "| Metric | Value | Target | Status |",
    "| --- | --- | --- | --- |",
    `| Chrome UI scenarios passed | ${fmtCell(ui.chromeUiScenariosPassed)} | 13/13 | \`${ui.chromeUiScenariosPassed?.status ?? "pending"}\` |`,
    `| Chrome UI JS heap used | ${fmtCell(ui.chromeUiHeapUsedMb)} | < 120 MB | \`${ui.chromeUiHeapUsedMb?.status ?? "pending"}\` |`,
    `| Metallic send mousemove rerenders | ${fmtCell(ui.metallicBtnMousemoveRerenders)} | 0 renders | \`${ui.metallicBtnMousemoveRerenders?.status ?? "pending"}\` |`,
    `| Liquid Glass budget cap (guard verified) | ${fmtCell(ui.liquidGlassPassP95Ms)} | <= 1.5 ms | \`${ui.liquidGlassPassP95Ms?.status ?? "pending"}\` |`,
    `| Sidebar drag frame p95 (SwiftShader CPU) | ${fmtCell(ui.sidebarDragFrameP95Ms)} | <= 16.67 ms (GPU) | \`${ui.sidebarDragFrameP95Ms?.status ?? "pending"}\` |`,
    `| Rust unit tests passed (M1 baseline) | ${fmtCell(ui.rustUnitTestsPassed)} | all green | \`${ui.rustUnitTestsPassed?.status ?? "pending"}\` |`,
    `| Parity replay cases passed (M1 baseline) | ${fmtCell(ui.parityCasesPassed)} | all green | \`${ui.parityCasesPassed?.status ?? "pending"}\` |`,
    `| Cold boot (5x median) | ${fmtCell(whpx.coldBootMedian5xMs)} | < 6000 ms | \`${whpx.coldBootMedian5xMs?.status ?? "pending_windows_whpx_hardware"}\` |`,
    `| Warm snapshot resume (5x median) | ${fmtCell(whpx.warmSnapshotResumeMedian5xMs)} | < 1500 ms | \`${whpx.warmSnapshotResumeMedian5xMs?.status ?? "pending_windows_whpx_hardware"}\` |`,
    `| Idle balloon reclaimed RAM | ${fmtCell(whpx.idleBalloonReclaimedMb)} | >= 50% idle reclaim | \`${whpx.idleBalloonReclaimedMb?.status ?? "pending_windows_whpx_hardware"}\` |`,
    `| 30 min soak memory growth | ${fmtCell(whpx.soakMemoryGrowthMb)} | < 50 MB | \`${whpx.soakMemoryGrowthMb?.status ?? "pending_windows_whpx_hardware"}\` |`,
    `| Multi-instance boot check | ${fmtCell(whpx.multiInstanceBootOk)} | pass | \`${whpx.multiInstanceBootOk?.status ?? "pending_windows_whpx_hardware"}\` |`,
    `| Orphan processes after exit | ${fmtCell(whpx.orphanProcessesAfterExit)} | 0 count | \`${whpx.orphanProcessesAfterExit?.status ?? "pending_windows_whpx_hardware"}\` |`,
    `| AI idle unload residual RAM | ${fmtCell(whpx.aiIdleUnloadResidualMb)} | ~0 MB | \`${whpx.aiIdleUnloadResidualMb?.status ?? "pending_windows_whpx_hardware"}\` |`,
    `| BlueStacks 5 side-by-side | Pending | same WHPX PC | \`${bench.competitorComparison?.bluestacks5?.status ?? "pending_windows_whpx_hardware"}\` |`,
    METRICS_END,
  ];
  return lines.join("\n").replace("MetallicGrid send", "Metallic send");
}

function buildMediaBlock(mediaDir) {
  const captionMap = {
    "ui-shell-obsidian-home.png": "Default dark shell (obsidian canvas, Kites Motion sidebar, AI capsule, honest awaiting-WHPX viewport).",
    "ui-shell-light-theme.png": "Adaptive light theme with dark ink contrast and light glass surface tokens.",
    "ui-shell-sidebar-drag-states.png": "Sidebar contact sheet: expanded 236 px drawer, mid-drag tracking, and snapped 52 px icon rail.",
    "ui-shell-ai-bar-living-glow.png": "Living Glow voice bar comparing silent obsidian rest against active FFT spectral edge bands.",
    "ui-shell-metallic-send-angles.png": "MetallicGlassSendButton close-up sweep across pointer angles with zero extra React re-renders.",
    "ui-shell-keymap-hud.png": "Keymap HUD control pins and empty OCR translation overlay contract over the viewport.",
    "ui-shell-settings-ai-arm.png": "Local AI settings (15 min default idle unload, Sleep AI) and empty opt-in ARM bridge slot.",
    "ui-shell-onboarding.png": "First-run dual-manifest guest image selector (AOSP API 36 default and optional Bliss OS v16.9.7).",
    "ui-shell-reduced-motion.png": "Reduced-motion mode respecting `prefers-reduced-motion: reduce`.",
  };
  const files = fs.existsSync(mediaDir)
    ? fs.readdirSync(mediaDir).filter((f) => f.endsWith(".png") || f.endsWith(".webm")).sort()
    : [];

  const lines = [MEDIA_START];
  if (files.length === 0) {
    lines.push("No media captures present in `docs/media/`.");
  } else {
    for (const f of files) {
      if (f.startsWith("whpx-")) {
        lines.push(`- **${f}**: Captured on Windows WHPX hardware. (${f})`);
      } else if (f.endsWith(".webm")) {
        lines.push(`- [Interactive shell clip (${f})](docs/media/${f}) (Desktop shell UI verification, Linux headless Chrome; no Android guest running)`);
      } else {
        const desc = captionMap[f] || "Desktop shell capture.";
        lines.push(`![${desc}](docs/media/${f})`);
        lines.push(`*Desktop shell UI verification (Linux headless Chrome; no Android guest running): ${desc}*`);
        lines.push("");
      }
    }
  }
  lines.push(MEDIA_END);
  return lines.join("\n").replace(/\n\n<!-- aegis:media:end -->/, "\n<!-- aegis:media:end -->");
}

function replaceMarkerBlock(content, startMarker, endMarker, replacement) {
  const re = new RegExp(`${escapeRegex(startMarker)}[\\s\\S]*?${escapeRegex(endMarker)}`);
  if (!re.test(content)) {
    throw new Error(`Missing marker pair ${startMarker} ... ${endMarker} in README.md`);
  }
  return content.replace(re, replacement);
}

function escapeRegex(s) {
  return s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
}

function collectFilesRecursively(dir, exts) {
  if (!fs.existsSync(dir)) return [];
  const out = [];
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) out.push(...collectFilesRecursively(full, exts));
    else if (exts.some((e) => entry.name.endsWith(e))) out.push(full);
  }
  return out.sort();
}

function readStdin() {
  return new Promise((resolve) => {
    let data = "";
    process.stdin.setEncoding("utf8");
    process.stdin.on("data", (chunk) => (data += chunk));
    process.stdin.on("end", () => resolve(data));
  });
}

function printFindings(findings) {
  let errors = 0;
  let warns = 0;
  for (const f of findings) {
    if (f.severity === "ERROR") errors++;
    else warns++;
    const rel = path.isAbsolute(f.file) ? path.relative(REPO_ROOT, f.file) : f.file;
    console.log(`${rel}:${f.line}:${f.col} [${f.severity}] ${f.rule}: ${f.message}${f.excerpt ? ` | "${f.excerpt}"` : ""}`);
  }
  return { errors, warns };
}

async function main() {
  const args = process.argv.slice(2);
  const checkMode = args.includes("--check");
  const stdinCommit = args.includes("--stdin-commit");
  const rnIdx = args.indexOf("--release-notes");
  const releaseNotesPath = rnIdx !== -1 ? args[rnIdx + 1] : null;

  if (stdinCommit) {
    const msg = await readStdin();
    const findings = lintText(msg, "COMMIT_MSG", { isCommit: true });
    const { errors, warns } = printFindings(findings);
    console.log(`Humanizer commit check: ${errors} ERROR, ${warns} WARN`);
    if (errors > 0) process.exit(1);
    return;
  }

  if (releaseNotesPath) {
    const abs = path.resolve(releaseNotesPath);
    const text = fs.readFileSync(abs, "utf8");
    const findings = [
      ...lintText(text, abs),
      ...checkKnownLimitations(text, abs, false),
    ];
    const { errors, warns } = printFindings(findings);
    console.log(`Humanizer release notes check: ${errors} ERROR, ${warns} WARN`);
    if (errors > 0) process.exit(1);
    return;
  }

  const readmePath = path.join(REPO_ROOT, "README.md");
  const benchPath = path.join(REPO_ROOT, "docs/benchmarks/latest.json");
  const mediaDir = path.join(REPO_ROOT, "docs/media");

  const bench = JSON.parse(fs.readFileSync(benchPath, "utf8"));
  const currentReadme = fs.readFileSync(readmePath, "utf8");
  const metricsBlock = buildMetricsBlock(bench);
  const mediaBlock = buildMediaBlock(mediaDir);
  let nextReadme = replaceMarkerBlock(currentReadme, METRICS_START, METRICS_END, metricsBlock);
  nextReadme = replaceMarkerBlock(nextReadme, MEDIA_START, MEDIA_END, mediaBlock);

  if (!checkMode) {
    fs.writeFileSync(readmePath, nextReadme, "utf8");
    console.log("Updated README.md metrics and media marker blocks.");
    return;
  }

  const allFindings = [];
  if (nextReadme !== currentReadme) {
    allFindings.push({
      file: readmePath,
      line: 1,
      col: 1,
      severity: "ERROR",
      rule: "readme-markers-stale",
      message: "README.md marker blocks are out of sync with docs/benchmarks/latest.json or docs/media/. Run: node scripts/update-readme.mjs",
      excerpt: "",
    });
  }

  const targets = [
    readmePath,
    path.join(REPO_ROOT, "CHANGELOG.md"),
    path.join(REPO_ROOT, "CONTRIBUTING.md"),
    ...collectFilesRecursively(path.join(REPO_ROOT, "docs"), [".md"]),
    ...collectFilesRecursively(path.join(REPO_ROOT, ".github/ISSUE_TEMPLATE"), [".yml", ".yaml", ".md"]),
    path.join(REPO_ROOT, ".github/PULL_REQUEST_TEMPLATE.md"),
  ].filter((p) => fs.existsSync(p));

  for (const file of targets) {
    const text = fs.readFileSync(file, "utf8");
    allFindings.push(...lintText(text, file));
    if (path.resolve(file) === path.resolve(readmePath)) {
      allFindings.push(...checkKnownLimitations(text, file, true));
    }
  }

  const { errors, warns } = printFindings(allFindings);
  console.log(`\nHumanizer check across ${targets.length} file(s): ${errors} ERROR, ${warns} WARN`);
  if (errors > 0) process.exit(1);
}

main().catch((err) => {
  console.error("FATAL:", err.message);
  process.exit(1);
});
