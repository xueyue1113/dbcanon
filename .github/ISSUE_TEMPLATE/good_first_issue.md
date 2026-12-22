---
name: Good First Issue
about: Scoped, well-defined starter task for first-time dbcanon contributors
title: "[Good First Issue]: "
labels: good first issue, help wanted
assignees: ''
---

## Goal

Describe the self-contained improvement (e.g., new locale PII detector rule, CI template, contract field, or UI polish).

## Relevant Files

- `crates/...`
- `apps/desktop/src/...`

## Acceptance Criteria

- [ ] Implementation follows read-only, low-memory, and zero-comment guardrails
- [ ] Unit tests cover both happy path and edge cases using synthetic data only
- [ ] `node tests/architecture/no-comments.test.mjs` passes
- [ ] `cargo test --workspace --all-features` passes

## Getting Started

See [CONTRIBUTING.md](../../CONTRIBUTING.md) for local setup and verification commands. Comment on this issue to claim it or ask questions.
