#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const args = process.argv.slice(2);

if (args.includes('-h') || args.includes('--help')) {
  console.log(`Usage: node scripts/db-reset.mjs [options]

Reset local Operon SQLite tables (browsers, tasks, jobs, logs) and seed deterministic UI acceptance fixtures via the local SQLite seeder.

Options:
  -w, --workspace <id>  Target workspace UUID (defaults to active local workspace)
      --all             Clear all workspaces before seeding target workspace
  -h, --help            Show help`);
  process.exit(0);
}

let workspaceId = '';
let clearAll = false;

for (let i = 0; i < args.length; i += 1) {
  const arg = args[i];
  if ((arg === '--workspace' || arg === '-w') && args[i + 1]) {
    workspaceId = args[i + 1];
    i += 1;
  } else if (arg === '--all') {
    clearAll = true;
  }
}

async function main() {
  console.log('[db-reset] Running local SQLite reset and seed via crates/cli...');
  const cargoArgs = [
    'run',
    '--manifest-path',
    path.join(ROOT, 'Cargo.toml'),
    '-p',
    'operon',
    '--example',
    'db_reset',
    '--',
  ];
  if (workspaceId) {
    cargoArgs.push('--workspace', workspaceId);
  }
  if (clearAll) {
    cargoArgs.push('--all');
  }

  const res = spawnSync('cargo', cargoArgs, {
    cwd: ROOT,
    stdio: 'inherit',
    shell: process.platform === 'win32',
  });
  process.exit(res.status ?? 1);
}

main().catch((err) => {
  console.error(`[db-reset] Failed: ${err?.message || err}`);
  process.exit(1);
});
