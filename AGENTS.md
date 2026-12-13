# AGENTS.md — Perfect Voice

Rules of this repository for any agent. Matheus's general rules
(AGENTS.md v0.003) also apply here; this file holds what is specific to
Perfect Voice.

1. Version in the `VERSION` file, starting at 0.001 and rising +0.001
   per delivery. Code, docs, CHANGELOG and artifact name check against
   it; Cargo uses the semver mapping in CONTEXTO.md and the build fails
   on disagreement.
2. Follow the requirements closed in CONTEXTO.md. An improvement that
   changes a decision already made goes back to Matheus for approval,
   with a summary of why first.
3. Never open or commit `.env`, keystores, `.jks`, service accounts or
   personal data. `.gitignore` only with secrets and generated files.
4. Before writing from zero, look for an existing library/repository
   that already does the job (that is how RNNoise, AEC and VB-CABLE were
   chosen).
5. Contract before connecting modules: audio between shell and core is
   48 kHz mono `f32`, 10 ms frames (see CONTEXTO.md).
6. Small files per function. DSP core (`src/dsp/`) is pure logic: no UI,
   no operating system, no network. OOP/traits/generics only with a real
   trigger (2+ implementations, mock in tests, repeated logic).
7. Simple comments in code blocks, in English in code and UI.
8. Fail-fast: validate configuration at construction, never swallow an
   error or let an invalid value reach the business rule.
9. Logic tests for every DSP block, covering happy path, invalid input
   and edges. Screen changes require before/after visual checking on the
   real screen at 100%.
10. One functional slice at a time, validated before the next. Never
    announce as ready what is not implemented and verified (e.g. WASAPI,
    echo, RNNoise and UI only exist when the real test approves them).
11. Do not redistribute the VB-CABLE binary without VB-Audio's written
    permission for VB-CABLE (see CONTEXTO.md).
12. Living docs: a stable change leaves PENDENCIAS, enters CHANGELOG the
    same day and becomes a rule in CONTEXTO if permanent. No PENDENCIAS
    item closes without Matheus's word.
13. Commands for Matheus always in a complete ready-to-paste PowerShell
    block, real values, copy with verification in the same block. He
    commits and pushes.
14. The four documents follow Matheus's documentation skills: read
    `readme_para_ia`, `contexto_projeto_ia`, `pendencias_projeto_ia` and
    `changelog_para_ia` before creating or restructuring README.md,
    CONTEXTO.md, PENDENCIAS.md or CHANGELOG.md. All project documents
    are in English.
