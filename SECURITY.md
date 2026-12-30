# Halowake security policy

## Reporting a possible vulnerability

Use GitHub's [private vulnerability report form](https://github.com/zhkai-ybwn/Halowake/security/advisories/new) when **Report a vulnerability** is available. Only maintainers and invited collaborators should receive the details.

If GitHub does not offer the form, use [New issue](https://github.com/zhkai-ybwn/Halowake/issues/new) only to ask the maintainer to enable private reporting. A suitable public message is “Please enable private vulnerability reporting for Halowake.” Wait for a private channel before sharing any details. Keep findings, reproduction steps and files out of public issues, pull requests and discussions.

In the private report, include the affected version, platform, impact, expected behavior and a minimal example with synthetic data. Remove tokens, private repository URLs, account identifiers, local paths and conversation history. Do not attach signing keys or raw logs.

## Supported versions

Security fixes target the latest stable desktop release and the main development branch. Older versions and prereleases have no separate maintenance branch. Report issues affecting older builds if they may still affect the current release.

## Release controls for maintainers

- Protect `main` and version tags matching `v*` with repository rulesets. Require reviewed changes and passing CI. Restrict tag creation to release maintainers and block tag updates and deletion. Verify the tagged commit is the reviewed commit.
- Create the `updater-signing` and `release` environments before enabling releases. Use selected branches and tags with only the `v*` tag rule, require independent approval and disable self-review. The workflow checks ref protection, ancestry on `main`, custom deployment restrictions and reviewer settings before building. Review the actual rule patterns and users separately. Keep the updater key and its password exclusively in `updater-signing`. Remove repository-wide copies through the repository administrator.
- Before approving signing, compare the commit and package checksums in each unsigned artifact's `build.json` with the workflow run. Before approving publication, inspect all platform results. A failed check leaves publication blocked. Investigate the draft and run before retrying.
- Enable private vulnerability reporting in the repository security settings and confirm the form is visible to a non-maintainer.
