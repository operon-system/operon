#!/usr/bin/env node
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { note } from '@clack/prompts';
import {
  animateBanner,
  badgeHeader,
  isInteractiveTTY,
  isMain,
  outroSummary,
  palette,
  parseCliArgs,
  promptSelect,
  stepLine,
  withSpinner,
} from './lib/cli-ui.mjs';
import { ROOT, delay, isOperonProcessRunning, resolveOperonHome, runCmdSync } from './lib/exec.mjs';

const IS_WIN = process.platform === 'win32';
const EXT = IS_WIN ? '.exe' : '';
const HELP = 'Usage: node scripts/switch.mjs <dev|release|status> [--build] [-h|--help]';

export function resolveSwitchPaths(homeDir = resolveOperonHome()) {
  const binDir = path.join(homeDir, 'bin');
  return {
    homeDir,
    binDir,
    primaryBin: path.join(binDir, `opn${EXT}`),
    legacyBin: path.join(binDir, `operon${EXT}`),
    backupDir: path.join(binDir, '.release'),
    backupBin: path.join(binDir, '.release', `opn${EXT}`),
    modeFile: path.join(binDir, '.mode'),
  };
}

function readMode(modeFile) {
  try {
    return fs.readFileSync(modeFile, 'utf8').trim() || 'release';
  } catch {
    return 'release';
  }
}

async function resolveDevBinary(shouldBuild) {
  if (shouldBuild) {
    stepLine('INFO', 'cargo', 'Building debug operon binary…');
    const res = spawnSync('cargo', ['build', '--manifest-path', 'Cargo.toml', '--bin', 'operon'], {
      cwd: ROOT,
      stdio: 'inherit',
      windowsHide: true,
    });
    if (res.status !== 0) process.exit(res.status ?? 1);
  }

  let hostTriple = '';
  try {
    const out = execFileSync('rustc', ['-vV'], { cwd: ROOT, encoding: 'utf8', windowsHide: true });
    hostTriple = out.match(/^host:\s*(\S+)/m)?.[1] ?? '';
  } catch {}

  const candidates = [
    hostTriple ? path.join(ROOT, 'target', hostTriple, 'debug', `operon${EXT}`) : '',
    path.join(ROOT, 'target', 'debug', `operon${EXT}`),
  ].filter(Boolean);

  return candidates.find((p) => fs.existsSync(p)) ?? null;
}

async function stopRunningGateway(paths) {
  await withSpinner(
    'Stopping running gateway processes…',
    async () => {
      for (const bin of [paths.primaryBin, paths.legacyBin]) {
        if (!fs.existsSync(bin)) continue;
        runCmdSync(bin, ['gateway', 'stop', '--force']);
      }
      for (let i = 0; i < 12; i += 1) {
        if (!isOperonProcessRunning()) break;
        await delay(250);
      }
    },
    { successMessage: 'Gateway processes stopped' },
  );
}

async function retryOnBusy(fn, binaryPath) {
  for (let i = 0; ; i += 1) {
    try {
      return fn();
    } catch (err) {
      if (i >= 15 || !['EBUSY', 'EPERM', 'EACCES'].includes(err?.code)) {
        if (['EBUSY', 'EPERM', 'EACCES'].includes(err?.code)) {
          throw new Error(
            `${binaryPath} is locked (${err.code}). Run \`opn gateway stop --force\` or close any terminal/desktop process using opn${EXT}.`,
          );
        }
        throw err;
      }
      await delay(250);
    }
  }
}

async function swapIn(targetPath, writeTarget) {
  const oldPath = `${targetPath}.old`;
  try {
    fs.rmSync(oldPath, { force: true, maxRetries: 4, retryDelay: 150 });
  } catch {}
  if (fs.existsSync(targetPath)) {
    await retryOnBusy(() => fs.renameSync(targetPath, oldPath), targetPath);
  }
  try {
    await retryOnBusy(writeTarget, targetPath);
  } catch (err) {
    if (fs.existsSync(oldPath) && !fs.existsSync(targetPath)) {
      try {
        fs.renameSync(oldPath, targetPath);
      } catch {}
    }
    throw err;
  }
  try {
    fs.rmSync(oldPath, { force: true, maxRetries: 4, retryDelay: 150 });
  } catch {}
}

async function installBinary(srcPath, paths) {
  fs.mkdirSync(paths.binDir, { recursive: true });
  const tmpBin = `${paths.primaryBin}.tmp`;
  fs.copyFileSync(srcPath, tmpBin);
  if (!IS_WIN) fs.chmodSync(tmpBin, 0o755);
  await swapIn(paths.primaryBin, () => fs.renameSync(tmpBin, paths.primaryBin));
  try {
    fs.rmSync(paths.legacyBin, { force: true });
  } catch {}
}

function showStatus(paths) {
  const mode = readMode(paths.modeFile);
  const active = fs.existsSync(paths.primaryBin)
    ? paths.primaryBin
    : fs.existsSync(paths.legacyBin)
      ? paths.legacyBin
      : 'none';
  let ver = 'not installed';
  if (active !== 'none') {
    const res = runCmdSync(active, ['--version']);
    ver = res.ok ? res.stdout : 'error';
  }
  const lines = [
    `mode:    ${mode}`,
    `bin dir: ${paths.binDir}`,
    `active:  ${active} (${ver})`,
    `backup:  ${fs.existsSync(paths.backupBin) ? paths.backupBin : 'none'}`,
  ];
  if (isInteractiveTTY()) {
    note(lines.join('\n'), `opn binary (${mode})`);
  } else {
    for (const line of lines) console.log(line);
  }
}

async function switchToDev(shouldBuild, paths) {
  const devBin = await resolveDevBinary(shouldBuild || !(await resolveDevBinary(false)));
  if (!devBin) throw new Error('Debug operon binary not found after build.');

  await stopRunningGateway(paths);
  if (readMode(paths.modeFile) !== 'dev' && !fs.existsSync(paths.backupBin)) {
    const existing = fs.existsSync(paths.primaryBin)
      ? paths.primaryBin
      : fs.existsSync(paths.legacyBin)
        ? paths.legacyBin
        : null;
    if (existing) {
      fs.mkdirSync(paths.backupDir, { recursive: true });
      fs.copyFileSync(existing, paths.backupBin);
    }
  }

  await withSpinner(`Installing DEV binary -> ${paths.primaryBin}…`, () => installBinary(devBin, paths), {
    successMessage: `Switched to DEV (${palette.dim(devBin)})`,
  });
  fs.writeFileSync(paths.modeFile, 'dev\n');
  showStatus(paths);
}

async function switchToRelease(paths) {
  if (!fs.existsSync(paths.backupBin)) {
    throw new Error('No backed-up release binary found. Reinstall via install.ps1 / install.sh.');
  }
  await stopRunningGateway(paths);
  await withSpinner(`Restoring RELEASE binary -> ${paths.primaryBin}…`, () => installBinary(paths.backupBin, paths), {
    successMessage: 'Restored RELEASE binary',
  });
  fs.rmSync(paths.backupDir, { recursive: true, force: true });
  fs.writeFileSync(paths.modeFile, 'release\n');
  showStatus(paths);
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), { booleanFlags: ['--build'] });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  let cmd = parsed.positionals[0];
  let shouldBuild = parsed.flags.has('--build');
  if (parsed.positionals.length > 1) {
    throw new Error(`Unexpected argument '${parsed.positionals[1]}'.\n${HELP}`);
  }
  const paths = resolveSwitchPaths();

  if (!cmd && !shouldBuild && isInteractiveTTY() && process.stdin.isTTY) {
    await animateBanner('SWITCH', paths.binDir);
    const choice = await promptSelect('Switch opn binary mode:', [
      { value: 'status', label: 'status', hint: 'Show active ~/.operon/bin/opn mode' },
      { value: 'dev-build', label: 'dev --build', hint: 'Build debug CLI and switch' },
      { value: 'dev', label: 'dev', hint: 'Switch to existing debug CLI' },
      { value: 'release', label: 'release', hint: 'Switch to release binary' },
    ]);
    cmd = choice === 'dev-build' ? 'dev' : choice;
    shouldBuild = choice === 'dev-build';
  } else {
    cmd = cmd || 'status';
    badgeHeader('SWITCH', `${cmd} · ${paths.binDir}`);
  }

  if (cmd === 'status') {
    showStatus(paths);
  } else if (cmd === 'dev') {
    await switchToDev(shouldBuild, paths);
  } else if (cmd === 'release' || cmd === 'prod') {
    await switchToRelease(paths);
  } else {
    throw new Error(`Unknown mode '${cmd}'.\n${HELP}`);
  }

  if (isInteractiveTTY()) outroSummary({ ok: 1 });
  return 0;
}

if (isMain(import.meta.url)) {
  main()
    .then((code) => process.exit(code))
    .catch((err) => {
      console.error(`[switch] ${err.message}`);
      process.exit(1);
    });
}
