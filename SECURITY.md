# Security Policy

The Operon team reviews all security reports and fixes confirmed issues.

---

## Supported Versions

We provide security patches for these versions:

| Version | Supported          |
| ------- | ------------------ |
| 0.1.x   | :white_check_mark: |
| < 0.1   | :x:                |

---

## Reporting a Vulnerability

Do not report security vulnerabilities in public GitHub issues, pull requests, or public forums.

Report security vulnerabilities in one of these ways:

1. GitHub Private Security Advisory (Recommended):
   - Go to the Security tab of the repository at [https://github.com/operon-system/operon/security](https://github.com/operon-system/operon/security).
   - Click Report a vulnerability to open a confidential report.

2. Email Disclosure:
   - Send an email to security@tuquet.com with:
     - A description of the vulnerability and affected subsystem (`crates/cli`, `crates/browser`, `console/apps/quiz/supabase`, or `console`).
     - Step-by-step instructions or proof-of-concept (PoC) to reproduce the issue.
     - How an attacker can use the flaw and what it affects.

---

## Response Timeline

- Initial response: We reply within 48 hours after we receive your report.
- Triage and reproduction: We confirm the issue within 5 business days.
- Fix and patch: We agree on a release date with you based on issue severity.
