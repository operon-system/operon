#!/usr/bin/env node
import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import {
  badgeHeader,
  isInteractiveTTY,
  isMain,
  outroSummary,
  parseCliArgs,
  stepLine,
  withSpinner,
} from './lib/cli-ui.mjs';
import { ROOT, hasLocalProxy, resolveOperonHome, runCmdSync } from './lib/exec.mjs';

const TOOLS_DIR = path.join(resolveOperonHome(), 'tools', 'gitleaks');
const EXE_NAME = process.platform === 'win32' ? 'gitleaks.exe' : 'gitleaks';
const HELP = `Usage: node scripts/check-secrets.mjs [-h|--help]`;

export function findGitleaksBinary() {
  const override = process.env.GITLEAKS_BIN?.trim();
  if (override && fs.existsSync(override)) return override;

  const probeCmd = process.platform === 'win32' ? 'where.exe' : 'which';
  const onPath = runCmdSync(probeCmd, ['gitleaks']);
  if (onPath.ok) {
    const first = onPath.stdout.split(/\r?\n/).find((l) => l.trim());
    if (first && fs.existsSync(first.trim())) return first.trim();
  }

  const cached = path.join(TOOLS_DIR, EXE_NAME);
  return fs.existsSync(cached) ? cached : null;
}

function platformAssetPattern() {
  if (process.platform === 'win32') return '*_windows_x64.zip';
  if (process.platform === 'darwin') {
    return process.arch === 'arm64' ? '*_darwin_arm64.tar.gz' : '*_darwin_x64.tar.gz';
  }
  return process.arch === 'arm64' ? '*_linux_arm64.tar.gz' : '*_linux_x64.tar.gz';
}

async function ensureGitleaksBinary() {
  const existing = findGitleaksBinary();
  if (existing) return existing;

  fs.mkdirSync(TOOLS_DIR, { recursive: true });
  const env = { ...process.env };
  if (!env.HTTP_PROXY && !env.HTTPS_PROXY && (await hasLocalProxy())) {
    env.HTTP_PROXY = 'http://127.0.0.1:8118';
    env.HTTPS_PROXY = 'http://127.0.0.1:8118';
  }

  const pattern = platformAssetPattern();
  const dl = await withSpinner(`Downloading gitleaks (${pattern}) to ${TOOLS_DIR}…`, () =>
    runCmdSync(
      'gh',
      ['release', 'download', '--repo', 'gitleaks/gitleaks', '--pattern', pattern, '--dir', TOOLS_DIR, '--clobber'],
      { cwd: ROOT, env },
    ),
  );
  if (!dl.ok) {
    throw new Error(
      `gitleaks is not installed and automatic download failed:\n${(dl.stderr || dl.stdout || '').trim()}\n` +
        'Install gitleaks manually or ensure `gh` auth + network are available.',
    );
  }

  const archive = fs.readdirSync(TOOLS_DIR).find((f) => f.endsWith('.zip') || f.endsWith('.tar.gz'));
  if (!archive) throw new Error(`Downloaded gitleaks archive missing in ${TOOLS_DIR}`);
  const archivePath = path.join(TOOLS_DIR, archive);

  if (archive.endsWith('.zip')) {
    execFileSync(
      'powershell',
      ['-NoProfile', '-Command', `Expand-Archive -Path '${archivePath.replaceAll("'", "''")}' -DestinationPath '${TOOLS_DIR.replaceAll("'", "''")}' -Force`],
      { cwd: ROOT, windowsHide: true },
    );
  } else {
    execFileSync('tar', ['-xzf', archivePath, '-C', TOOLS_DIR, EXE_NAME], { cwd: ROOT, windowsHide: true });
  }
  fs.rmSync(archivePath, { force: true });

  const resolved = path.join(TOOLS_DIR, EXE_NAME);
  if (!fs.existsSync(resolved)) throw new Error(`gitleaks binary missing after extraction at ${resolved}`);
  return resolved;
}

function listDirtyFiles() {
  const out = execFileSync('git', ['status', '--porcelain', '-z'], { cwd: ROOT, encoding: 'utf8', windowsHide: true });
  const entries = out.split('\0').filter(Boolean);
  const files = [];
  for (let i = 0; i < entries.length; i += 1) {
    const entry = entries[i];
    const status = entry.slice(0, 2);
    const rel = entry.slice(3).trim();
    if (status[0] === 'R' || status[0] === 'C') i += 1;
    if (status.includes('D') || !rel) continue;
    const full = path.join(ROOT, rel);
    if (fs.existsSync(full) && fs.statSync(full).isFile()) {
      files.push(rel);
    }
  }
  return files;
}

function runGitleaks(bin, args) {
  return spawnSync(bin, args, { cwd: ROOT, stdio: 'inherit', windowsHide: true }).status ?? 1;
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), { allowPositionals: false });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  if (isInteractiveTTY()) {
    badgeHeader('SECRETS', 'Git History & Working Tree Scan');
  }

  const bin = await ensureGitleaksBinary();
  stepLine('INFO', 'gitleaks', bin);

  const historyCode = runGitleaks(bin, ['detect', '--no-banner', '--redact']);
  if (historyCode !== 0) return historyCode;

  const dirtyFiles = listDirtyFiles();
  if (dirtyFiles.length > 0) {
    const configPath = path.join(ROOT, '.gitleaks.toml');
    const baseArgs = ['dir', '--no-banner', '--redact'];
    if (fs.existsSync(configPath)) baseArgs.push('--config', configPath);

    for (const rel of dirtyFiles) {
      const code = runGitleaks(bin, [...baseArgs, rel]);
      if (code !== 0) return code;
    }
    stepLine('OK', 'dirty-files', `Scanned ${dirtyFiles.length} file(s): clean`);
  }

  if (isInteractiveTTY()) {
    outroSummary({ ok: 1 + dirtyFiles.length });
  }
  return 0;
}

if (isMain(import.meta.url)) {
  main()
    .then((code) => process.exit(code))
    .catch((err) => {
      console.error(err.message);
      process.exit(1);
    });
}
