import { afterEach, describe, expect, it, vi } from 'vitest';
import {
  activateFocused,
  clearFocusedOrBack,
  createGamepadNavigator,
  describeGamepadStatus,
  directionFromGamepad,
  getFocusableControls,
  initialNavigatorState,
  moveFocus,
  snapshotFromGamepads,
  stepNavigation,
  type GamepadLike,
  type GamepadStatus,
  type NavigationAction,
} from './gamepad';

interface PadOptions {
  buttons?: Record<number, boolean>;
  axes?: number[];
  connected?: boolean;
}

function makePad(options: PadOptions = {}): GamepadLike {
  const buttons = Array.from({ length: 16 }, (_, index) => {
    const pressed = Boolean(options.buttons?.[index]);
    return { pressed, value: pressed ? 1 : 0 };
  });
  return {
    connected: options.connected ?? true,
    axes: options.axes ?? [0, 0],
    buttons,
  };
}

function makeFocusFixture(): { root: HTMLDivElement; buttons: HTMLButtonElement[]; input: HTMLInputElement } {
  const root = document.createElement('div');
  const buttons: HTMLButtonElement[] = [];
  for (let index = 0; index < 4; index += 1) {
    const button = document.createElement('button');
    button.type = 'button';
    button.textContent = `button-${index}`;
    button.id = `button-${index}`;
    root.appendChild(button);
    buttons.push(button);
  }
  const disabled = document.createElement('button');
  disabled.disabled = true;
  disabled.textContent = 'disabled';
  root.appendChild(disabled);

  const hidden = document.createElement('button');
  hidden.hidden = true;
  hidden.textContent = 'hidden';
  root.appendChild(hidden);

  const ariaDisabled = document.createElement('button');
  ariaDisabled.setAttribute('aria-disabled', 'true');
  ariaDisabled.textContent = 'aria-disabled';
  root.appendChild(ariaDisabled);

  const input = document.createElement('input');
  input.type = 'text';
  input.id = 'text-input';
  root.appendChild(input);

  document.body.appendChild(root);
  return { root, buttons, input };
}

afterEach(() => {
  document.body.innerHTML = '';
});

describe('gamepad math', () => {
  it('applies deadzone and direction mapping', () => {
    expect(directionFromGamepad(makePad())).toBeNull();
    expect(directionFromGamepad(makePad({ axes: [0.2, -0.2] }))).toBeNull();
    expect(directionFromGamepad(makePad({ axes: [0.9, 0] }))).toBe('right');
    expect(directionFromGamepad(makePad({ axes: [-0.9, 0] }))).toBe('left');
    expect(directionFromGamepad(makePad({ axes: [0, 0.8] }))).toBe('down');
    expect(directionFromGamepad(makePad({ axes: [0, -0.8] }))).toBe('up');
    // Dominant axis wins on diagonals.
    expect(directionFromGamepad(makePad({ axes: [0.9, 0.6] }))).toBe('right');
    expect(directionFromGamepad(makePad({ axes: [0.6, 0.9] }))).toBe('down');
    // Custom deadzone is honored.
    expect(directionFromGamepad(makePad({ axes: [0.4, 0] }), 0.3)).toBe('right');
    expect(directionFromGamepad(makePad({ axes: [0.4, 0] }), 0.6)).toBeNull();
  });

  it('maps standard D-pad buttons and ignores the deadzone for buttons', () => {
    expect(directionFromGamepad(makePad({ buttons: { 12: true } }))).toBe('up');
    expect(directionFromGamepad(makePad({ buttons: { 13: true } }))).toBe('down');
    expect(directionFromGamepad(makePad({ buttons: { 14: true } }))).toBe('left');
    expect(directionFromGamepad(makePad({ buttons: { 15: true } }))).toBe('right');
    // Opposing directions cancel out.
    expect(directionFromGamepad(makePad({ buttons: { 12: true, 13: true } }))).toBeNull();
  });

  it('aggregates activated and back buttons across connected gamepads', () => {
    const idle = makePad();
    const active = makePad({ buttons: { 0: true, 1: true }, axes: [0, 0.9] });
    const offline = makePad({ connected: false, buttons: { 0: true } });
    const snapshot = snapshotFromGamepads([null, offline, idle, active]);
    expect(snapshot.connected).toBe(true);
    expect(snapshot.connectedCount).toBe(2);
    expect(snapshot.activate).toBe(true);
    expect(snapshot.back).toBe(true);
    expect(snapshot.direction).toBe('down');
    expect(snapshotFromGamepads(null)).toEqual({
      connected: false,
      connectedCount: 0,
      direction: null,
      activate: false,
      back: false,
    });
  });

  it('emits initial move, repeat delay, throttled repeats, and button edge actions', () => {
    let state = initialNavigatorState();
    const down = { connected: true, connectedCount: 1, direction: 'down' as const, activate: false, back: false };
    const idle = { connected: true, connectedCount: 1, direction: null, activate: false, back: false };
    const options = { repeatDelayMs: 300, repeatIntervalMs: 100 };

    let result = stepNavigation(state, down, 1000, options);
    expect(result.actions).toEqual([{ type: 'move', direction: 'down' }]);
    state = result.state;

    result = stepNavigation(state, down, 1299, options);
    expect(result.actions).toEqual([]);
    state = result.state;

    result = stepNavigation(state, down, 1300, options);
    expect(result.actions).toEqual([{ type: 'move', direction: 'down' }]);
    state = result.state;

    result = stepNavigation(state, down, 1350, options);
    expect(result.actions).toEqual([]);
    state = result.state;

    result = stepNavigation(state, down, 1400, options);
    expect(result.actions).toEqual([{ type: 'move', direction: 'down' }]);
    state = result.state;

    // Direction change fires immediately and restarts the repeat delay.
    result = stepNavigation(state, { ...down, direction: 'right' }, 1410, options);
    expect(result.actions).toEqual([{ type: 'move', direction: 'right' }]);
    expect(result.state.nextRepeatAt).toBe(1710);
    state = result.state;

    // Release resets direction; next press fires immediately.
    state = stepNavigation(state, idle, 1420, options).state;
    expect(state.heldDirection).toBeNull();
    result = stepNavigation(state, down, 1430, options);
    expect(result.actions).toEqual([{ type: 'move', direction: 'down' }]);
    state = result.state;

    // Activate/back are rising-edge only.
    result = stepNavigation(state, { ...idle, activate: true }, 1500, options);
    expect(result.actions).toEqual([{ type: 'activate' }]);
    state = result.state;
    result = stepNavigation(state, { ...idle, activate: true }, 1510, options);
    expect(result.actions).toEqual([]);
    state = result.state;
    result = stepNavigation(state, { ...idle, activate: false }, 1520, options);
    result = stepNavigation(result.state, { ...idle, activate: true, back: true }, 1530, options);
    expect(result.actions).toEqual([{ type: 'activate' }, { type: 'back' }]);
  });
});

describe('focus movement and activation', () => {
  it('moves focus in DOM order, skips disabled/hidden controls, and wraps', () => {
    const { root, buttons, input } = makeFocusFixture();
    const focusables = getFocusableControls(root);
    expect(focusables).toEqual([buttons[0], buttons[1], buttons[2], buttons[3], input]);

    // Initial focus from body: forward -> first, backward -> last.
    moveFocus('down', root);
    expect(document.activeElement).toBe(buttons[0]);
    moveFocus('right', root);
    expect(document.activeElement).toBe(buttons[1]);
    moveFocus('up', root);
    expect(document.activeElement).toBe(buttons[0]);
    moveFocus('left', root);
    expect(document.activeElement).toBe(input);

    (document.activeElement as HTMLElement).blur();
    moveFocus('up', root);
    expect(document.activeElement).toBe(input);

    // preventScroll option is passed to focus where supported.
    const focusSpy = vi.spyOn(buttons[2], 'focus');
    buttons[1].focus();
    moveFocus('down', root);
    expect(document.activeElement).toBe(buttons[2]);
    expect(focusSpy).toHaveBeenCalledWith({ preventScroll: true });
  });

  it('clicks the focused control and supports blur/back callbacks', () => {
    const { root, buttons } = makeFocusFixture();
    const clicks = vi.fn();
    buttons[1].addEventListener('click', clicks);
    expect(activateFocused(document)).toBe(false);
    buttons[1].focus();
    expect(activateFocused(document)).toBe(true);
    expect(clicks).toHaveBeenCalledTimes(1);

    const onBack = vi.fn();
    clearFocusedOrBack(document, onBack);
    expect(onBack).toHaveBeenCalledTimes(1);
    expect(document.activeElement).toBe(buttons[1]);

    clearFocusedOrBack(document);
    expect(document.activeElement).not.toBe(buttons[1]);
    expect(moveFocus('down', document.createElement('div'))).toBe(false);
  });
});

describe('gamepad navigator polling', () => {
  it('polls with injectable scheduler/poll and drives focus, activation, and status', () => {
    const { root, buttons } = makeFocusFixture();
    const clickSpy = vi.fn();
    buttons[0].addEventListener('click', clickSpy);
    let pads: ArrayLike<GamepadLike | null> = [];
    let now = 0;
    const statuses: GamepadStatus[] = [];
    const scheduled: { tick: (() => void) | null } = { tick: null };
    const setInterval = vi.fn((callback: () => void, ms: number) => {
      scheduled.tick = callback;
      expect(ms).toBe(50);
      return 7;
    });
    const clearInterval = vi.fn();
    const navigator = createGamepadNavigator({
      poll: () => pads,
      document,
      root: () => root,
      now: () => now,
      scheduler: { setInterval, clearInterval },
      onStatus: (status) => statuses.push(status),
      repeatDelayMs: 300,
      repeatIntervalMs: 100,
      intervalMs: 50,
    });

    navigator.start();
    expect(setInterval).toHaveBeenCalledTimes(1);
    expect(statuses.at(-1)?.connected).toBe(false);
    expect(navigator.getStatus().available).toBe(true);
    expect(navigator.pollOnce()).toEqual([]);

    // Hold right/next: immediate focus move, then repeat after delay only.
    pads = [makePad({ buttons: { 15: true } })];
    now = 1000;
    expect(navigator.pollOnce()).toEqual([{ type: 'move', direction: 'right' }]);
    expect(document.activeElement).toBe(buttons[0]);
    now = 1200;
    expect(navigator.pollOnce()).toEqual([]);
    now = 1300;
    expect(navigator.pollOnce()).toEqual([{ type: 'move', direction: 'right' }]);
    expect(document.activeElement).toBe(buttons[1]);

    // The scheduler callback polls at the current injectable time.
    now = 1400;
    scheduled.tick?.();
    expect(document.activeElement).toBe(buttons[2]);

    // Activate A/Cross clicks the focused button (rising edge only).
    pads = [makePad()];
    navigator.pollOnce();
    buttons[0].focus();
    pads = [makePad({ buttons: { 0: true } })];
    expect(navigator.pollOnce()).toEqual([{ type: 'activate' }]);
    expect(clickSpy).toHaveBeenCalledTimes(1);
    expect(navigator.pollOnce()).toEqual([]);
    expect(clickSpy).toHaveBeenCalledTimes(1);

    // B/Circle clears focus.
    pads = [makePad({ buttons: { 1: true } })];
    expect(navigator.pollOnce()).toEqual([{ type: 'back' }]);
    expect(document.activeElement).not.toBe(buttons[0]);
    expect(statuses.at(-1)?.connected).toBe(true);

    // Poll throwing is contained and marks the API unavailable.
    const failing = createGamepadNavigator({
      poll: () => {
        throw new Error('gamepad poll failed');
      },
      document,
      scheduler: { setInterval: () => 1, clearInterval: () => {} },
    });
    expect(failing.pollOnce()).toEqual([]);
    expect(failing.getStatus().available).toBe(false);

    navigator.start();
    expect(setInterval).toHaveBeenCalledTimes(1);
    navigator.stop();
    expect(clearInterval).toHaveBeenCalledWith(7);
    navigator.stop();
    expect(clearInterval).toHaveBeenCalledTimes(1);
  });

  it('works with navigator.getGamepads and without any Gamepad API', () => {
    const statuses: GamepadStatus[] = [];
    const clearInterval = vi.fn();
    vi.stubGlobal('navigator', {
      getGamepads: () => [makePad({ axes: [0, 0.9] })],
    });
    const navigatorApi = createGamepadNavigator({
      scheduler: { setInterval: () => 1, clearInterval },
      onStatus: (status) => statuses.push(status),
    });
    navigatorApi.start();
    expect(statuses.at(-1)).toEqual({ available: true, connected: true, connectedCount: 1 });
    expect(describeGamepadStatus(statuses.at(-1)!)).toContain('Controller connected (1)');
    navigatorApi.stop();

    vi.stubGlobal('navigator', {});
    const noApi = createGamepadNavigator({
      scheduler: { setInterval: () => 1, clearInterval },
    });
    expect(() => noApi.pollOnce()).not.toThrow();
    expect(noApi.getStatus().available).toBe(false);
    expect(describeGamepadStatus(noApi.getStatus())).toContain('Gamepad API unavailable');
  });
});
