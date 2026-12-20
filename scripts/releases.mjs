#!/usr/bin/env node
import fs from 'node:fs';
import path from 'node:path';
import { note } from '@clack/prompts';
import {
  badgeHeader,
  isInteractiveTTY,
  isMain,
  outroSummary,
  palette,
  parseCliArgs,
  renderTable,
  stepLine,
  withSpinner,
} from './lib/cli-ui.mjs';
import { ROOT, fetchGithubJson, gitRun } from './lib/exec.mjs';

const HELP = `Usage: node scripts/releases.mjs [--commands] [--tag <tag>] [--next <cli|console|all> [--minor|--major] [--push]] [--json] [-h|--help]`;

const OPERON_REPO = 'operon-system/operon';

// Releases are self-hosted: CLI artifacts in the operon repo, Console/Desktop
// artifacts (and the release-state branch) in the console repo.
const RELEASE_STREAMS = {
  cli: { prefix: 'cli-v', label: 'Operon CLI', repo: OPERON_REPO },
  console: { prefix: 'console-v', label: 'Console', repo: null },
};

function streamDir(key) {
  return key === 'console' ? path.join(ROOT, 'console') : ROOT;
}

function streamRepo(key) {
  if (RELEASE_STREAMS[key].repo) return RELEASE_STREAMS[key].repo;
  return readJson('console/release/config.json').repository;
}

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

function resolvePushSubcommand(cwd) {
  try {
    gitRun(cwd, ['config', '--get', 'alias.spush']);
    return 'spush';
  } catch {
    return 'push';
  }
}

const fmtRelease = (r, latestId) => ({
  tag: r.tag_name,
  date: (r.published_at ?? r.created_at ?? '').slice(0, 10),
  flags: [r.id === latestId && 'latest', r.draft && 'draft', r.prerelease && 'prerelease'].filter(Boolean).join(','),
  assets: r.assets?.length ?? 0,
  url: r.html_url,
});

export function parseGitlinkSha(treeEntry) {
  return treeEntry.match(/\b([0-9a-f]{40})\b/)?.[1] ?? null;
}

export function assertSubmoduleGitlinkSynced(consoleDir, rootDir = ROOT) {
  if (!fs.existsSync(consoleDir)) return;
  const consoleHead = gitRun(consoleDir, ['rev-parse', 'HEAD']);
  const rootGitlink = parseGitlinkSha(gitRun(rootDir, ['ls-tree', 'HEAD', 'console']));
  if (rootGitlink && rootGitlink !== consoleHead) {
    throw new Error(
      `console/ HEAD (${consoleHead.slice(0, 7)}) is not committed in operon HEAD (${rootGitlink.slice(0, 7)}). Run \`git add console && git commit --no-verify\` in operon before tagging.`,
    );
  }
}

export function assertPlanTagsFree(plan, localTags, checkRemoteExists) {
  for (const item of plan) {
    if (localTags.includes(item.next)) {
      throw new Error(`Tag '${item.next}' already exists locally.`);
    }
    if (checkRemoteExists?.(item.next)) {
      throw new Error(`Tag '${item.next}' already exists on origin.`);
    }
  }
}

function resolveBranchOrDetachedPushRef(cwd) {
  try {
    gitRun(cwd, ['symbolic-ref', '--short', '-q', 'HEAD']);
    return 'main';
  } catch {
    return 'HEAD:refs/heads/main';
  }
}

function printCommands({ consoleRepo, stateBranch, cliVersion, consoleVersion, hasLatestCli, cliReleases, desktopReleases, channels, selectedTag }) {
  const cliBase = `https://github.com/${OPERON_REPO}`;
  const consoleBase = `https://github.com/${consoleRepo}`;
  const lines = [];
  if (cliReleases.length > 0 && hasLatestCli) {
    lines.push(`CLI (pwsh):      irm ${cliBase}/releases/latest/download/install.ps1 | iex`);
    lines.push(`CLI (sh):        curl -fsSL ${cliBase}/releases/latest/download/install.sh | sh`);
  }
  for (const ch of ['stable', 'beta', 'nightly']) {
    if (channels[ch]) {
      lines.push(`Desktop ${ch.padEnd(7)}: https://raw.githubusercontent.com/${consoleRepo}/${stateBranch}/updates/${ch}/latest.json`);
    }
  }
  if (selectedTag) {
    const match = [...cliReleases, ...desktopReleases].find((r) => r.tag === selectedTag);
    lines.push(`Tag ${selectedTag}: ${match ? match.url : '(not published)'}`);
  }
  lines.push(`Tag CLI:         git tag cli-v${cliVersion} && git push origin cli-v${cliVersion}`);
  lines.push(`Tag Desktop:     git -C console tag console-v${consoleVersion} && git -C console push origin console-v${consoleVersion}`);
  lines.push(`Releases:        ${cliBase}/releases · ${consoleBase}/releases`);

  if (isInteractiveTTY()) {
    note(lines.join('\n'), 'Install & Tag Commands');
  } else {
    console.log('\nCommands:');
    for (const line of lines) console.log(`  ${line}`);
  }
}

async function runNextTag({ target, level, shouldPush, streamReleases }) {
  const normalizedTarget = target === 'core' ? 'cli' : target;
  const validTargets = [...Object.keys(RELEASE_STREAMS), 'all'];
  if (!validTargets.includes(normalizedTarget)) {
    throw new Error(`Invalid --next target '${target}' (use ${validTargets.join(' | ')})`);
  }
  const targetKeys = normalizedTarget === 'all' ? Object.keys(RELEASE_STREAMS) : [normalizedTarget];
  const dirs = [...new Set(targetKeys.map(streamDir))];

  if (shouldPush) {
    for (const dir of dirs) {
      if (gitRun(dir, ['status', '--porcelain'])) {
        throw new Error(`${dir === ROOT ? 'operon root' : 'console/'} has uncommitted changes. Commit before tagging.`);
      }
    }

    stepLine('INFO', 'git', 'Fetching tags & pushing main branches if ahead…');
    for (const dir of dirs) {
      gitRun(dir, ['fetch', '--tags', 'origin'], { inherit: true });
      const pushCmd = resolvePushSubcommand(dir);
      if (Number(gitRun(dir, ['rev-list', '--count', 'origin/main..HEAD']) || 0) > 0) {
        gitRun(dir, [pushCmd, 'origin', resolveBranchOrDetachedPushRef(dir)], { inherit: true });
      }
    }
  }

  const localTagsCache = new Map();
  const localTagsIn = (dir) => {
    if (!localTagsCache.has(dir)) {
      localTagsCache.set(dir, gitRun(dir, ['tag', '-l']).split(/\r?\n/).filter(Boolean));
    }
    return localTagsCache.get(dir);
  };
  const plan = targetKeys.map((key) => {
    const dir = streamDir(key);
    const knownTags = [...new Set([...streamReleases[key].map((r) => r.tag), ...localTagsIn(dir)])];
    return { key, dir, repo: streamRepo(key), ...nextTagVersion(knownTags, RELEASE_STREAMS[key].prefix, level) };
  });

  // Atomic preflight: verify every planned tag is unused locally & remotely in its own repo before creating any tag.
  for (const item of plan) {
    assertPlanTagsFree(
      [item],
      localTagsIn(item.dir),
      shouldPush ? (tag) => Boolean(gitRun(item.dir, ['ls-remote', '--tags', 'origin', `refs/tags/${tag}`])) : null,
    );
  }

  for (const item of plan) {
    stepLine(shouldPush ? 'OK' : 'INFO', item.next, `from ${item.latest ?? '(none)'} · ${item.repo}`);
  }

  if (!shouldPush) {
    if (isInteractiveTTY()) {
      outroSummary({
        ok: plan.length,
        noteLines: ['Dry run only. Add --push to push main and create/push the tag(s) above.'],
        noteTitle: 'Release Tag Plan',
      });
    } else {
      console.log('\nDry run only. Add --push to push main and create/push the tag(s) above.');
    }
    return;
  }

  for (const item of plan) {
    stepLine('INFO', 'tag', `Creating and pushing ${item.next} in ${item.repo}…`);
    const pushCmd = resolvePushSubcommand(item.dir);
    gitRun(item.dir, ['tag', item.next, 'HEAD'], { inherit: true });
    gitRun(item.dir, [pushCmd, 'origin', item.next], { inherit: true });
  }
  outroSummary({ ok: plan.length, noteLines: plan.map((p) => `Pushed ${p.next}`), noteTitle: 'Published Tags' });
}

function renderReleaseList(title, items) {
  if (items.length === 0) {
    stepLine('INFO', title, '(none)');
    return;
  }
  if (!isInteractiveTTY()) {
    console.log(title);
    for (const r of items.slice(0, 8)) {
      console.log(`  ${r.tag.padEnd(24)} ${r.date}  assets=${r.assets}${r.flags ? ` [${r.flags}]` : ''}`);
    }
    return;
  }
  stepLine('INFO', title, `${items.length} recent`);
  console.log(
    renderTable(
      ['Tag', 'Date', 'Assets', 'Flags'],
      items.slice(0, 8).map((r) => [
        palette.bold(r.tag),
        palette.dim(r.date),
        String(r.assets),
        r.flags ? palette.cyan(r.flags) : palette.dim('-'),
      ]),
    ),
  );
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), {
    booleanFlags: ['--commands', '--minor', '--major', '--push', '--json'],
    valueFlags: ['--tag', '--next'],
    allowPositionals: false,
  });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  const selectedTag = parsed.values['--tag'];
  const nextTarget = parsed.values['--next'];
  const level = parsed.flags.has('--major') ? 'major' : parsed.flags.has('--minor') ? 'minor' : 'patch';
  const shouldPush = parsed.flags.has('--push');
  const isJson = parsed.flags.has('--json');

  const cliCargo = fs.readFileSync(path.join(ROOT, 'crates/cli/Cargo.toml'), 'utf8');
  const cliVersion = cliCargo.match(/^version\s*=\s*"([^"]+)"/m)?.[1] ?? 'unknown';
  const consoleVersion = readJson('console/release/version.json').version ?? 'unknown';
  const { repository: consoleRepo, stateBranch } = readJson('console/release/config.json');

  if (!isJson) {
    badgeHeader('RELEASES', `CLI ${cliVersion} (${OPERON_REPO}) · Console ${consoleVersion} (${consoleRepo})`);
  }

  const [cliRepoReleases, consoleRepoReleases, latestCli, registry] = await withSpinner(
    `Fetching releases from ${OPERON_REPO} and ${consoleRepo}…`,
    () =>
      Promise.all([
        fetchGithubJson(`repos/${OPERON_REPO}/releases?per_page=30`, { userAgent: 'operon-releases' }),
        fetchGithubJson(`repos/${consoleRepo}/releases?per_page=30`, { userAgent: 'operon-releases' }),
        fetchGithubJson(`repos/${OPERON_REPO}/releases/latest`, { optional: true, userAgent: 'operon-releases' }),
        fetchGithubJson(`repos/${consoleRepo}/contents/registry.json?ref=${stateBranch}`, {
          optional: true,
          raw: true,
          userAgent: 'operon-releases',
        }),
      ]),
    { silent: isJson, successMessage: 'Loaded GitHub releases' },
  );

  const streamReleases = {
    cli: cliRepoReleases
      .filter((r) => r.tag_name.startsWith(RELEASE_STREAMS.cli.prefix))
      .map((r) => fmtRelease(r, latestCli?.id)),
    console: consoleRepoReleases
      .filter((r) => r.tag_name.startsWith(RELEASE_STREAMS.console.prefix))
      .map((r) => fmtRelease(r, null)),
  };
  const { cli: cliReleases, console: desktopReleases } = streamReleases;
  const channels = registry?.channels ?? {};

  if (nextTarget) {
    await runNextTag({ target: nextTarget, level, shouldPush, streamReleases });
    return 0;
  }

  if (isJson) {
    console.log(JSON.stringify({ cliRepo: OPERON_REPO, consoleRepo, stateBranch, cliVersion, consoleVersion, channels, cliReleases, desktopReleases }, null, 2));
    return 0;
  }

  renderReleaseList('Operon CLI (cli-v*)', cliReleases);
  const activeCh = ['stable', 'beta', 'nightly'].filter((c) => channels[c]).map((c) => `${c}=${channels[c].tag}`);
  renderReleaseList(activeCh.length ? `Console (${activeCh.join(' | ')})` : 'Console (console-v*)', desktopReleases);

  if (parsed.flags.has('--commands') || selectedTag) {
    printCommands({ consoleRepo, stateBranch, cliVersion, consoleVersion, hasLatestCli: Boolean(latestCli), cliReleases, desktopReleases, channels, selectedTag });
  }
  if (isInteractiveTTY()) {
    outroSummary({ ok: cliReleases.length + desktopReleases.length });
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
