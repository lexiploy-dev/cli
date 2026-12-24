# Security policy

## Supported versions

Security fixes go into the latest release of the Lexiploy CLI (currently 0.6.x). Releases are cut from `main`;
please update to the newest version (npm, Homebrew, Scoop, Docker, install scripts or `lexiploy-dev/setup`)
before reporting.

| Version | Supported |
|---|---|
| latest minor (0.6.x) | yes |
| older | no |

## Reporting a vulnerability

Please do not open a public issue for security problems. Report them privately:

- GitHub private vulnerability reporting: https://github.com/lexiploy-dev/cli/security/advisories/new
- Email: security@lexiploy.com

Include the CLI version (`lexiploy version`), the operating system, how you installed it, and the commands or
files that reproduce the problem. Never send a real `LEXIPLOY_TOKEN`; a revoked or test token is enough.

## What to expect

- We acknowledge reports within 3 working days.
- We confirm or reject the report and share a plan within 10 working days.
- Fixes ship as a new release with a GitHub security advisory; we credit reporters unless you ask us not to.

Issues in lexiploy.com itself (dashboard, API, CDN) are also welcome at security@lexiploy.com.
