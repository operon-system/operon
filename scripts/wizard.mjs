#!/usr/bin/env node
import { spawnSync } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { cancel, confirm, intro, isCancel, outro, select } from '@clack/prompts';

const __filename = fileURLToPath(import.meta.url);
const ROOT = path.resolve(path.dirname(__filename), '..');

const HELP = `Usage: node scripts/wizard.mjs [-h|--help]

Interactive Clack prompt wizard for daily Operon ops scripts:
  - Release tag ++      (scripts/releases.mjs --next)
  - Release status      (scripts/releases.mjs --commands)
  - Local CI            (scripts/local-ci.mjs)
  - Switch opn binary   (scripts/switch.mjs)
  - Environment doctor  (scripts/doctor.mjs)
  - Reset local DB      (scripts/db-reset.mjs)`;

/**
 * Resolve script path and argv for a chosen wizard action without invoking child processes.
 */
export function resolveWizardCommand(action, options = {}) {
  switch (action) {
    case 'release-next': {
      const target = options.target || 'console';
      const args = ['scripts/releases.mjs', '--next', target];
      if (options.bump === 'minor') args.push('--minor');
      if (options.bump === 'major') args.push('--major');
      if (options.push) args.push('--push');
      return args;
    }
    case 'release-status':
      return ['scripts/releases.mjs', '--commands'];
    case 'ci':
      return ['scripts/local-ci.mjs', options.suite || 'all'];
    case 'switch': {
      const mode = options.mode || 'status';
      const args = ['scripts/switch.mjs', mode];
      if (options.build && mode === 'dev') args.push('--build');
      return args;
    }
    case 'doctor':
      return ['scripts/doctor.mjs'];
    case 'db-reset':
      return options.all ? ['scripts/db-reset.mjs', '--all'] : ['scripts/db-reset.mjs'];
    default:
      throw new Error(`Unknown wizard action: ${action}`);
  }
}

function unwrap(value) {
  if (isCancel(value)) {
    cancel('Operation cancelled.');
    process.exit(0);
  }
  return value;
}

function runNodeScript(scriptArgs) {
  const result = spawnSync(process.execPath, scriptArgs, {
    cwd: ROOT,
    stdio: 'inherit',
  });
  return result.status ?? 1;
}

async function runReleaseNextFlow() {
  const target = unwrap(
    await select({
      message: 'Which release stream should be bumped?',
      options: [
        { value: 'console', label: 'console (console-v*)', hint: 'Web Console & Desktop' },
        { value: 'core', label: 'core (core-v*)', hint: 'opn CLI & Gateway' },
        { value: 'all', label: 'all (core-v* + console-v*)' },
      ],
    }),
  );

  const bump = unwrap(
    await select({
      message: 'Select version bump:',
      options: [
        { value: 'patch', label: 'patch (x.y.Z+1)', hint: 'Default' },
        { value: 'minor', label: 'minor (x.Y+1.0)' },
        { value: 'major', label: 'major (X+1.0.0)' },
      ],
    }),
  );

  const previewCode = runNodeScript(resolveWizardCommand('release-next', { target, bump, push: false }));
  if (previewCode !== 0) return previewCode;

  const shouldPush = unwrap(
    await confirm({
      message: 'Create and push the previewed tag(s) to origin now?',
      initialValue: false,
    }),
  );
  if (!shouldPush) {
    outro('Dry-run complete. No tags pushed.');
    return 0;
  }

  const pushCode = runNodeScript(resolveWizardCommand('release-next', { target, bump, push: true }));
  outro(pushCode === 0 ? 'Release tag(s) pushed.' : 'Release push failed.');
  return pushCode;
}

async function main() {
  const args = process.argv.slice(2);
  if (args.includes('-h') || args.includes('--help')) {
    console.log(HELP);
    return 0;
  }

  if (!process.stdin.isTTY || !process.stdout.isTTY) {
    console.error('Interactive wizard requires a TTY. Run a script directly, e.g. `pnpm release -- --commands`.');
    return 1;
  }

  intro('Operon Ops Wizard');

  const action = unwrap(
    await select({
      message: 'Choose a task:',
      options: [
        { value: 'release-next', label: 'Release tag ++', hint: 'Preview & push core-v* / console-v*' },
        { value: 'release-status', label: 'Release status', hint: 'Latest tags & install commands' },
        { value: 'ci', label: 'Local CI', hint: 'Run core, console, glossary, secrets, docker' },
        { value: 'switch', label: 'Switch opn binary', hint: 'status, dev (--build), or release' },
        { value: 'doctor', label: 'Doctor', hint: 'Check submodules, Rust, pnpm, Docker' },
        { value: 'db-reset', label: 'Reset local DB', hint: 'Reset & seed local SQLite fixtures' },
      ],
    }),
  );

  if (action === 'release-next') {
    return await runReleaseNextFlow();
  }

  let scriptArgs;
  if (action === 'ci') {
    const suite = unwrap(
      await select({
        message: 'Select CI suite:',
        options: [
          { value: 'all', label: 'all', hint: 'glossary + core + console + docker' },
          { value: 'core', label: 'core', hint: 'cargo fmt, clippy, test' },
          { value: 'console', label: 'console', hint: 'type, lint, unit, build' },
          { value: 'glossary', label: 'glossary', hint: 'GLOSSARY.json check' },
          { value: 'secrets', label: 'secrets', hint: 'check-secrets' },
          { value: 'docker', label: 'docker', hint: 'docker compose config' },
          { value: 'vscode', label: 'vscode', hint: 'extension typecheck/build/test' },
          { value: 'logs', label: 'logs', hint: 'Summarize ~/.operon/logs/ci' },
        ],
      }),
    );
    scriptArgs = resolveWizardCommand('ci', { suite });
  } else if (action === 'switch') {
    const choice = unwrap(
      await select({
        message: 'Switch opn binary mode:',
        options: [
          { value: 'status', label: 'status', hint: 'Show active ~/.operon/bin/opn mode' },
          { value: 'dev-build', label: 'dev --build', hint: 'Build debug CLI and switch' },
          { value: 'dev', label: 'dev', hint: 'Switch to existing debug CLI' },
          { value: 'release', label: 'release', hint: 'Switch to release binary' },
        ],
      }),
    );
    scriptArgs =
      choice === 'dev-build'
        ? resolveWizardCommand('switch', { mode: 'dev', build: true })
        : resolveWizardCommand('switch', { mode: choice });
  } else if (action === 'db-reset') {
    const scope = unwrap(
      await select({
        message: 'Select SQLite reset scope:',
        options: [
          { value: 'active', label: 'Active workspace only' },
          { value: 'all', label: 'All workspaces (--all)' },
        ],
      }),
    );
    const ok = unwrap(
      await confirm({
        message: 'Reset local SQLite tables and seed fixtures?',
        initialValue: false,
      }),
    );
    if (!ok) {
      outro('DB reset skipped.');
      return 0;
    }
    scriptArgs = resolveWizardCommand('db-reset', { all: scope === 'all' });
  } else {
    scriptArgs = resolveWizardCommand(action);
  }

  const code = runNodeScript(scriptArgs);
  outro(code === 0 ? 'Done.' : `Exited with code ${code}.`);
  return code;
}

if (process.argv[1] && path.resolve(process.argv[1]) === __filename) {
  const code = await main();
  process.exit(code);
}
