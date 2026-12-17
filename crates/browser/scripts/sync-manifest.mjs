#!/usr/bin/env node

/**
 * Browser - Upstream Release Watcher & Manifest Sync
 *
 * Polls https://github.com/adryfish/fingerprint-chromium/releases
 * and synchronizes release metadata into manifest.json while preserving
 * curated statuses (recommended, buggy, notes) and sha256 checksums.
 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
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
} from '../../../scripts/lib/cli-ui.mjs';
import { fetchGithubJson } from '../../../scripts/lib/exec.mjs';

const __filename = fileURLToPath(import.meta.url);
const MANIFEST_PATH = path.resolve(path.dirname(__filename), '..', 'manifest.json');
const UPSTREAM_REPO = 'adryfish/fingerprint-chromium';
const HELP = `Usage: node crates/browser/scripts/sync-manifest.mjs [--dry-run] [--json] [-h|--help]`;

function extractPlatforms(assets = []) {
  const platforms = {};
  for (const asset of assets) {
    const name = asset.name;
    if (name.endsWith('_windows_x64.zip') || name.includes('win64') || name.includes('windows_x64.zip')) {
      platforms.win64 = { asset_name: name, url: asset.browser_download_url, size: asset.size };
    } else if (name.endsWith('_linux.tar.xz') || name.endsWith('linux_x64.tar.xz')) {
      platforms.linux64 = { asset_name: name, url: asset.browser_download_url, size: asset.size };
    } else if (name.endsWith('_macos.dmg') || name.includes('macos')) {
      platforms['mac-x64'] = { asset_name: name, url: asset.browser_download_url, size: asset.size };
    }
  }
  return platforms;
}

export function mergeUpstreamReleases(currentManifest, upstreamReleases) {
  const existingMap = new Map(currentManifest.releases.map((rel) => [rel.version, rel]));
  const updatedReleases = [];
  const discovered = [];

  for (const up of upstreamReleases) {
    const tag = up.tag_name.replace(/^v/, '');
    const existing = existingMap.get(tag);
    const platforms = extractPlatforms(up.assets);

    if (existing) {
      const mergedPlatforms = { ...existing.platforms, ...platforms };
      for (const [pk, pv] of Object.entries(existing.platforms || {})) {
        if (pv.sha256 && mergedPlatforms[pk]) {
          mergedPlatforms[pk].sha256 = pv.sha256;
        }
      }
      updatedReleases.push({
        ...existing,
        published_at: up.published_at || existing.published_at,
        platforms: mergedPlatforms,
      });
    } else {
      discovered.push(tag);
      updatedReleases.push({
        version: tag,
        tag,
        channel: 'latest',
        status: 'unverified',
        notes: `Newly discovered upstream release ${tag}. Under evaluation by team.`,
        published_at: up.published_at,
        platforms,
      });
    }
  }

  for (const rel of currentManifest.releases) {
    if (!updatedReleases.some((r) => r.version === rel.version)) {
      updatedReleases.push(rel);
    }
  }

  const nextManifest = {
    ...currentManifest,
    channels: { ...currentManifest.channels },
    releases: updatedReleases,
  };
  const latestRelease = updatedReleases[0];
  let channelChanged = false;
  if (latestRelease && latestRelease.version !== nextManifest.channels.latest) {
    nextManifest.channels.latest = latestRelease.version;
    channelChanged = true;
  }

  return { nextManifest, discovered, channelChanged };
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), {
    booleanFlags: ['--dry-run', '--json'],
    allowPositionals: false,
  });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  if (!fs.existsSync(MANIFEST_PATH)) {
    throw new Error(`Manifest not found at ${MANIFEST_PATH}`);
  }

  const isDryRun = parsed.flags.has('--dry-run');
  const isJson = parsed.flags.has('--json');
  const currentManifest = JSON.parse(fs.readFileSync(MANIFEST_PATH, 'utf-8'));

  if (!isJson) {
    badgeHeader('SYNC MANIFEST', `${UPSTREAM_REPO} · ${currentManifest.releases.length} existing`);
  }

  const upstreamReleases = await withSpinner(
    `Fetching releases from ${UPSTREAM_REPO}…`,
    () => fetchGithubJson(`repos/${UPSTREAM_REPO}/releases?per_page=15`, { userAgent: 'Operon-Release-Watcher/1.0' }),
    { silent: isJson, successMessage: (list) => `Discovered ${list.length} upstream releases` },
  );

  const { nextManifest, discovered, channelChanged } = mergeUpstreamReleases(currentManifest, upstreamReleases);
  const hasChanges = discovered.length > 0 || channelChanged;

  if (!isDryRun) {
    fs.writeFileSync(MANIFEST_PATH, `${JSON.stringify(nextManifest, null, 2)}\n`, 'utf-8');
  }

  if (isJson) {
    console.log(
      JSON.stringify(
        {
          dryRun: isDryRun,
          existing: currentManifest.releases.length,
          total: nextManifest.releases.length,
          latestChannel: nextManifest.channels.latest,
          discovered,
          channelChanged,
        },
        null,
        2,
      ),
    );
    return 0;
  }

  if (discovered.length > 0) {
    console.log(
      renderTable(
        ['New Version', 'Channel', 'Status'],
        discovered.map((tag) => [palette.cyan(`v${tag}`), 'latest', palette.amber('unverified')]),
      ),
    );
  }
  stepLine(
    'OK',
    isDryRun ? 'dry-run' : 'manifest',
    `${nextManifest.releases.length} total · latest=${nextManifest.channels.latest}${hasChanges ? ` · +${discovered.length} new` : ' · up to date'}`,
  );
  if (isInteractiveTTY()) {
    outroSummary({ ok: 1 });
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
