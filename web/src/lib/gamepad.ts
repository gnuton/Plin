// Gamepad API navigation helper with injectable polling/scheduling for tests.
// Uses standard Gamepad mapping: left stick axes 0/1, D-pad buttons 12-15,
// A/Cross button 0 activates, B/Circle button 1 clears focus/back.

export type Direction = 'up' | 'down' | 'left' | 'right';

export interface GamepadButtonLike {
  pressed?: boolean;
  value?: number;
}

export interface GamepadLike {
  axes?: ArrayLike<number>;
  buttons?: ArrayLike<GamepadButtonLike | undefined | null>;
  connected?: boolean;
}

export interface GamepadSnapshot {
  connected: boolean;
  connectedCount: number;
  direction: Direction | null;
  activate: boolean;
  back: boolean;
}

export interface NavigatorState {
  heldDirection: Direction | null;
  nextRepeatAt: number;
  activateDown: boolean;
  backDown: boolean;
}

export type NavigationAction =
  | { type: 'move'; direction: Direction }
  | { type: 'activate' }
  | { type: 'back' };

export interface RepeatOptions {
  deadzone?: number;
  repeatDelayMs?: number;
  repeatIntervalMs?: number;
}

export interface StepResult {
  state: NavigatorState;
  actions: NavigationAction[];
}

export const DEFAULT_DEADZONE = 0.55;
export const DEFAULT_REPEAT_DELAY_MS = 350;
export const DEFAULT_REPEAT_INTERVAL_MS = 140;
export const DEFAULT_POLL_INTERVAL_MS = 50;

export function initialNavigatorState(): NavigatorState {
  return {
    heldDirection: null,
    nextRepeatAt: 0,
    activateDown: false,
    backDown: false,
  };
}

export function gamepadButtonPressed(button: GamepadButtonLike | undefined | null): boolean {
  if (!button) {
    return false;
  }
  return Boolean(button.pressed) || (typeof button.value === 'number' && button.value > 0.5);
}

function axisValue(pad: GamepadLike, index: number): number {
  const value = pad.axes?.[index];
  return typeof value === 'number' && Number.isFinite(value) ? value : 0;
}

export function directionFromGamepad(
  pad: GamepadLike,
  deadzone: number = DEFAULT_DEADZONE,
): Direction | null {
  const buttons = pad.buttons;
  const dpadUp = gamepadButtonPressed(buttons?.[12]);
  const dpadDown = gamepadButtonPressed(buttons?.[13]);
  const dpadLeft = gamepadButtonPressed(buttons?.[14]);
  const dpadRight = gamepadButtonPressed(buttons?.[15]);
  const x = axisValue(pad, 0);
  const y = axisValue(pad, 1);
  const threshold = Math.max(0.05, Math.min(0.95, deadzone));

  let horizontal = 0;
  if (dpadLeft && !dpadRight) {
    horizontal = -1;
  } else if (dpadRight && !dpadLeft) {
    horizontal = 1;
  } else if (x <= -threshold) {
    horizontal = -1;
  } else if (x >= threshold) {
    horizontal = 1;
  }

  let vertical = 0;
  if (dpadUp && !dpadDown) {
    vertical = -1;
  } else if (dpadDown && !dpadUp) {
    vertical = 1;
  } else if (y <= -threshold) {
    vertical = -1;
  } else if (y >= threshold) {
    vertical = 1;
  }

  if (horizontal === 0 && vertical === 0) {
    return null;
  }
  if (horizontal !== 0 && vertical !== 0) {
    // Prefer the dominant stick axis; ties prefer vertical. D-pad-only
    // diagonals therefore resolve to up/down.
    if (Math.abs(x) > Math.abs(y)) {
      return horizontal < 0 ? 'left' : 'right';
    }
    return vertical < 0 ? 'up' : 'down';
  }
  if (horizontal !== 0) {
    return horizontal < 0 ? 'left' : 'right';
  }
  return vertical < 0 ? 'up' : 'down';
}

export function snapshotFromGamepads(
  gamepads: ArrayLike<GamepadLike | null | undefined> | null | undefined,
  deadzone: number = DEFAULT_DEADZONE,
): GamepadSnapshot {
  let connectedCount = 0;
  let direction: Direction | null = null;
  let activate = false;
  let back = false;
  if (gamepads) {
    for (let index = 0; index < gamepads.length; index += 1) {
      const pad = gamepads[index];
      if (!pad || pad.connected === false) {
        continue;
      }
      connectedCount += 1;
      if (direction === null) {
        direction = directionFromGamepad(pad, deadzone);
      }
      if (gamepadButtonPressed(pad.buttons?.[0])) {
        activate = true;
      }
      if (gamepadButtonPressed(pad.buttons?.[1])) {
        back = true;
      }
    }
  }
  return {
    connected: connectedCount > 0,
    connectedCount,
    direction,
    activate,
    back,
  };
}

export function stepNavigation(
  state: NavigatorState,
  snapshot: GamepadSnapshot,
  nowMs: number,
  options: RepeatOptions = {},
): StepResult {
  const repeatDelay = options.repeatDelayMs ?? DEFAULT_REPEAT_DELAY_MS;
  const repeatInterval = options.repeatIntervalMs ?? DEFAULT_REPEAT_INTERVAL_MS;
  const actions: NavigationAction[] = [];

  let heldDirection = state.heldDirection;
  let nextRepeatAt = state.nextRepeatAt;
  if (snapshot.direction) {
    if (heldDirection !== snapshot.direction) {
      heldDirection = snapshot.direction;
      nextRepeatAt = nowMs + repeatDelay;
      actions.push({ type: 'move', direction: snapshot.direction });
    } else if (nowMs >= nextRepeatAt) {
      nextRepeatAt = nowMs + repeatInterval;
      actions.push({ type: 'move', direction: snapshot.direction });
    }
  } else {
    heldDirection = null;
  }

  if (snapshot.activate && !state.activateDown) {
    actions.push({ type: 'activate' });
  }
  if (snapshot.back && !state.backDown) {
    actions.push({ type: 'back' });
  }

  return {
    state: {
      heldDirection,
      nextRepeatAt,
      activateDown: snapshot.activate,
      backDown: snapshot.back,
    },
    actions,
  };
}

export const FOCUSABLE_SELECTOR =
  '[data-gamepad-focusable], button, a[href], input, select, textarea, [tabindex]';

export function isElementFocusable(element: Element): element is HTMLElement {
  const candidate = element as HTMLElement;
  if (typeof candidate.focus !== 'function') {
    return false;
  }
  if (element.hasAttribute('disabled')) {
    return false;
  }
  if (element.getAttribute('aria-disabled') === 'true') {
    return false;
  }
  if (element.hasAttribute('hidden') || element.closest('[hidden]') || element.closest('[inert]')) {
    return false;
  }
  if (element.getAttribute('tabindex') === '-1') {
    return false;
  }
  if (element.tagName === 'INPUT' && (element as HTMLInputElement).type === 'hidden') {
    return false;
  }
  return true;
}

export function getFocusableControls(root: ParentNode = document): HTMLElement[] {
  const nodes = Array.from(root.querySelectorAll(FOCUSABLE_SELECTOR));
  return nodes.filter(isElementFocusable);
}

export function focusElement(element: HTMLElement): void {
  try {
    element.focus({ preventScroll: true });
  } catch {
    element.focus();
  }
}

export function moveFocus(
  direction: Direction,
  root: ParentNode = document,
  doc: Document = document,
): boolean {
  const focusables = getFocusableControls(root);
  if (focusables.length === 0) {
    return false;
  }
  const active = doc.activeElement as HTMLElement | null;
  const currentIndex = active ? focusables.indexOf(active) : -1;
  const forward = direction === 'down' || direction === 'right';
  let nextIndex: number;
  if (currentIndex === -1) {
    nextIndex = forward ? 0 : focusables.length - 1;
  } else {
    nextIndex = (currentIndex + (forward ? 1 : -1) + focusables.length) % focusables.length;
  }
  focusElement(focusables[nextIndex]);
  return true;
}

export function activateFocused(doc: Document = document): boolean {
  const active = doc.activeElement;
  if (!active || active === doc.body || active === doc.documentElement) {
    return false;
  }
  if (!isElementFocusable(active)) {
    return false;
  }
  if (typeof active.click !== 'function') {
    return false;
  }
  active.click();
  return true;
}

export function clearFocusedOrBack(doc: Document = document, onBack?: () => void): void {
  if (onBack) {
    onBack();
    return;
  }
  const active = doc.activeElement as HTMLElement | null;
  if (active && typeof active.blur === 'function') {
    active.blur();
  }
}

export interface GamepadStatus {
  available: boolean;
  connected: boolean;
  connectedCount: number;
}

export function describeGamepadStatus(status: GamepadStatus): string {
  if (!status.available) {
    return 'Controller: keyboard and mouse ready (Gamepad API unavailable).';
  }
  if (status.connected) {
    return `Controller connected (${status.connectedCount}): D-pad or left stick moves focus, A/Cross selects, B/Circle clears focus.`;
  }
  return 'Controller: keyboard and mouse ready (no gamepad detected).';
}

export interface GamepadScheduler {
  setInterval(callback: () => void, ms: number): unknown;
  clearInterval(handle: unknown): void;
}

export interface GamepadNavigatorOptions {
  root?: () => ParentNode;
  document?: Document;
  now?: () => number;
  poll?: () => ArrayLike<GamepadLike | null | undefined> | null | undefined;
  scheduler?: GamepadScheduler;
  intervalMs?: number;
  deadzone?: number;
  repeatDelayMs?: number;
  repeatIntervalMs?: number;
  onStatus?: (status: GamepadStatus) => void;
  onBack?: () => void;
}

export interface GamepadNavigator {
  start(): void;
  stop(): void;
  pollOnce(nowMs?: number): NavigationAction[];
  getStatus(): GamepadStatus;
}

function navigatorGamepads(): ArrayLike<GamepadLike | null | undefined> | null {
  if (typeof navigator === 'undefined') {
    return null;
  }
  const candidate = navigator as Navigator & {
    getGamepads?: () => ArrayLike<GamepadLike | null | undefined> | null;
  };
  if (typeof candidate.getGamepads !== 'function') {
    return null;
  }
  return candidate.getGamepads();
}

const defaultScheduler: GamepadScheduler = {
  setInterval(callback, ms) {
    return globalThis.setInterval(callback, ms);
  },
  clearInterval(handle) {
    globalThis.clearInterval(handle as ReturnType<typeof setInterval>);
  },
};

export function createGamepadNavigator(options: GamepadNavigatorOptions = {}): GamepadNavigator {
  const doc = options.document ?? document;
  const now = options.now ?? (() => Date.now());
  const scheduler = options.scheduler ?? defaultScheduler;
  const poll = options.poll ?? navigatorGamepads;
  const root = options.root ?? (() => doc);
  const intervalMs = options.intervalMs ?? DEFAULT_POLL_INTERVAL_MS;

  let state = initialNavigatorState();
  let intervalHandle: unknown = null;
  let lastStatusKey = '';
  let status: GamepadStatus = {
    available: options.poll ? true : false,
    connected: false,
    connectedCount: 0,
  };

  function gamepadApiAvailable(): boolean {
    return (
      options.poll !== undefined ||
      (typeof navigator !== 'undefined' &&
        typeof (navigator as Navigator & { getGamepads?: unknown }).getGamepads === 'function')
    );
  }

  function updateStatus(snapshot: GamepadSnapshot, available: boolean): void {
    const next: GamepadStatus = {
      available,
      connected: snapshot.connected,
      connectedCount: snapshot.connectedCount,
    };
    const key = `${next.available}:${next.connected}:${next.connectedCount}`;
    if (key !== lastStatusKey) {
      lastStatusKey = key;
      status = next;
      options.onStatus?.(next);
    }
  }

  function pollOnce(nowMs: number = now()): NavigationAction[] {
    let pads: ArrayLike<GamepadLike | null | undefined> | null | undefined = null;
    let available = false;
    try {
      pads = poll();
      available = gamepadApiAvailable();
    } catch {
      pads = null;
      available = false;
    }
    const snapshot = snapshotFromGamepads(pads, options.deadzone ?? DEFAULT_DEADZONE);
    if (!available) {
      snapshot.connected = false;
      snapshot.connectedCount = 0;
      snapshot.direction = null;
      snapshot.activate = false;
      snapshot.back = false;
    }
    updateStatus(snapshot, available);
    const result = stepNavigation(state, snapshot, nowMs, {
      repeatDelayMs: options.repeatDelayMs,
      repeatIntervalMs: options.repeatIntervalMs,
    });
    state = result.state;
    for (const action of result.actions) {
      if (action.type === 'move') {
        moveFocus(action.direction, root(), doc);
      } else if (action.type === 'activate') {
        activateFocused(doc);
      } else {
        clearFocusedOrBack(doc, options.onBack);
      }
    }
    return result.actions;
  }

  return {
    start() {
      if (intervalHandle !== null) {
        return;
      }
      pollOnce();
      intervalHandle = scheduler.setInterval(() => {
        pollOnce();
      }, intervalMs);
    },
    stop() {
      if (intervalHandle !== null) {
        scheduler.clearInterval(intervalHandle);
        intervalHandle = null;
      }
    },
    pollOnce,
    getStatus() {
      return status;
    },
  };
}
