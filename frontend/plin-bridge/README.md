# plin-bridge Skeleton (VPinFE Extension Contract)

**Status: interface skeleton only — deferred to VG-3. This is not a working
VPinFE extension and does not modify VPinFE or the library.**

`plin_bridge_contract.py` documents the minimal event/launch boundary between
VPinFE 3.0.0 and `plind`/`plin`. It defines constants, a launch request
dataclass, and a protocol/stub whose hooks raise `NotImplementedError` with a
clear deferred message. No secrets, tokens, or production keys are embedded.

Planned boundary (from [docs/03-architecture-decision.md](../../docs/03-architecture-decision.md)
§4.2 and §7):

- Register external launch command `plin launch --table-id <id>` (or the API
  equivalent) with VPinFE.
- On plind launch events, ask VPinFE to hide/minimize frontend windows before
  table play and restore them plus selection on return.
- Pause VPinFE Manager/VPX/compositor/admin writes during launch.
- Expose the active stable table ID; VPinFE remains the sole writer of `.info`
  `Info`/`User` fields and the table library manifest. Plin never writes
  `.info`.
- Communicate over `plind`'s local API / Unix socket
  (`$XDG_RUNTIME_DIR/plin/plind.sock`) with per-session authorization; no LAN
  exposure or embedded credentials.

Real VPinFE extension packaging, hook wiring, patch validation, and launch
tests are deferred to VG-3. This directory intentionally vendors no VPinFE code
and no Chromium.
