import path from 'node:path';
import { performance } from 'node:perf_hooks';
import readline from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import { S_BAR, S_BAR_END, S_BAR_START, cancel, confirm, isCI, isCancel, note, outro, select, spinner, unicodeOr } from '@clack/prompts';

const ANSI_REGEX = /\x1b\[[0-9;]*m/g;
const BAR_GRADIENT = [
  [100, 116, 139],
  [148, 163, 184],
  [125, 211, 252],
];
const SPECULAR_STOPS = [
  [100, 116, 139],
  [203, 213, 225],
  [248, 250, 252],
  [125, 211, 252],
];
const ORBIT_FRAMES = unicodeOr('◐', '*') === '◐' ? ['◐', '◓', '◑', '◒'] : ['|', '/', '-', '\\'];

export const ICONS = {
  OK: unicodeOr('✓', '+'),
  WARN: unicodeOr('▲', '!'),
  FAIL: unicodeOr('✗', 'x'),
  INFO: unicodeOr('•', '*'),
  DOT_FRAMES:
    unicodeOr('⠋', '|') === '⠋'
      ? ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏']
      : ['|', '/', '-', '\\'],
  BAR_FILL: unicodeOr('━', '='),
  BAR_PULSE: unicodeOr('╸', '>'),
  BAR_EMPTY: unicodeOr('─', '-'),
};

export function isColorEnabled() {
  return Boolean(process.stdout.isTTY) && !process.env.NO_COLOR && process.env.TERM !== 'dumb';
}

export function isInteractiveTTY() {
  return isColorEnabled() && !isCI();
}

export const palette = {
  bold: (s) => (isColorEnabled() ? `\x1b[1m${s}\x1b[0m` : s),
  dim: (s) => (isColorEnabled() ? `\x1b[38;2;100;116;139m${s}\x1b[0m` : s),
  silver: (s) => (isColorEnabled() ? `\x1b[38;2;203;213;225m${s}\x1b[0m` : s),
  white: (s) => (isColorEnabled() ? `\x1b[1;38;2;248;250;252m${s}\x1b[0m` : s),
  cyan: (s) => (isColorEnabled() ? `\x1b[38;2;125;211;252m${s}\x1b[0m` : s),
  green: (s) => (isColorEnabled() ? `\x1b[38;2;110;231;183m${s}\x1b[0m` : s),
  amber: (s) => (isColorEnabled() ? `\x1b[38;2;252;211;77m${s}\x1b[0m` : s),
  red: (s) => (isColorEnabled() ? `\x1b[38;2;252;165;165m${s}\x1b[0m` : s),
  badge: (s) => (isColorEnabled() ? `\x1b[1;38;2;248;250;252m${s}\x1b[0m` : s),
};

export function isMain(metaUrl) {
  return Boolean(process.argv[1]) && path.resolve(process.argv[1]) === path.resolve(fileURLToPath(metaUrl));
}

export function stripAnsi(text) {
  return String(text).replace(ANSI_REGEX, '');
}

export function truncateText(text, maxLen) {
  if (maxLen <= 1) return '';
  return text.length > maxLen ? `${text.slice(0, maxLen - 1)}…` : text;
}

export function formatDuration(ms) {
  return ms >= 1000 ? `${(ms / 1000).toFixed(2)}s` : `${Math.round(ms)}ms`;
}

export function interpolateRgb(stops, t) {
  const clamped = Math.max(0, Math.min(1, t));
  const scaled = clamped * (stops.length - 1);
  const idx = Math.min(stops.length - 2, Math.floor(scaled));
  const frac = scaled - idx;
  const [r1, g1, b1] = stops[idx];
  const [r2, g2, b2] = stops[idx + 1];
  return [
    Math.round(r1 + (r2 - r1) * frac),
    Math.round(g1 + (g2 - g1) * frac),
    Math.round(b1 + (b2 - b1) * frac),
  ];
}

/**
 * Render restrained monochrome-to-ice specular light sweep across text.
 */
export function renderShimmerText(text, phase = 0, { bold = true, stops = SPECULAR_STOPS } = {}) {
  if (!isColorEnabled()) return text;
  const len = Math.max(1, text.length);
  const prefix = bold ? '\x1b[1;' : '\x1b[';
  let out = '';
  for (let i = 0; i < text.length; i += 1) {
    const wave = Math.pow((Math.sin((i / len) * Math.PI * 1.5 - phase) + 1) / 2, 2);
    const [r, g, b] = interpolateRgb(stops, wave);
    out += `${prefix}38;2;${r};${g};${b}m${text[i]}`;
  }
  return `${out}\x1b[0m`;
}

export async function animateBanner(tag, subtitle = '', { frames = 10, intervalMs = 32 } = {}) {
  if (!isInteractiveTTY()) {
    badgeHeader(tag, subtitle);
    return;
  }
  const title = `OPERON ${tag.toUpperCase()}`;
  const mark = unicodeOr('◆', '*');
  const maxRule = Math.min(48, Math.max(24, title.length + subtitle.length + 6));
  process.stdout.write('\n\x1b[?25l');
  try {
    for (let f = 0; f < frames; f += 1) {
      const progress = (f + 1) / frames;
      const prefix = f === 0 ? '' : '\x1b[2A\x1b[0J';
      const glow =
        f === frames - 1
          ? `${palette.cyan(mark)}  ${palette.white(title)}`
          : `${palette.cyan(mark)}  ${renderShimmerText(title, progress * Math.PI * 2.2)}`;
      const subTone = progress > 0.6 ? palette.dim(subtitle) : '';
      const sub = subtitle && subTone ? `  ${subTone}` : '';
      const ruleLen = Math.round(maxRule * Math.min(1, progress * 1.25));
      const rule = palette.dim(ICONS.BAR_EMPTY.repeat(ruleLen));
      process.stdout.write(`${prefix}${palette.dim(S_BAR_START)}  ${glow}${sub}\n${palette.dim(S_BAR)}  ${rule}\n`);
      if (f < frames - 1) await delay(intervalMs);
    }
  } finally {
    process.stdout.write('\x1b[?25h');
  }
}

export function badgeHeader(tag, subtitle = '') {
  if (isInteractiveTTY()) {
    const mark = palette.cyan(unicodeOr('◆', '*'));
    const sub = subtitle ? `  ${palette.dim(subtitle)}` : '';
    process.stdout.write(
      `\n${palette.dim(S_BAR_START)}  ${mark}  ${palette.badge(`OPERON ${tag.toUpperCase()}`)}${sub}\n${palette.dim(S_BAR)}\n`,
    );
    return;
  }
  console.log(`[${tag.toLowerCase()}]${subtitle ? ` ${subtitle}` : ''}`);
}

export function toneIcon(tone) {
  if (tone === 'OK' || tone === 'PASS' || tone === 'success') return palette.green(ICONS.OK);
  if (tone === 'WARN' || tone === 'CACHE' || tone === 'warn') return palette.amber(ICONS.WARN);
  if (tone === 'FAIL' || tone === 'ERROR' || tone === 'error') return palette.red(ICONS.FAIL);
  return palette.cyan(ICONS.INFO);
}

export function stepLine(tone, name, detail, meta = '') {
  const rail = isInteractiveTTY() ? `${palette.dim(S_BAR)}  ` : '';
  const suffix = meta ? `  ${palette.dim(meta)}` : '';
  console.log(`${rail}${toneIcon(tone)}  ${palette.bold(String(name).padEnd(14))} ${detail}${suffix}`);
}

/**
 * Execute an async step with an animated Clack spinner on TTY, or quiet execution on CI/pipes.
 */
export async function withSpinner(message, fn, { silent = false, successMessage, failMessage } = {}) {
  if (silent || !isInteractiveTTY()) {
    return await fn();
  }
  const spin = spinner();
  spin.start(message);
  try {
    const result = await fn(spin);
    const doneText =
      typeof successMessage === 'function' ? successMessage(result) : (successMessage ?? message);
    spin.stop(doneText);
    return result;
  } catch (err) {
    spin.error(failMessage ?? `${message} (${err?.message || 'failed'})`);
    throw err;
  }
}

export function renderGradientBar(doneCount, totalCount, frameIdx, width = 22) {
  const ratio = totalCount === 0 ? 1 : doneCount / totalCount;
  const filled = Math.round(ratio * width);
  let out = '';
  for (let i = 0; i < width; i += 1) {
    if (i < filled) {
      const stopIdx = Math.min(
        BAR_GRADIENT.length - 1,
        Math.floor((i / Math.max(1, width - 1)) * BAR_GRADIENT.length),
      );
      const [r, g, b] = BAR_GRADIENT[stopIdx];
      const pulse =
        i === filled - 1 && doneCount < totalCount && frameIdx % 2 === 0
          ? ICONS.BAR_PULSE
          : ICONS.BAR_FILL;
      out += isColorEnabled() ? `\x1b[38;2;${r};${g};${b}m${pulse}\x1b[0m` : pulse;
    } else {
      out += palette.dim(ICONS.BAR_EMPTY);
    }
  }
  return out;
}

function formatMatrixRow(state, frameIdx, maxCols, nameWidth) {
  const rail = `${palette.dim(S_BAR)}  `;
  const nameCol = state.name.padEnd(nameWidth);
  const elapsed = formatDuration(state.done ? state.durationMs : performance.now() - state.startedAt);
  const timeCol = elapsed.padStart(6);
  const detailBudget = Math.min(52, Math.max(18, maxCols - (nameWidth + 17)));

  if (!state.done) {
    const spin = palette.cyan(ICONS.DOT_FRAMES[frameIdx % ICONS.DOT_FRAMES.length]);
    const detail = palette.dim(truncateText(state.label, detailBudget).padEnd(detailBudget));
    return `${rail}${spin}  ${palette.bold(nameCol)} ${detail}  ${palette.dim(timeCol)}`;
  }

  const detailText = truncateText(state.detail, detailBudget).padEnd(detailBudget);
  const styledDetail = state.status === 'OK' ? palette.dim(detailText) : detailText;
  return `${rail}${toneIcon(state.status)}  ${palette.bold(nameCol)} ${styledDetail}  ${palette.dim(timeCol)}`;
}

/**
 * Run specs concurrently while painting an animated multi-row dashboard on interactive TTYs.
 */
export async function runLiveMatrix(specs, { tag = 'CHECKS', subtitle = '', silent = false } = {}) {
  const startedAt = performance.now();
  const states = specs.map((spec) => ({
    name: spec.name,
    label: spec.label,
    done: false,
    status: 'PENDING',
    detail: '',
    fix: '',
    startedAt,
    durationMs: 0,
  }));

  const interactive = !silent && isInteractiveTTY();
  const nameWidth = Math.max(13, ...specs.map((s) => s.name.length));
  let frameIdx = 0;
  let renderedLines = 0;
  let timer = null;

  const paint = (showProgress) => {
    const maxCols = Math.max(60, (process.stdout.columns || 100) - 1);
    const rows = states.map((s) => formatMatrixRow(s, frameIdx, maxCols, nameWidth));
    if (showProgress) {
      const doneCount = states.filter((s) => s.done).length;
      const pct = `${Math.round((doneCount / Math.max(1, states.length)) * 100)}%`.padStart(4);
      const elapsed = ((performance.now() - startedAt) / 1000).toFixed(2);
      const bar = renderGradientBar(doneCount, states.length, frameIdx);
      rows.push(`${palette.dim(S_BAR)}`);
      rows.push(
        `${palette.dim(S_BAR)}  ${bar} ${palette.bold(pct)} ${palette.dim(`· ${doneCount}/${states.length} checks · ${elapsed}s`)}`,
      );
    }
    const moveUp = renderedLines > 0 ? `\x1b[${renderedLines}A\x1b[0J` : '';
    process.stdout.write(`${moveUp}${rows.join('\n')}\n`);
    renderedLines = rows.length;
  };

  const restoreCursor = () => interactive && process.stdout.write('\x1b[?25h');
  const onSigint = () => {
    if (timer) clearInterval(timer);
    restoreCursor();
    process.exit(130);
  };

  if (interactive) {
    badgeHeader(tag, subtitle);
    process.stdout.write('\x1b[?25l');
    process.once('SIGINT', onSigint);
    paint(true);
    timer = setInterval(() => {
      frameIdx += 1;
      paint(true);
    }, 65);
  }

  try {
    await Promise.all(
      specs.map(async (spec, index) => {
        const checkStart = performance.now();
        const result = await spec.run();
        states[index] = {
          ...states[index],
          done: true,
          status: result.status,
          detail: result.detail,
          fix: result.fix ?? '',
          durationMs: performance.now() - checkStart,
        };
      }),
    );
    if (interactive) {
      clearInterval(timer);
      timer = null;
      paint(false);
    }
  } finally {
    if (timer) clearInterval(timer);
    if (interactive) {
      process.removeListener('SIGINT', onSigint);
      restoreCursor();
    }
  }

  return {
    totalMs: performance.now() - startedAt,
    checks: states.map(({ name, status, detail, fix, durationMs }) => ({
      name,
      status,
      detail,
      fix,
      durationMs: Math.round(durationMs),
    })),
  };
}

export function renderTable(headers, rows, { indent = '  ' } = {}) {
  const widths = headers.map((h, i) =>
    Math.max(stripAnsi(h).length, ...rows.map((r) => stripAnsi(r[i] ?? '').length)),
  );
  const pad = (val, width) => {
    const visible = stripAnsi(val).length;
    return `${val}${' '.repeat(Math.max(0, width - visible))}`;
  };
  const rail = isInteractiveTTY() ? `${palette.dim(S_BAR)}${indent}` : indent;
  const headerLine = headers.map((h, i) => palette.dim(pad(h, widths[i]))).join('  ');
  const ruleLine = palette.dim(widths.map((w) => '─'.repeat(w)).join('  '));
  const body = rows.map((row) => row.map((cell, i) => pad(cell ?? '', widths[i])).join('  '));
  return [
    `${rail}${headerLine}`,
    `${rail}${ruleLine}`,
    ...body.map((line) => `${rail}${line}`),
  ].join('\n');
}

/**
 * Pure frame renderer for a restrained, animated minimal interactive selector.
 */
export function renderSelectFrame({ message, options, cursor, frameIdx = 0, maxCols = 100 }) {
  const rail = `${palette.dim(S_BAR)}  `;
  const activeBeam = `${palette.cyan(unicodeOr('▍', '>'))}  `;
  const orbit = palette.cyan(ORBIT_FRAMES[frameIdx % ORBIT_FRAMES.length]);
  const breath = (Math.sin(frameIdx * 0.4) + 1) / 2;
  const [cr, cg, cb] = interpolateRgb(
    [
      [148, 163, 184],
      [125, 211, 252],
    ],
    breath,
  );
  const pointer = isColorEnabled()
    ? `\x1b[1;38;2;${cr};${cg};${cb}m${unicodeOr('▸', '>')}\x1b[0m`
    : '>';

  const labelWidth = Math.min(24, Math.max(14, ...options.map((o) => String(o.label ?? o.value).length + 1)));
  const hintBudget = Math.max(14, maxCols - labelWidth - 15);
  const lines = [`${rail}${orbit}  ${palette.white(message)}`];

  options.forEach((opt, idx) => {
    const selected = idx === cursor;
    const label = String(opt.label ?? opt.value);
    const num = idx < 9 ? `${idx + 1}` : ' ';
    const hint = opt.hint ? truncateText(opt.hint, hintBudget) : '';
    if (selected) {
      const styledLabel = palette.white(label.padEnd(labelWidth));
      const styledHint = hint ? palette.silver(hint) : '';
      lines.push(`${activeBeam}  ${pointer} ${palette.silver(num)} ${styledLabel} ${styledHint}`);
    } else {
      const numCol = palette.dim(`  ${num}`);
      const styledLabel = palette.dim(label.padEnd(labelWidth));
      const styledHint = hint ? palette.dim(hint) : '';
      lines.push(`${rail}${numCol} ${styledLabel} ${styledHint}`);
    }
  });

  const active = options[cursor];
  const preview = active?.cmd ? `$ ${active.cmd}` : active?.hint || '';
  if (preview) {
    lines.push(`${palette.dim(S_BAR)}`);
    lines.push(`${rail}${palette.silver(truncateText(preview, maxCols - 6))}`);
  }
  const controls = '↑↓ move · 1-9 run · Enter select · Esc cancel';
  lines.push(`${palette.dim(S_BAR_END)}  ${palette.dim(truncateText(controls, maxCols - 6))}`);
  return lines;
}

export async function promptSelect(message, options) {
  if (!isInteractiveTTY() || !process.stdin.isTTY) {
    const value = await select({ message, options });
    if (isCancel(value)) {
      cancel('Operation cancelled.');
      process.exit(0);
    }
    return value;
  }

  let cursor = 0;
  let frameIdx = 0;
  let renderedLines = 0;

  const paint = () => {
    const maxCols = Math.max(60, (process.stdout.columns || 100) - 1);
    const lines = renderSelectFrame({ message, options, cursor, frameIdx, maxCols });
    const moveUp = renderedLines > 0 ? `\x1b[${renderedLines}A\x1b[0J` : '';
    process.stdout.write(`${moveUp}${lines.join('\n')}\n`);
    renderedLines = lines.length;
  };

  readline.emitKeypressEvents(process.stdin);
  const prevRaw = process.stdin.isRaw;
  process.stdin.setRawMode(true);
  process.stdin.resume();
  process.stdout.write('\x1b[?25l');

  return await new Promise((resolve) => {
    let timer = null;
    const cleanup = () => {
      if (timer) clearInterval(timer);
      process.stdin.removeListener('keypress', onKeypress);
      if (process.stdin.isTTY) process.stdin.setRawMode(Boolean(prevRaw));
      process.stdin.pause();
      process.stdout.write('\x1b[?25h');
    };

    const finish = (cancelled, chosen) => {
      cleanup();
      const moveUp = renderedLines > 0 ? `\x1b[${renderedLines}A\x1b[0J` : '';
      if (cancelled) {
        process.stdout.write(`${moveUp}${palette.dim(S_BAR)}  ${palette.amber(ICONS.WARN)}  Cancelled.\n`);
        cancel('Operation cancelled.');
        process.exit(0);
      }
      process.stdout.write(
        `${moveUp}${palette.dim(S_BAR)}  ${palette.green(ICONS.OK)}  ${palette.bold(message)}  ${palette.cyan(String(chosen.label ?? chosen.value))}\n`,
      );
      resolve(chosen.value);
    };

    const onKeypress = (str, key = {}) => {
      if (key.ctrl && key.name === 'c') return finish(true);
      if (key.name === 'escape' || str === 'q') return finish(true);
      if (key.name === 'up' || str === 'k') {
        cursor = (cursor - 1 + options.length) % options.length;
        return paint();
      }
      if (key.name === 'down' || str === 'j') {
        cursor = (cursor + 1) % options.length;
        return paint();
      }
      if (key.name === 'home') {
        cursor = 0;
        return paint();
      }
      if (key.name === 'end') {
        cursor = options.length - 1;
        return paint();
      }
      if (key.name === 'return' || key.name === 'enter') {
        return finish(false, options[cursor]);
      }
      if (/^[1-9]$/.test(str || '')) {
        const idx = Number(str) - 1;
        if (idx < options.length) {
          cursor = idx;
          return finish(false, options[idx]);
        }
      }
    };

    paint();
    timer = setInterval(() => {
      frameIdx += 1;
      paint();
    }, 85);
    process.stdin.on('keypress', onKeypress);
  });
}

export async function promptConfirm(message, initialValue = false) {
  const value = await confirm({ message, initialValue });
  if (isCancel(value)) {
    cancel('Operation cancelled.');
    process.exit(0);
  }
  return value;
}

export function outroSummary({ ok = 0, warn = 0, fail = 0, totalMs, noteLines = [], noteTitle = 'Notes' }) {
  if (!isInteractiveTTY()) return;
  if (noteLines.length > 0) {
    note(noteLines.join('\n'), noteTitle);
  }
  const parts = [palette.green(`${ICONS.OK} ${ok} passed`)];
  if (warn > 0) parts.push(palette.amber(`${ICONS.WARN} ${warn} warning${warn > 1 ? 's' : ''}`));
  if (fail > 0) parts.push(palette.red(`${ICONS.FAIL} ${fail} failed`));
  if (typeof totalMs === 'number') parts.push(palette.dim(formatDuration(totalMs)));
  outro(parts.join(palette.dim('  ·  ')));
}

/**
 * Parse CLI flags strictly via Node's built-in `util.parseArgs`.
 */
export function parseCliArgs(argv, { booleanFlags = [], valueFlags = [], allowPositionals = true } = {}) {
  const shortSet = new Set([...booleanFlags, ...valueFlags].filter((f) => /^-[^-]$/.test(f)).map((f) => f.slice(1)));
  const options = { help: { short: 'h', type: 'boolean' } };
  const register = (list, type) => {
    for (const raw of list) {
      if (!raw.startsWith('--')) continue;
      const key = raw.slice(2);
      const short = shortSet.has(key[0]) ? key[0] : undefined;
      options[key] = short ? { short, type } : { type };
    }
  };
  register(booleanFlags, 'boolean');
  register(valueFlags, 'string');

  let res;
  try {
    res = parseArgs({ allowPositionals, args: argv, options, strict: true });
  } catch (err) {
    if (err?.code === 'ERR_PARSE_ARGS_INVALID_OPTION_VALUE') {
      const optName = err.message.match(/Option '(--[^\s<']+)/)?.[1] ?? '';
      throw new Error(`Missing value for option '${optName}'`, { cause: err });
    }
    throw err;
  }

  const flags = new Set();
  const values = {};
  for (const [key, val] of Object.entries(res.values)) {
    const flag = `--${key}`;
    if (typeof val === 'boolean' && val) flags.add(flag);
    if (typeof val === 'string') {
      if (!val || val.startsWith('-')) throw new Error(`Missing value for option '${flag}'`);
      values[flag] = val;
    }
  }
  if (flags.has('--yes')) flags.add('-y');
  if (values['--workspace']) values['-w'] = values['--workspace'];

  return {
    help: Boolean(res.values.help),
    flags,
    values,
    positionals: res.positionals,
  };
}
