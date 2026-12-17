#!/usr/bin/env node
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { performance } from 'node:perf_hooks';
import { fileURLToPath } from 'node:url';
import { S_BAR, S_BAR_START, isCI, note, outro, unicodeOr } from '@clack/prompts';
import { findGitleaksBinary } from './check-secrets.mjs';

const __filename = fileURLToPath(import.meta.url);
const ROOT = path.resolve(path.dirname(__filename), '..');
const HELP = `Usage: node scripts/doctor.mjs [--json] [-h|--help]`;

const ICONS = {
  OK: unicodeOr('✓', '+'),
  WARN: unicodeOr('▲', '!'),
  FAIL: unicodeOr('✗', 'x'),
  DOT_FRAMES: unicodeOr('⠋', '|') === '⠋'
    ? ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏']
    : ['|', '/', '-', '\\'],
  BAR_FILL: unicodeOr('━', '='),
  BAR_PULSE: unicodeOr('╸', '>'),
  BAR_EMPTY: unicodeOr('─', '-'),
};
const BAR_GRADIENT = [
  [56, 189, 248],
  [45, 212, 191],
  [52, 211, 153],
];

const useColor = () =>
  Boolean(process.stdout.isTTY) && !process.env.NO_COLOR && process.env.TERM !== 'dumb';

const c = {
  reset: (s) => (useColor() ? `${s}\x1b[0m` : s),
  bold: (s) => (useColor() ? `\x1b[1m${s}\x1b[0m` : s),
  dim: (s) => (useColor() ? `\x1b[90m${s}\x1b[0m` : s),
  cyan: (s) => (useColor() ? `\x1b[38;2;56;189;248m${s}\x1b[0m` : s),
  green: (s) => (useColor() ? `\x1b[38;2;52;211;153m${s}\x1b[0m` : s),
  amber: (s) => (useColor() ? `\x1b[38;2;251;191;36m${s}\x1b[0m` : s),
  red: (s) => (useColor() ? `\x1b[38;2;248;113;113m${s}\x1b[0m` : s),
  badge: (s) => (useColor() ? `\x1b[1;38;2;15;23;42;48;2;56;189;248m${s}\x1b[0m` : s),
};

function runCheckAsync(cmd, cwd = ROOT) {
  return new Promise((resolve) => {
    const child = spawn(cmd, { cwd, shell: true, windowsHide: true });
    let out = '';
    child.stdout?.on('data', (chunk) => {
      out += chunk.toString('utf8');
    });
    child.stderr?.on('data', (chunk) => {
      out += chunk.toString('utf8');
    });
    child.on('error', (err) => resolve({ ok: false, out: err.message }));
    child.on('close', (code) => resolve({ ok: code === 0, out: out.trim() }));
  });
}

function createCheckSpecs(root = ROOT) {
  return [
    {
      name: 'submodules',
      label: 'checking git submodules…',
      run: async () => {
        const sub = await runCheckAsync('git submodule status', root);
        const subLines = sub.ok ? sub.out.split(/\r?\n/).filter(Boolean) : [];
        const uninit = subLines.filter((l) => l.startsWith('-')).length;
        const dirty = subLines.filter((l) => l.startsWith('+')).length;
        if (!sub.ok || uninit) {
          return {
            status: 'FAIL',
            detail: sub.ok ? `${uninit} uninitialized` : 'git failed',
            fix: 'git submodule update --init --recursive',
          };
        }
        return {
          status: dirty ? 'WARN' : 'OK',
          detail: `${subLines.length} ready${dirty ? `, ${dirty} modified` : ''}`,
          fix: '',
        };
      },
    },
    {
      name: 'rustc',
      label: 'checking rustc toolchain…',
      run: async () => {
        const rustPin =
          fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8').match(/^\s*rust-toolchain\s*=\s*"([^"]+)"/m)?.[1] ?? '';
        const rustc = await runCheckAsync('rustc --version', root);
        if (!rustc.ok) return { status: 'FAIL', detail: 'missing', fix: 'Install Rust via rustup' };
        return {
          status: rustPin && !rustc.out.includes(rustPin) ? 'WARN' : 'OK',
          detail: `${rustc.out} (pin: ${rustPin || 'none'})`,
          fix: '',
        };
      },
    },
    {
      name: 'rust-tools',
      label: 'checking clippy + rustfmt…',
      run: async () => {
        const [clippy, fmt] = await Promise.all([
          runCheckAsync('cargo clippy --version', root),
          runCheckAsync('cargo fmt --version', root),
        ]);
        const ok = clippy.ok && fmt.ok;
        return {
          status: ok ? 'OK' : 'FAIL',
          detail: ok ? 'clippy + rustfmt' : 'missing',
          fix: 'rustup component add clippy rustfmt',
        };
      },
    },
    {
      name: 'node',
      label: 'comparing Node.js version…',
      run: async () => {
        const wantNode = fs.readFileSync(path.join(root, 'console/.node-version'), 'utf8').trim();
        const sameMajor = process.version.replace(/^v/, '').split('.')[0] === wantNode.replace(/^v/, '').split('.')[0];
        return {
          status: sameMajor ? 'OK' : 'WARN',
          detail: `${process.version} (.node-version: v${wantNode})`,
          fix: '',
        };
      },
    },
    {
      name: 'pnpm',
      label: 'checking pnpm version…',
      run: async () => {
        const pnpm = await runCheckAsync('pnpm --version', root);
        return {
          status: pnpm.ok ? 'OK' : 'FAIL',
          detail: pnpm.ok ? `v${pnpm.out}` : 'missing',
          fix: 'corepack enable',
        };
      },
    },
    {
      name: 'console-deps',
      label: 'checking console/node_modules…',
      run: async () => {
        const ok = fs.existsSync(path.join(root, 'console/node_modules'));
        return {
          status: ok ? 'OK' : 'FAIL',
          detail: ok ? 'present' : 'missing',
          fix: 'pnpm --dir console install --frozen-lockfile',
        };
      },
    },
    {
      name: '.env',
      label: 'checking .env config…',
      run: async () => {
        const ok = fs.existsSync(path.join(root, '.env'));
        return {
          status: ok ? 'OK' : 'WARN',
          detail: ok ? 'present' : 'missing',
          fix: 'cp .env.example .env',
        };
      },
    },
    {
      name: 'docker',
      label: 'checking docker CLI…',
      run: async () => {
        const docker = await runCheckAsync('docker --version', root);
        return {
          status: docker.ok ? 'OK' : 'WARN',
          detail: docker.ok ? docker.out : 'not installed',
          fix: '',
        };
      },
    },
    {
      name: 'gh-auth',
      label: 'checking GitHub CLI auth…',
      run: async () => {
        const gh = await runCheckAsync('gh auth status', root);
        return {
          status: gh.ok ? 'OK' : 'WARN',
          detail: gh.ok ? 'authenticated' : 'not logged in',
          fix: 'gh auth login',
        };
      },
    },
    {
      name: 'gitleaks',
      label: 'locating gitleaks binary…',
      run: async () => {
        const bin = findGitleaksBinary();
        return {
          status: bin ? 'OK' : 'WARN',
          detail: bin ? 'present' : 'not installed',
          fix: 'node scripts/check-secrets.mjs',
        };
      },
    },
  ];
}

function truncateText(text, maxLen) {
  if (maxLen <= 1) return '';
  return text.length > maxLen ? `${text.slice(0, maxLen - 1)}…` : text;
}

function formatDuration(ms) {
  return ms >= 1000 ? `${(ms / 1000).toFixed(2)}s` : `${Math.round(ms)}ms`;
}

function renderGradientBar(doneCount, totalCount, frameIdx, width = 22) {
  const ratio = totalCount === 0 ? 1 : doneCount / totalCount;
  const filled = Math.round(ratio * width);
  let out = '';
  for (let i = 0; i < width; i += 1) {
    if (i < filled) {
      const stopIdx = Math.min(BAR_GRADIENT.length - 1, Math.floor((i / Math.max(1, width - 1)) * BAR_GRADIENT.length));
      const [r, g, b] = BAR_GRADIENT[stopIdx];
      const pulse = i === filled - 1 && doneCount < totalCount && frameIdx % 2 === 0 ? ICONS.BAR_PULSE : ICONS.BAR_FILL;
      out += useColor() ? `\x1b[38;2;${r};${g};${b}m${pulse}\x1b[0m` : pulse;
    } else {
      out += c.dim(ICONS.BAR_EMPTY);
    }
  }
  return out;
}

function formatRow(state, frameIdx, maxCols) {
  const rail = `${c.dim(S_BAR)}  `;
  const nameCol = state.name.padEnd(13);
  const elapsed = formatDuration(state.done ? state.durationMs : performance.now() - state.startedAt);
  const timeCol = elapsed.padStart(6);
  // Keep dashboard compact on wide terminals while preventing line-wrap on narrow panes.
  const detailBudget = Math.min(52, Math.max(18, maxCols - 30));

  if (!state.done) {
    const spinner = c.cyan(ICONS.DOT_FRAMES[frameIdx % ICONS.DOT_FRAMES.length]);
    const detail = c.dim(truncateText(state.label, detailBudget).padEnd(detailBudget));
    return `${rail}${spinner}  ${c.bold(nameCol)} ${detail}  ${c.dim(timeCol)}`;
  }

  const icon =
    state.status === 'OK'
      ? c.green(ICONS.OK)
      : state.status === 'WARN'
        ? c.amber(ICONS.WARN)
        : c.red(ICONS.FAIL);
  const detailText = truncateText(state.detail, detailBudget).padEnd(detailBudget);
  const styledDetail = state.status === 'OK' ? c.dim(detailText) : detailText;
  return `${rail}${icon}  ${c.bold(nameCol)} ${styledDetail}  ${c.dim(timeCol)}`;
}

/**
 * Format plain deterministic lines for non-TTY pipes and CI logs.
 */
export function renderPlainReport(checks) {
  return checks.map((item) => {
    const badge = `[${item.status}]`.padEnd(6);
    const fixHint = item.fix && item.status !== 'OK' ? ` -> ${item.fix}` : '';
    return `${badge} ${item.name.padEnd(13)} ${item.detail}${fixHint}`;
  });
}

async function executeSpecs(specs, states) {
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
  return states.map(({ name, status, detail, fix, durationMs }) => ({
    name,
    status,
    detail,
    fix,
    durationMs: Math.round(durationMs),
  }));
}

function initStates(specs, startedAt = performance.now()) {
  return specs.map((spec) => ({
    name: spec.name,
    label: spec.label,
    done: false,
    status: 'PENDING',
    detail: '',
    fix: '',
    startedAt,
    durationMs: 0,
  }));
}

/**
 * Run all environment checks concurrently and return normalized check entries.
 */
export async function runDoctorChecks({ root = ROOT } = {}) {
  const specs = createCheckSpecs(root);
  return executeSpecs(specs, initStates(specs));
}

async function runAnimatedTTY() {
  const specs = createCheckSpecs(ROOT);
  const startedAt = performance.now();
  const states = initStates(specs, startedAt);

  let frameIdx = 0;
  let renderedLines = 0;

  const paint = (showProgress) => {
    const maxCols = Math.max(60, (process.stdout.columns || 100) - 1);
    const rows = states.map((s) => formatRow(s, frameIdx, maxCols));
    if (showProgress) {
      const doneCount = states.filter((s) => s.done).length;
      const pct = `${Math.round((doneCount / states.length) * 100)}%`.padStart(4);
      const elapsed = ((performance.now() - startedAt) / 1000).toFixed(2);
      const bar = renderGradientBar(doneCount, states.length, frameIdx);
      rows.push(`${c.dim(S_BAR)}`);
      rows.push(
        `${c.dim(S_BAR)}  ${bar} ${c.bold(pct)} ${c.dim(`· ${doneCount}/${states.length} checks · ${elapsed}s`)}`,
      );
    }
    const moveUp = renderedLines > 0 ? `\x1b[${renderedLines}A\x1b[0J` : '';
    process.stdout.write(`${moveUp}${rows.join('\n')}\n`);
    renderedLines = rows.length;
  };

  process.stdout.write(
    `\n${c.dim(S_BAR_START)}  ${c.badge(' OPERON DOCTOR ')} ${c.dim('Local Environment Diagnostics')}\n${c.dim(S_BAR)}\n\x1b[?25l`,
  );

  const restoreCursor = () => process.stdout.write('\x1b[?25h');
  const onSigint = () => {
    restoreCursor();
    process.exit(130);
  };
  process.once('SIGINT', onSigint);

  paint(true);
  const timer = setInterval(() => {
    frameIdx += 1;
    paint(true);
  }, 65);

  try {
    await executeSpecs(specs, states);
    clearInterval(timer);
    paint(false);
  } finally {
    clearInterval(timer);
    process.removeListener('SIGINT', onSigint);
    restoreCursor();
  }

  const totalMs = performance.now() - startedAt;
  const okCount = states.filter((s) => s.status === 'OK').length;
  const warnCount = states.filter((s) => s.status === 'WARN').length;
  const failCount = states.filter((s) => s.status === 'FAIL').length;

  const actionables = states.filter((s) => s.fix && s.status !== 'OK');
  if (actionables.length > 0) {
    note(
      actionables.map((s) => `${c.bold(s.name)}  ${c.dim('->')}  ${c.cyan(s.fix)}`).join('\n'),
      'Suggested fixes',
    );
  }

  const parts = [c.green(`${ICONS.OK} ${okCount} passed`)];
  if (warnCount > 0) parts.push(c.amber(`${ICONS.WARN} ${warnCount} warning${warnCount > 1 ? 's' : ''}`));
  if (failCount > 0) parts.push(c.red(`${ICONS.FAIL} ${failCount} failed`));
  parts.push(c.dim(formatDuration(totalMs)));

  outro(parts.join(c.dim('  ·  ')));
  return failCount > 0 ? 1 : 0;
}

async function main() {
  const args = process.argv.slice(2);
  if (args.includes('--help') || args.includes('-h')) {
    console.log(HELP);
    return 0;
  }

  if (args.includes('--json')) {
    const checks = await runDoctorChecks();
    console.log(JSON.stringify({ checks: checks.map(({ name, status, detail, fix }) => ({ name, status, detail, fix })) }, null, 2));
    return checks.some((item) => item.status === 'FAIL') ? 1 : 0;
  }

  if (process.stdout.isTTY && !isCI()) {
    return await runAnimatedTTY();
  }

  const checks = await runDoctorChecks();
  for (const line of renderPlainReport(checks)) {
    console.log(line);
  }
  return checks.some((item) => item.status === 'FAIL') ? 1 : 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  const code = await main();
  process.exit(code);
}
