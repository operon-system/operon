#!/usr/bin/env node

import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';
import { resolve } from 'node:path';

const rootDir = resolve(import.meta.dirname, '..');
const glossary = JSON.parse(readFileSync(resolve(rootDir, 'GLOSSARY.json'), 'utf8'));

const errors = [];

// 1. Validate GLOSSARY.json core structure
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

function gitFiles(repoDir, pathFilters) {
  return execFileSync('git', ['-C', repoDir, 'ls-files', '-co', '--exclude-standard', '--', ...pathFilters], { encoding: 'utf8' })
    .trim()
    .split(/\r?\n/)
    .filter(Boolean);
}

function formatSuggestion(word) {
  const hint = preferPairs[word.toLowerCase()];
  return hint ? ` (use "${hint}")` : '';
}

function stripCodeBlocksAndLinks(line) {
  return line.replace(/`[^`]*`/g, ' ').replace(/\]\([^)]+\)/g, ']');
}

function scanMarkdown(label, repoDir, files) {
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
        errors.push(`[writing:${label}] Avoid ornate word "${word}"${formatSuggestion(word)} -> ${rel}:${idx + 1}`);
      }
    });
  }
}

function scanLocaleJsonStrings(obj, pathPrefix, rel, hits) {
  for (const [key, val] of Object.entries(obj)) {
    const keyPath = pathPrefix ? `${pathPrefix}.${key}` : key;
    if (typeof val === 'string') {
      const text = val.replace(/`[^`]*`/g, ' ');
      for (const match of text.matchAll(avoidRegex)) {
        const word = match[1];
        hits.push(`[writing:locale] Avoid ornate word "${word}"${formatSuggestion(word)} -> console/${rel} (${keyPath})`);
      }
    } else if (val && typeof val === 'object') {
      scanLocaleJsonStrings(val, keyPath, rel, hits);
    }
  }
}

// 2. Scan project markdown & specs for Simple English compliance
const docFiles = [
  'README.md',
  'CONTRIBUTING.md',
  'CONSTRAINTS.md',
  'AGENTS.md',
  ...gitFiles(rootDir, ['docs/specs/', 'docs/README.md', 'docs/ASSEMBLY_CHECKLIST.md', 'docs/WORKSPACE_QNA.md', 'docs/QNA.md']),
];
scanMarkdown('docs', rootDir, docFiles);

// 3. Scan English UI/business locales (skipping apps/chat until active)
const consoleDir = resolve(rootDir, 'console');
const localeFiles = gitFiles(consoleDir, ['apps/*/src/locales/langs/en-US/*.json', 'packages/locales/src/langs/en-US/*.json'])
  .filter((f) => !f.startsWith('apps/chat/'));

if (avoidRegex) {
  for (const rel of localeFiles) {
    const abs = resolve(consoleDir, rel);
    if (!existsSync(abs)) continue;
    const data = JSON.parse(readFileSync(abs, 'utf8'));
    scanLocaleJsonStrings(data, '', rel, errors);
  }
}

// 4. Check domain-specific Vietnamese locale consistency rules declared in GLOSSARY.json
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
        errors.push(`[writing:vi-VN] Avoid drifted term matching ${rule.regex} (use "${rule.hint}") -> console/apps/browsers/src/locales/langs/vi-VN/browsers.json (${key})`);
      }
    }
  }
}

if (errors.length > 0) {
  console.error('Glossary & Simple English check failed:\n');
  for (const err of errors) {
    console.error(`  - ${err}`);
  }
  process.exit(1);
}

console.log(
  `Glossary & Simple English check passed (${glossary.terms.length} terms, ${docFiles.length} docs, ${localeFiles.length} en-US locale files).`,
);
