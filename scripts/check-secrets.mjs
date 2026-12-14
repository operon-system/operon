import { execFileSync, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const SSOT_DIR = process.env.DATA_DIR?.trim() || path.join(os.homedir(), '.operon');
const TOOLS_DIR = path.join(SSOT_DIR, 'tools', 'gitleaks');
const EXE_NAME = process.platform === 'win32' ? 'gitleaks.exe' : 'gitleaks';

function canConnectLocalProxy() {
  return new Promise((resolve) => {
    const socket = net.createConnection({ host: '127.0.0.1', port: 8118 });
    const done = (ok) => {
      socket.destroy();
      resolve(ok);
    };
    socket.setTimeout(300);
    socket.on('connect', () => done(true));
    socket.on('timeout', () => done(false));
    socket.on('error', () => done(false));
  });
}

export function findGitleaksBinary() {
  const override = process.env.GITLEAKS_BIN?.trim();
  if (override && fs.existsSync(override)) return override;

  const probeCmd = process.platform === 'win32' ? 'where.exe' : 'which';
  const onPath = spawnSync(probeCmd, ['gitleaks'], { encoding: 'utf8', windowsHide: true });
  if (onPath.status === 0) {
    const first = (onPath.stdout ?? '').split(/\r?\n/).find((l) => l.trim());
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
  if (!env.HTTP_PROXY && !env.HTTPS_PROXY && (await canConnectLocalProxy())) {
    env.HTTP_PROXY = 'http://127.0.0.1:8118';
    env.HTTPS_PROXY = 'http://127.0.0.1:8118';
  }

  const pattern = platformAssetPattern();
  console.log(`Downloading gitleaks (${pattern}) to ${TOOLS_DIR}...`);
  const dl = spawnSync(
    'gh',
    ['release', 'download', '--repo', 'gitleaks/gitleaks', '--pattern', pattern, '--dir', TOOLS_DIR, '--clobber'],
    { cwd: ROOT, env, encoding: 'utf8', windowsHide: true },
  );
  if (dl.status !== 0) {
    throw new Error(
      `gitleaks is not installed and automatic download failed:\n${(dl.stderr || dl.stdout || '').trim()}\n` +
        'Install gitleaks manually or ensure `gh` auth + network/tunnel are available.',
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
  const out = execFileSync('git', ['status', '--porcelain', '-z'], { cwd: ROOT, encoding: 'utf8' });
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
  const bin = await ensureGitleaksBinary();

  const historyCode = runGitleaks(bin, ['detect', '--no-banner', '--redact']);
  if (historyCode !== 0) process.exit(historyCode);

  const dirtyFiles = listDirtyFiles();
  if (dirtyFiles.length > 0) {
    const configPath = path.join(ROOT, '.gitleaks.toml');
    const baseArgs = ['dir', '--no-banner', '--redact'];
    if (fs.existsSync(configPath)) baseArgs.push('--config', configPath);

    for (const rel of dirtyFiles) {
      const code = runGitleaks(bin, [...baseArgs, rel]);
      if (code !== 0) process.exit(code);
    }
    console.log(`Scanned ${dirtyFiles.length} dirty working-tree file(s) with gitleaks: clean.`);
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(err.message);
    process.exit(1);
  });
}
