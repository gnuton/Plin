"""Deferred VPinFE <-> plind bridge contract skeleton.

This module documents the intended event names and interface for the VPinFE
Python extension. It is intentionally NOT a working VPinFE extension: every
hook raises NotImplementedError and must be implemented and validated at
validation gate VG-3 (see README.md). No secrets, tokens, or private keys are
embedded.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Protocol

# Local daemon endpoint contract (architecture §4.4); the session token is
# read at runtime by the real bridge from the 0600 plind state file and is
# never embedded here.
PLIND_RUNTIME_DIR_NAME = "plin"
PLIND_UNIX_SOCKET_NAME = "plind.sock"

# Intended bridge event names (deferred; not wired to VPinFE in this slice).
EVENT_LAUNCH_PREPARE = "plin.launch.prepare"
EVENT_TABLE_ACTIVE = "plin.table.active"
EVENT_FRONTEND_HIDE = "plin.frontend.hide"
EVENT_FRONTEND_RESTORE = "plin.frontend.restore"
EVENT_WRITES_PAUSE = "plin.vpinfe.writes.pause"
EVENT_WRITES_RESUME = "plin.vpinfe.writes.resume"

DEFERRED_MESSAGE = (
    "plin-bridge hooks are deferred to validation gate VG-3; "
    "the walking skeleton does not ship a working VPinFE extension"
)


@dataclass(frozen=True)
class LaunchRequest:
    """Stable VPinFE table ID passed to the external `plin launch` flow."""

    table_id: str


class PlinBridge(Protocol):
    """Interface the future VPinFE extension must provide."""

    def on_launch_prepare(self, request: LaunchRequest) -> None:
        """Pause VPinFE writes and hide/record frontend windows."""
        ...

    def on_table_active(self, request: LaunchRequest) -> None:
        """Record the active stable table ID for diagnostics/UI."""
        ...

    def on_launch_return(self, request: LaunchRequest) -> None:
        """Restore frontend windows, selection, and normal writes."""
        ...


class DeferredPlinBridge:
    """Honest placeholder that fails if called before VG-3 implementation."""

    def on_launch_prepare(self, request: LaunchRequest) -> None:
        raise NotImplementedError(DEFERRED_MESSAGE)

    def on_table_active(self, request: LaunchRequest) -> None:
        raise NotImplementedError(DEFERRED_MESSAGE)

    def on_launch_return(self, request: LaunchRequest) -> None:
        raise NotImplementedError(DEFERRED_MESSAGE)
