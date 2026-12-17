#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import {
  animateBanner,
  badgeHeader,
  isInteractiveTTY,
  isMain,
  outroSummary,
  parseCliArgs,
  promptConfirm,
  promptSelect,
  stepLine,
} from './lib/cli-ui.mjs';
import { ROOT, isOperonProcessRunning } from './lib/exec.mjs';

const HELP = `Usage: node scripts/db-reset.mjs [options]

Reset local Operon SQLite tables (browsers, tasks, jobs, logs) and seed deterministic UI acceptance fixtures via the local SQLite seeder.

Options:
  -w, --workspace <id>  Target workspace UUID (defaults to active local workspace)
      --all             Clear all workspaces before seeding target workspace
  -y, --yes             Skip confirmation prompt on --all
  -h, --help            Show help`;

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), {
    booleanFlags: ['--all', '-y', '--yes'],
    valueFlags: ['-w', '--workspace'],
    allowPositionals: false,
  });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  const workspaceId = parsed.values['--workspace'] ?? parsed.values['-w'] ?? '';
  let clearAll = parsed.flags.has('--all');
  const skipPrompt = parsed.flags.has('-y') || parsed.flags.has('--yes');
  const noArgs = process.argv.slice(2).length === 0;

  if (noArgs && isInteractiveTTY() && process.stdin.isTTY) {
    await animateBanner('DB RESET', 'Select SQLite reset scope');
    const scope = await promptSelect('Select SQLite reset scope:', [
      { value: 'active', label: 'Active workspace only', cmd: 'node scripts/db-reset.mjs' },
      { value: 'all', label: 'All workspaces (--all)', cmd: 'node scripts/db-reset.mjs --all' },
    ]);
    clearAll = scope === 'all';
    const ok = await promptConfirm('Reset local SQLite tables and seed fixtures?', false);
    if (!ok) {
      outroSummary({ warn: 1, noteLines: ['DB reset skipped.'], noteTitle: 'Cancelled' });
      return 0;
    }
  } else {
    badgeHeader('DB RESET', clearAll ? 'All workspaces' : workspaceId || 'Active local workspace');
    if (clearAll && !skipPrompt && isInteractiveTTY() && process.stdin.isTTY) {
      const ok = await promptConfirm('Clear ALL local workspaces before seeding fixtures?', false);
      if (!ok) {
        outroSummary({ warn: 1, noteLines: ['DB reset cancelled.'], noteTitle: 'Cancelled' });
        return 0;
      }
    }
  }

  if (isOperonProcessRunning()) {
    stepLine('WARN', 'gateway', 'Running opn process detected; SQLite may report locked if busy.');
  }

  const cargoArgs = ['run', '--manifest-path', path.join(ROOT, 'Cargo.toml'), '-p', 'operon', '--example', 'db_reset', '--'];
  if (workspaceId) cargoArgs.push('--workspace', workspaceId);
  if (clearAll) cargoArgs.push('--all');

  stepLine('INFO', 'db_reset', 'Running local SQLite reset and seed via crates/cli…');
  const res = spawnSync('cargo', cargoArgs, {
    cwd: ROOT,
    stdio: 'inherit',
    shell: process.platform === 'win32',
  });

  const code = res.status ?? 1;
  if (code === 0 && isInteractiveTTY()) {
    outroSummary({ ok: 1 });
  }
  return code;
}

if (isMain(import.meta.url)) {
  main()
    .then((code) => process.exit(code))
    .catch((err) => {
      console.error(`[db-reset] Failed: ${err?.message || err}`);
      process.exit(1);
    });
}
