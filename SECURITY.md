# Halowake security policy

## Reporting a possible vulnerability

Use GitHub's [private vulnerability report form](https://github.com/zhkai-ybwn/Halowake/security/advisories/new) when **Report a vulnerability** is available. Only maintainers and invited collaborators should receive the details.

If GitHub does not offer the form, use [New issue](https://github.com/zhkai-ybwn/Halowake/issues/new) only to ask the maintainer to enable private reporting. A suitable public message is “Please enable private vulnerability reporting for Halowake.” Wait for a private channel before sharing any details. Keep findings, reproduction steps and files out of public issues, pull requests and discussions.

In the private report, include the affected version, platform, impact, expected behavior and a minimal example with synthetic data. Remove tokens, private repository URLs, account identifiers, local paths and conversation history. Do not attach signing keys or raw logs.

## Supported versions

Security fixes target the latest stable desktop release and the main development branch. Older versions and prereleases have no separate maintenance branch. Report issues affecting older builds if they may still affect the current release.

## Release controls for maintainers

- Only the repository owner can trigger a release by pushing a `vMAJOR.MINOR.PATCH` tag, or rerun the signing and publication jobs. The tagged commit must be on `main` and match the release notes and package versions. Review the changes before tagging. The workflow checks the tag again before creating the draft and publishing it.
- This personal repository uses owner approval through the tag push. No second reviewer is required. Restrict repository write access and protect the maintainer account. Before adding collaborators, protect `main` and `v*`, restrict the `updater-signing` and `release` environments to version tags, require independent reviews, and scope the updater key to the signing environment.
- The workflow runs CI and builds unsigned packages on Windows, Linux and macOS. Only the signing step receives the updater key. Only the publication job gets write access to release contents. Check the build records and logs if a job fails. The publication job verifies packages and signatures both locally and after downloading the draft. Investigate a failed draft before retrying.
- Enable private vulnerability reporting in the repository security settings and confirm the form is visible to a non-maintainer.
