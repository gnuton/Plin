# VPinFE Upstream Pin (Scaffold)

**Status: static pin only — not vendored; integration build deferred to VG-3.**

`upstream.lock` pins the upstream frontend and library manager:

- Project: VPinFE
- Repository: <https://github.com/vpinfe/vpinfe>
- Release: `v3.0.0`, released 2026-12-14
- License: MIT (preserve upstream notice in any downstream fork)
- Downstream target: `https://github.com/gnuton/plin-vpinfe` tag `3.0.0-plin.1`
  (deferred; no downstream fork or patch files exist in this repository yet)

No VPinFE source, Chromium, or community theme/content is vendored here. The
full pinned build with Chromium, minimal patch series, bridge wiring, and
VG-3 navigation/memory/fps validation remain deferred to validation gate VG-3
([docs/03-architecture-decision.md](../../docs/03-architecture-decision.md) §7;
[docs/04-delivery-plan.md](../../docs/04-delivery-plan.md) §3).

See also `frontend/plin-bridge/` for the deferred Python bridge contract and
`frontend/theme-plin/` for the original Plin theme skeleton.
