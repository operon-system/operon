import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const HELP = `Usage: node scripts/releases.mjs [--commands] [--tag <tag>] [--next <core|console|all> [--minor|--major] [--push]] [--json] [-h|--help]`;

const readJson = (rel) => JSON.parse(fs.readFileSync(path.join(ROOT, rel), 'utf8'));

export function parseSemver(ver) {
  const m = String(ver).trim().match(/^(\d+)\.(\d+)\.(\d+)(?:-.+)?$/);
  return m ? [Number(m[1]), Number(m[2]), Number(m[3])] : null;
}

export function compareSemverDesc(a, b) {
  const pa = parseSemver(a);
  const pb = parseSemver(b);
  if (!pa || !pb) return 0;
  for (let i = 0; i < 3; i += 1) {
    if (pb[i] !== pa[i]) return pb[i] - pa[i];
  }
  return 0;
}

export function nextTagVersion(tags, prefix, level = 'patch') {
  const versions = tags
    .filter((t) => t.startsWith(prefix))
    .map((t) => t.slice(prefix.length))
    .filter((v) => parseSemver(v));
  versions.sort(compareSemverDesc);
  const latest = versions[0];
  const [maj, min, pat] = latest ? parseSemver(latest) : [0, 0, 0];
  const next =
    level === 'major'
      ? `${maj + 1}.0.0`
      : level === 'minor'
        ? `${maj}.${min + 1}.0`
        : `${maj}.${min}.${pat + 1}`;
  return { latest: latest ? `${prefix}${latest}` : null, next: `${prefix}${next}` };
}

function gitRun(cwd, args, { inherit = false } = {}) {
  return execFileSync('git', args, {
    cwd,
    encoding: 'utf8',
    stdio: inherit ? 'inherit' : ['ignore', 'pipe', 'pipe'],
  });
}

function resolvePushSubcommand(cwd) {
  try {
    gitRun(cwd, ['config', '--get', 'alias.spush']);
    return 'spush';
  } catch {
    return 'push';
  }
}

function ghToken() {
  if (process.env.GH_TOKEN || process.env.GITHUB_TOKEN) return process.env.GH_TOKEN ?? process.env.GITHUB_TOKEN;
  try {
    return execFileSync('gh', ['auth', 'token'], { encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim();
  } catch {
    return '';
  }
}

async function ghJson(endpoint, { optional = false, raw = false } = {}) {
  const token = ghToken();
  const accept = raw ? 'application/vnd.github.raw+json' : 'application/vnd.github+json';
  try {
    const res = await fetch(`https://api.github.com/${endpoint}`, {
      headers: { Accept: accept, 'User-Agent': 'operon-releases', ...(token ? { Authorization: `Bearer ${token}` } : {}) },
    });
    if (optional && res.status === 404) return null;
    if (!res.ok) throw new Error(`GitHub GET ${endpoint}: ${res.status} ${res.statusText}`);
    return await res.json();
  } catch (err) {
    // Fallback to `gh api` when corporate proxy intercepts TLS without system CA.
    if (err instanceof TypeError || err?.cause?.code === 'UNABLE_TO_VERIFY_LEAF_SIGNATURE') {
      try {
        const args = ['api', endpoint, ...(raw ? ['-H', `Accept: ${accept}`] : [])];
        return JSON.parse(execFileSync('gh', args, { encoding: 'utf8', stdio: ['ignore', 'pipe', 'pipe'] }));
      } catch (ghErr) {
        if (optional && String(ghErr?.stderr).includes('404')) return null;
        throw new Error(String(ghErr?.stderr).trim() || err.message);
      }
    }
    throw err;
  }
}

const fmtRelease = (r, latestId) => ({
  tag: r.tag_name,
  date: (r.published_at ?? r.created_at ?? '').slice(0, 10),
  flags: [r.id === latestId && 'latest', r.draft && 'draft', r.prerelease && 'prerelease'].filter(Boolean).join(','),
  assets: r.assets?.length ?? 0,
  url: r.html_url,
});

function printCommands({ repo, stateBranch, cliVersion, consoleVersion, hasLatestCli, cliReleases, desktopReleases, channels, selectedTag }) {
  const base = `https://github.com/${repo}`;
  console.log('\nCommands:');
  if (cliReleases.length > 0 && hasLatestCli) {
    console.log(`  CLI (pwsh):    irm ${base}/releases/latest/download/install.ps1 | iex`);
    console.log(`  CLI (sh):      curl -fsSL ${base}/releases/latest/download/install.sh | sh`);
  }
  for (const ch of ['stable', 'beta', 'nightly']) {
    if (channels[ch]) console.log(`  Desktop ${ch.padEnd(7)}: https://raw.githubusercontent.com/${repo}/${stateBranch}/updates/${ch}/latest.json`);
  }
  if (selectedTag) {
    const match = [...cliReleases, ...desktopReleases].find((r) => r.tag === selectedTag);
    console.log(`  Tag ${selectedTag}: ${match ? match.url : '(not published)'}`);
  }
  console.log(`  Tag CLI:       git tag core-v${cliVersion} && git push origin core-v${cliVersion}`);
  console.log(`  Tag Desktop:   git tag console-v${consoleVersion} && git push origin console-v${consoleVersion}`);
}

async function runNextTag({ target, level, shouldPush, cliReleases, desktopReleases }) {
  if (!['core', 'console', 'all'].includes(target)) {
    throw new Error(`Invalid --next target '${target}' (use core | console | all)`);
  }

  const consoleDir = path.join(ROOT, 'console');
  if (shouldPush) {
    if (gitRun(consoleDir, ['status', '--porcelain']).trim()) {
      throw new Error('console/ has uncommitted changes. Commit before tagging.');
    }
    if (gitRun(ROOT, ['status', '--porcelain']).trim()) {
      throw new Error('operon root has uncommitted changes. Commit before tagging.');
    }
    gitRun(ROOT, ['fetch', '--tags', 'origin'], { inherit: true });
    const consolePush = resolvePushSubcommand(consoleDir);
    const rootPush = resolvePushSubcommand(ROOT);
    if (Number(gitRun(consoleDir, ['rev-list', '--count', 'origin/main..HEAD']).trim() || 0) > 0) {
      console.log(`[release] Pushing console/ -> origin main via git ${consolePush}...`);
      gitRun(consoleDir, [consolePush, 'origin', 'main'], { inherit: true });
    }
    if (Number(gitRun(ROOT, ['rev-list', '--count', 'origin/main..HEAD']).trim() || 0) > 0) {
      console.log(`[release] Pushing operon -> origin main via git ${rootPush}...`);
      gitRun(ROOT, [rootPush, 'origin', 'main'], { inherit: true });
    }
  }

  const localTags = gitRun(ROOT, ['tag', '-l']).trim().split(/\r?\n/).filter(Boolean);
  const allCliTags = [...new Set([...cliReleases.map((r) => r.tag), ...localTags])];
  const allConsoleTags = [...new Set([...desktopReleases.map((r) => r.tag), ...localTags])];

  const plan = [];
  if (target === 'core' || target === 'all') {
    plan.push(nextTagVersion(allCliTags, 'core-v', level));
  }
  if (target === 'console' || target === 'all') {
    plan.push(nextTagVersion(allConsoleTags, 'console-v', level));
  }

  for (const item of plan) {
    console.log(`${item.latest ?? '(none)'} -> ${item.next}`);
    if (shouldPush) {
      if (localTags.includes(item.next)) {
        throw new Error(`Tag '${item.next}' already exists locally`);
      }
      gitRun(ROOT, ['tag', item.next, 'HEAD'], { inherit: true });
      gitRun(ROOT, [resolvePushSubcommand(ROOT), 'origin', item.next], { inherit: true });
    }
  }

  if (!shouldPush) {
    console.log('\nDry run only. Add --push to push main and create/push the tag(s) above.');
  }
}

async function main() {
  const args = process.argv.slice(2);
  if (args.includes('--help') || args.includes('-h')) return console.log(HELP);

  const tagIdx = args.indexOf('--tag');
  const selectedTag = tagIdx >= 0 ? args[tagIdx + 1] : undefined;
  const nextIdx = args.indexOf('--next');
  const nextTarget = nextIdx >= 0 ? args[nextIdx + 1] : undefined;
  const level = args.includes('--major') ? 'major' : args.includes('--minor') ? 'minor' : 'patch';
  const shouldPush = args.includes('--push');
  const cliCargo = fs.readFileSync(path.join(ROOT, 'crates/cli/Cargo.toml'), 'utf8');
  const cliVersion = cliCargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? 'unknown';
  const consoleVersion = readJson('console/release/version.json').version ?? 'unknown';
  const { repository: repo, stateBranch } = readJson('console/release/config.json');

  const [releases, latestCli, registry] = await Promise.all([
    ghJson(`repos/${repo}/releases?per_page=30`),
    ghJson(`repos/${repo}/releases/latest`, { optional: true }),
    ghJson(`repos/${repo}/contents/registry.json?ref=${stateBranch}`, { optional: true, raw: true }),
  ]);

  const cliReleases = releases.filter((r) => r.tag_name.startsWith('core-v')).map((r) => fmtRelease(r, latestCli?.id));
  const desktopReleases = releases.filter((r) => r.tag_name.startsWith('console-v')).map((r) => fmtRelease(r, null));
  const channels = registry?.channels ?? {};

  if (nextTarget) {
    await runNextTag({ target: nextTarget, level, shouldPush, cliReleases, desktopReleases });
    return;
  }

  if (args.includes('--json')) {
    return console.log(JSON.stringify({ repo, stateBranch, cliVersion, consoleVersion, channels, cliReleases, desktopReleases }, null, 2));
  }

  console.log(`${repo} — local: CLI ${cliVersion}, Desktop ${consoleVersion}`);
  console.log(`${'CLI (core-v*):'.padEnd(22)}${cliReleases.length ? '' : '(none)'}`);
  for (const r of cliReleases.slice(0, 8)) console.log(`  ${r.tag.padEnd(24)} ${r.date}  assets=${r.assets}${r.flags ? ` [${r.flags}]` : ''}`);

  const activeCh = ['stable', 'beta', 'nightly'].filter((c) => channels[c]).map((c) => `${c}=${channels[c].tag}`);
  const desktopInfo = activeCh.length ? activeCh.join(' | ') : (desktopReleases.length ? '' : '(none)');
  console.log(`${'Desktop (console-v*):'.padEnd(22)}${desktopInfo}`);
  for (const r of desktopReleases.slice(0, 8)) console.log(`  ${r.tag.padEnd(24)} ${r.date}  assets=${r.assets}${r.flags ? ` [${r.flags}]` : ''}`);

  if (args.includes('--commands') || selectedTag) {
    printCommands({ repo, stateBranch, cliVersion, consoleVersion, hasLatestCli: Boolean(latestCli), cliReleases, desktopReleases, channels, selectedTag });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((err) => {
    console.error(err.message);
    process.exit(1);
  });
}
