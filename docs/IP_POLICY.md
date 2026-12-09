# Intellectual Property & Asset Policy (`PI-1 .. PI-4`)

This repository is engineered with a strict separation between the **reusable simulation engine** and **table data packages / copyrighted media**.

## Core Requirements

- **PI-1 — Zero Engine Coupling**: The simulation crates (`crates/**`), client renderers (`clients/**`), and calibration/tooling (`tools/**`) MUST NOT embed any third-party intellectual property, trademarked machine names, film/media titles, character names, artwork scans, audio files, or table-specific hardcoded rules. Every mechanism, rule, mode, multiplier, light show, and UI label MUST be loaded dynamically from `TablePackage`.
- **PI-2 — No Protected Assets in Public Repositories**: Copyrighted artwork scans, 3D sculpture meshes/scans, music tracks, voice callouts, video clips, and proprietary machine code/assets MUST NEVER be committed to public version control. Private or user-owned table packages reside outside the public repository.
- **PI-3 — Original Public Showcase Table**: Public demonstrations, automated tests, benchmarks, and web/desktop previews use an original showcase table (`is_showcase: true` in `TableMeta`) with original theme, geometry, rules, textures, and synthesized/CC0 audio.
- **PI-4 — Licensing Gate Before Final Art**: Any commercial or public distribution recreating a third-party licensed machine requires formal licensing agreements with all applicable rights holders prior to investing in final artwork or audio integration.

## Verification Checklist

Before committing changes to `crates/**`, `clients/**`, `tables/**` (public showcase tables), or `docs/**`:
1. Confirm zero third-party commercial table names, characters, movie quotes, or trademarked mechanism names appear in Rust code, TypeScript/GDScript client code, or public assets.
2. Confirm all game rules, timers, multipliers, and light shows execute strictly via `RulesDef` data definitions rather than table-ID branches.
3. Confirm no copyrighted scans, audio samples, or ROM dumps are tracked in Git.
