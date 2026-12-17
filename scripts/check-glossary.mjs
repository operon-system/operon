#!/usr/bin/env node
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';
import {
  badgeHeader,
  isInteractiveTTY,
  isMain,
  outroSummary,
  parseCliArgs,
  stepLine,
  withSpinner,
} from './lib/cli-ui.mjs';
import { ROOT, gitLsFiles } from './lib/exec.mjs';

const HELP = `Usage: node scripts/check-glossary.mjs [-h|--help]`;

function stripCodeBlocksAndLinks(line) {
  return line.replace(/`[^`]*`/g, ' ').replace(/\]\([^)]+\)/g, ']');
}

function scanMarkdown(label, repoDir, files, avoidRegex, preferPairs, errors) {
  if (!avoidRegex) return;
  for (const rel of files) {
    const abs = resolve(repoDir, rel);
    if (!existsSync(abs)) continue;
    let inFence = false;
    const lines = readFileSync(abs, 'utf8').split(/\r?\n/);
    lines.forEach((rawLine, idx) => {
      if (rawLine.trim().startsWith('```')) {
        inFence = !inFence;
        return;
      }
      if (inFence) return;
      const prose = stripCodeBlocksAndLinks(rawLine);
      for (const match of prose.matchAll(avoidRegex)) {
        const word = match[1];
        const hint = preferPairs[word.toLowerCase()];
        const suggestion = hint ? ` (use "${hint}")` : '';
        errors.push(`[writing:${label}] Avoid ornate word "${word}"${suggestion} -> ${rel}:${idx + 1}`);
      }
    });
  }
}

function scanLocaleJsonStrings(obj, pathPrefix, rel, avoidRegex, preferPairs, hits) {
  for (const [key, val] of Object.entries(obj)) {
    const keyPath = pathPrefix ? `${pathPrefix}.${key}` : key;
    if (typeof val === 'string') {
      const text = val.replace(/`[^`]*`/g, ' ');
      for (const match of text.matchAll(avoidRegex)) {
        const word = match[1];
        const hint = preferPairs[word.toLowerCase()];
        const suggestion = hint ? ` (use "${hint}")` : '';
        hits.push(`[writing:locale] Avoid ornate word "${word}"${suggestion} -> console/${rel} (${keyPath})`);
      }
    } else if (val && typeof val === 'object') {
      scanLocaleJsonStrings(val, keyPath, rel, avoidRegex, preferPairs, hits);
    }
  }
}

/**
 * Validate GLOSSARY.json schema and Simple English / domain term rules across docs and locales.
 */
export function runGlossaryCheck(rootDir = ROOT) {
  const glossary = JSON.parse(readFileSync(resolve(rootDir, 'GLOSSARY.json'), 'utf8'));
  const errors = [];

  if (!Array.isArray(glossary.terms) || glossary.terms.length === 0) {
    errors.push('[glossary:schema] GLOSSARY.json must define a non-empty terms[] array.');
  }
  for (const entry of glossary.terms ?? []) {
    if (!entry.id || !entry.term || !entry.definition) {
      errors.push(`[glossary:schema] Term entry missing id/term/definition: ${JSON.stringify(entry)}`);
    }
  }

  const avoidWords = glossary.writingRules?.avoidWords ?? [];
  const preferPairs = glossary.writingRules?.preferPairs ?? {};
  if (!Array.isArray(avoidWords) || avoidWords.length === 0) {
    errors.push('[glossary:schema] GLOSSARY.json must define writingRules.avoidWords.');
  }

  const avoidRegex = avoidWords.length
    ? new RegExp(`\\b(${avoidWords.map((w) => w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')).join('|')})\\b`, 'gi')
    : null;

  const docFiles = [
    'README.md',
    'CONTRIBUTING.md',
    'CONSTRAINTS.md',
    'AGENTS.md',
    ...gitLsFiles(rootDir, ['docs/specs/', 'docs/README.md', 'docs/ASSEMBLY_CHECKLIST.md', 'docs/WORKSPACE_QNA.md', 'docs/QNA.md']),
  ];
  scanMarkdown('docs', rootDir, docFiles, avoidRegex, preferPairs, errors);

  const consoleDir = resolve(rootDir, 'console');
  const localeFiles = existsSync(consoleDir)
    ? gitLsFiles(consoleDir, ['apps/*/src/locales/langs/en-US/*.json', 'packages/locales/src/langs/en-US/*.json']).filter(
        (f) => !f.startsWith('apps/chat/'),
      )
    : [];

  if (avoidRegex) {
    for (const rel of localeFiles) {
      const abs = resolve(consoleDir, rel);
      if (!existsSync(abs)) continue;
      const data = JSON.parse(readFileSync(abs, 'utf8'));
      scanLocaleJsonStrings(data, '', rel, avoidRegex, preferPairs, errors);
    }
  }

  const viBrowserRules = glossary.viWritingRules?.browsers?.avoidRegexes ?? [];
  const viBrowserFile = resolve(consoleDir, 'apps/browsers/src/locales/langs/vi-VN/browsers.json');
  if (viBrowserRules.length > 0 && existsSync(viBrowserFile)) {
    const viData = JSON.parse(readFileSync(viBrowserFile, 'utf8'));
    const viChecks = viBrowserRules.map((rule) => ({
      hint: rule.hint,
      regex: new RegExp(rule.pattern, 'i'),
    }));
    for (const [key, val] of Object.entries(viData)) {
      if (typeof val !== 'string') continue;
      for (const rule of viChecks) {
        if (rule.regex.test(val)) {
          errors.push(
            `[writing:vi-VN] Avoid drifted term matching ${rule.regex} (use "${rule.hint}") -> console/apps/browsers/src/locales/langs/vi-VN/browsers.json (${key})`,
          );
        }
      }
    }
  }

  return {
    errors,
    termsCount: glossary.terms?.length ?? 0,
    docsCount: docFiles.length,
    localeFilesCount: localeFiles.length,
  };
}

async function main() {
  const parsed = parseCliArgs(process.argv.slice(2), { allowPositionals: false });
  if (parsed.help) {
    console.log(HELP);
    return 0;
  }

  if (isInteractiveTTY()) {
    badgeHeader('GLOSSARY', 'Simple English & Domain Terms Check');
  }

  const result = await withSpinner('Scanning GLOSSARY.json, docs, and locales…', () => runGlossaryCheck(), {
    successMessage: 'Glossary & Simple English scan complete',
  });

  if (result.errors.length > 0) {
    if (isInteractiveTTY()) {
      stepLine('FAIL', 'glossary', `${result.errors.length} violation(s) found`);
      outroSummary({ ok: 0, fail: result.errors.length, noteLines: result.errors, noteTitle: 'Violations' });
    } else {
      console.error('Glossary & Simple English check failed:\n');
      for (const err of result.errors) console.error(`  - ${err}`);
    }
    return 1;
  }

  const summary = `${result.termsCount} terms, ${result.docsCount} docs, ${result.localeFilesCount} en-US locale files`;
  if (isInteractiveTTY()) {
    stepLine('OK', 'glossary', summary);
    outroSummary({ ok: 1 });
  } else {
    console.log(`Glossary & Simple English check passed (${summary}).`);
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
