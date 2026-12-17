#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { findGitleaksBinary } from './check-secrets.mjs';
import {
  badgeHeader,
  isInteractiveTTY,
  isMain,
  outroSummary,
  palette,
  parseCliArgs,
  runLiveMatrix,
} from './lib/cli-ui.mjs';
import { ROOT, runCmdAsync } from './lib/exec.mjs';

const HELP = `Usage: node scripts/doctor.mjs [--json] [-h|--help]`;

function createCheckSpecs(root = ROOT) {
  return [
    {
      name: 'submodules',
      label: 'checking git submodules…',
      run: async () => {
        const sub = await runCmdAsync('git submodule status', { cwd: root });
        const subLines = sub.ok ? sub.out.split(/\r?\n/).filter(Boolean) : [];
        const uninit = subLines.filter((l) => l.startsWith('-')).length;
        const drifted = subLines.filter((l) => l.startsWith('+')).length;
        if (!sub.ok || uninit) {
          return {
            status: 'FAIL',
            detail: sub.ok ? `${uninit} uninitialized` : 'git failed',
            fix: 'git submodule update --init --recursive',
          };
        }
        const consoleDirty = fs.existsSync(path.join(root, 'console'))
          ? (await runCmdAsync('git status --porcelain', { cwd: path.join(root, 'console') })).stdout
          : '';
        if (drifted || consoleDirty) {
          const notes = [drifted && `${drifted} gitlink drift`, consoleDirty && 'console uncommitted']
            .filter(Boolean)
            .join(', ');
          return {
            status: 'WARN',
            detail: `${subLines.length} ready (${notes})`,
            fix: consoleDirty ? 'Commit inside console/ before root' : 'git add console (or git submodule update)',
          };
        }
        return { status: 'OK', detail: `${subLines.length} ready`, fix: '' };
      },
    },
    {
      name: 'rustc',
      label: 'checking rustc toolchain…',
      run: async () => {
        const rustPin =
          fs.readFileSync(path.join(root, 'Cargo.toml'), 'utf8').match(/^\s*rust-toolchain\s*=\s*"([^"]+)"/m)?.[1] ?? '';
        const rustc = await runCmdAsync('rustc --version', { cwd: root });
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
          runCmdAsync('cargo clippy --version', { cwd: root }),
          runCmdAsync('cargo fmt --version', { cwd: root }),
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
        const nodeVerFile = path.join(root, 'console/.node-version');
        if (!fs.existsSync(nodeVerFile)) {
          return { status: 'WARN', detail: `${process.version} (.node-version missing)`, fix: '' };
        }
        const wantNode = fs.readFileSync(nodeVerFile, 'utf8').trim();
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
        const pnpm = await runCmdAsync('pnpm --version', { cwd: root });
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
        const docker = await runCmdAsync('docker --version', { cwd: root });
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
        const gh = await runCmdAsync('gh auth status', { cwd: root });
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

/**
 * Run all environment checks concurrently without TTY animations.
 */
export async function runDoctorChecks({ root = ROOT } = {}) {
  const specs = createCheckSpecs(root);
  const checks = await Promise.all(
    specs.map(async (spec) => {
      const t0 = performance.now();
      const res = await spec.run();
      return {
        name: spec.name,
        status: res.status,
        detail: res.detail,
        fix: res.fix ?? '',
        durationMs: Math.round(performance.now() - t0),
      };
    }),
  );
  return checks;
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), {
    booleanFlags: ['--json'],
    allowPositionals: false,
  });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  if (parsed.flags.has('--json')) {
    const checks = await runDoctorChecks();
    console.log(
      JSON.stringify({ checks: checks.map(({ name, status, detail, fix }) => ({ name, status, detail, fix })) }, null, 2),
    );
    return checks.some((item) => item.status === 'FAIL') ? 1 : 0;
  }

  if (isInteractiveTTY()) {
    const { checks, totalMs } = await runLiveMatrix(createCheckSpecs(ROOT), {
      tag: 'DOCTOR',
      subtitle: 'Local Environment Diagnostics',
    });
    const ok = checks.filter((s) => s.status === 'OK').length;
    const warn = checks.filter((s) => s.status === 'WARN').length;
    const fail = checks.filter((s) => s.status === 'FAIL').length;
    const noteLines = checks
      .filter((s) => s.fix && s.status !== 'OK')
      .map((s) => `${palette.bold(s.name)}  ${palette.dim('->')}  ${palette.cyan(s.fix)}`);
    outroSummary({ ok, warn, fail, totalMs, noteLines, noteTitle: 'Suggested fixes' });
    return fail > 0 ? 1 : 0;
  }

  const checks = await runDoctorChecks();
  for (const line of renderPlainReport(checks)) {
    console.log(line);
  }
  return checks.some((item) => item.status === 'FAIL') ? 1 : 0;
}

if (isMain(import.meta.url)) {
  main()
    .then((code) => process.exit(code))
    .catch((err) => {
      badgeHeader('DOCTOR', 'Error');
      console.error(err.message);
      process.exit(1);
    });
}
