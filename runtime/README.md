# Plin Runtime Build Scaffold

**Status: static scaffold only — NOT YET VERIFIED; real VPX build deferred to
validation gate VG-1.**

This directory is the walking-skeleton boundary for the pinned native Visual
Pinball X 10.9-line runtime. It intentionally does **not** build, ship, or
claim a working `VPinballX_BGFX` binary or plugins. The real build, glibc 2.35
portability gate, plugin load verification, and runtime SBOM/signature manifest
remain deferred to VG-1 ([docs/03-architecture-decision.md](../docs/03-architecture-decision.md)
§6, §12; [docs/04-delivery-plan.md](../docs/04-delivery-plan.md) §3).

## Files

- `Containerfile` — Ubuntu 22.04 / glibc 2.35 build-environment scaffold with
  toolchain arguments and the pinned upstream tag
  `v10.9.0-7328-01908a0fb` / short commit `01908a0fb` from the architecture
  record. The full 40-character commit SHA and base image digest are
  deliberately unset placeholders to be locked from VG-1 evidence; the
  Containerfile fails early rather than inventing them.
- `versions.lock` — machine-readable scaffold pinning the upstream repository,
  tag, short commit, glibc floor `2.35`, adapter `vpx109`, expected 17 plugin
  directories from the 10.9 bundle, and explicit `pending-VG-1` fields for the
  full commit, digests, toolchain, and real ELF audit.
- `scripts/audit-elf.sh` — executable ELF symbol-version audit helper. It reads
  `objdump -T` (or `readelf --dyn-syms --wide`) for required `GLIBC_*` and
  `GLIBCXX_*` versions and fails clearly when they exceed configurable limits
  (defaults: glibc `2.35`, GLIBCXX `3.4.30`). CI tests its parsing/comparison
  logic with a stub `objdump` and synthetic ELF fixtures in
  `scripts/ci/test-scripts.sh`; **no real VPX binary is built or audited in
  this slice**.

## Expected plugin directories (from 10.9 bundle research)

`alphadmd`, `altsound`, `b2s`, `dmdutil`, `dof`, `flexdmd`, `helloscript`,
`helloworld`, `inspector`, `nixie`, `pinmame`, `pup`, `remote-control`,
`serum`, `upscaledmd`, `vni`, `wmp`.

## What VG-1 must add before any runtime artifact is claimed

1. Lock the full upstream commit SHA matching `v10.9.0-7328-01908a0fb` and the
   source archive/dependency digests.
2. Pin the Ubuntu 22.04 base image digest and exact compiler/CMake/Ninja
   toolchain package versions.
3. Build VPX and all required plugins from the pinned source with bundled or
   statically linked C++ runtime; do not ship a third-party fork binary.
4. Run `runtime/scripts/audit-elf.sh` on the real `VPinballX_BGFX` and plugin
   ELFs; enforce max `GLIBC_* <= 2.35` and no unresolved host `GLIBCXX`.
5. Verify plugin loading, test-table launch, `-Ini`/`-TableIni` semantics,
   reproducibility hash, and runtime SBOM/notices/signature manifest.

No real VPX build is run in CI in the walking skeleton.
