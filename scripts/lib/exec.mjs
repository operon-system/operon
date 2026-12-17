import { execFileSync, spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath } from 'node:url';

export const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..', '..');
export { delay };

/**
 * Resolve the single source of truth home directory (~/.operon or env override).
 */
export function resolveOperonHome() {
  return (
    process.env.OPERON_HOME?.trim() ||
    process.env.DATA_DIR?.trim() ||
    path.join(os.homedir(), '.operon')
  );
}

/**
 * Run a shell or command asynchronously without blocking the Node event loop.
 */
export function runCmdAsync(cmd, { cwd = ROOT, env, shell = true } = {}) {
  return new Promise((resolve) => {
    const child = spawn(cmd, {
      cwd,
      env: env ? { ...process.env, ...env } : process.env,
      shell,
      stdio: ['ignore', 'pipe', 'pipe'],
      windowsHide: true,
    });
    let stdout = '';
    let stderr = '';
    child.stdout?.on('data', (chunk) => {
      stdout += chunk.toString('utf8');
    });
    child.stderr?.on('data', (chunk) => {
      stderr += chunk.toString('utf8');
    });
    child.on('error', (err) => {
      resolve({ ok: false, code: 1, stdout: '', stderr: err.message, out: err.message });
    });
    child.on('close', (code) => {
      const normalized = code ?? 1;
      resolve({
        ok: normalized === 0,
        code: normalized,
        stdout: stdout.trim(),
        stderr: stderr.trim(),
        out: `${stdout}${stderr}`.trim(),
      });
    });
  });
}

/**
 * Run an executable directly with argument array (no shell quoting hazards).
 */
export function runCmdSync(bin, args = [], { cwd = ROOT, env, inherit = false, shell = false } = {}) {
  const res = spawnSync(bin, args, {
    cwd,
    env: env ? { ...process.env, ...env } : process.env,
    shell,
    encoding: 'utf8',
    stdio: inherit ? 'inherit' : ['ignore', 'pipe', 'pipe'],
    windowsHide: true,
  });
  return {
    ok: res.status === 0,
    status: res.status ?? 1,
    stdout: (res.stdout ?? '').trim(),
    stderr: (res.stderr ?? '').trim(),
  };
}

/**
 * Run git in a target directory and return stdout (or throw on non-zero exit).
 */
export function gitRun(cwd, args, { inherit = false } = {}) {
  const out = execFileSync('git', args, {
    cwd,
    encoding: 'utf8',
    stdio: inherit ? 'inherit' : ['ignore', 'pipe', 'pipe'],
    windowsHide: true,
  });
  return typeof out === 'string' ? out.trim() : '';
}

/**
 * List tracked and untracked (non-ignored) repository files matching filters.
 */
export function gitLsFiles(repoDir, pathFilters = []) {
  const args = ['-C', repoDir, 'ls-files', '-co', '--exclude-standard', '-z'];
  if (pathFilters.length > 0) args.push('--', ...pathFilters);
  return execFileSync('git', args, { encoding: 'utf8', windowsHide: true })
    .split('\0')
    .filter(Boolean);
}

/**
 * Check if the workstation HTTP forwarder proxy is listening locally.
 */
export function hasLocalProxy(port = 8118, host = '127.0.0.1') {
  return new Promise((resolve) => {
    const socket = net.createConnection({ host, port });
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

export function resolveGithubToken() {
  if (process.env.GH_TOKEN || process.env.GITHUB_TOKEN) {
    return (process.env.GH_TOKEN ?? process.env.GITHUB_TOKEN).trim();
  }
  try {
    return execFileSync('gh', ['auth', 'token'], {
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'ignore'],
      windowsHide: true,
    }).trim();
  } catch {
    return '';
  }
}

/**
 * Fetch JSON from GitHub REST API with automatic `gh api` fallback on TLS/proxy inspection errors.
 */
export async function fetchGithubJson(
  endpointOrUrl,
  { optional = false, raw = false, userAgent = 'operon-ops' } = {},
) {
  const endpoint = endpointOrUrl.replace(/^https:\/\/api\.github\.com\//, '');
  const url = `https://api.github.com/${endpoint}`;
  const token = resolveGithubToken();
  const accept = raw ? 'application/vnd.github.raw+json' : 'application/vnd.github+json';

  try {
    const res = await fetch(url, {
      headers: {
        Accept: accept,
        'User-Agent': userAgent,
        ...(token ? { Authorization: `Bearer ${token}` } : {}),
      },
    });
    if (optional && res.status === 404) return null;
    if (!res.ok) throw new Error(`GitHub GET ${endpoint}: ${res.status} ${res.statusText}`);
    return await res.json();
  } catch (err) {
    const tlsOrNetworkErr =
      err instanceof TypeError ||
      ['UNABLE_TO_VERIFY_LEAF_SIGNATURE', 'SELF_SIGNED_CERT_IN_CHAIN', 'CERT_HAS_EXPIRED'].includes(
        err?.cause?.code,
      );
    if (!tlsOrNetworkErr) throw err;

    try {
      const ghArgs = ['api', endpoint, ...(raw ? ['-H', `Accept: ${accept}`] : [])];
      const stdout = execFileSync('gh', ghArgs, {
        encoding: 'utf8',
        stdio: ['ignore', 'pipe', 'pipe'],
        windowsHide: true,
      });
      return JSON.parse(stdout);
    } catch (ghErr) {
      if (optional && String(ghErr?.stderr).includes('404')) return null;
      throw new Error(String(ghErr?.stderr).trim() || err.message);
    }
  }
}

/**
 * Detect whether a local gateway process might be holding locks on Windows/POSIX.
 */
export function isOperonProcessRunning() {
  if (process.platform === 'win32') {
    const ps = runCmdSync('tasklist', ['/NH']);
    const out = ps.stdout.toLowerCase();
    return out.includes('operon.exe') || out.includes('opn.exe');
  }
  return fs.existsSync('/proc') && runCmdSync('pgrep', ['-x', 'opn|operon']).ok;
}
