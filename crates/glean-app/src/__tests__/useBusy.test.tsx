import { describe, it, expect, vi } from 'vitest';
import { act, renderHook } from '@testing-library/react';
import { BUSY_DECLINED, useBusy } from '../hooks/useBusy';

/** A promise the test decides when to settle, plus its handles. */
function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!:  (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => { resolve = res; reject = rej; });
  return { promise, resolve, reject };
}

// WP-31d. Nothing in this app used to stop a second click landing while the
// first click's journal write was still in flight — and a journal write is
// slow enough (a whole file, read and rewritten) that a second click is the
// natural thing for a user to try.
describe('useBusy', () => {
  it('is busy for exactly as long as the command runs', async () => {
    const { result } = renderHook(() => useBusy());
    const d = deferred<string>();

    expect(result.current[0]).toBe(false);

    let done: Promise<string | typeof BUSY_DECLINED>;
    act(() => { done = result.current[1](() => d.promise); });
    expect(result.current[0]).toBe(true);

    await act(async () => { d.resolve('ok'); await done; });
    expect(result.current[0]).toBe(false);
    await expect(done!).resolves.toBe('ok');
  });

  it('ignores a second call while the first is in flight', async () => {
    const { result } = renderHook(() => useBusy());
    const d  = deferred<string>();
    const fn = vi.fn(() => d.promise);

    let first:  Promise<string | typeof BUSY_DECLINED>;
    let second: Promise<string | typeof BUSY_DECLINED>;
    // Both calls in ONE act: no re-render between them, which is exactly the
    // double-click a `disabled` attribute alone cannot catch.
    act(() => {
      first  = result.current[1](fn);
      second = result.current[1](fn);
    });

    expect(fn).toHaveBeenCalledTimes(1);
    await expect(second!).resolves.toBe(BUSY_DECLINED);

    await act(async () => { d.resolve('ok'); await first; });
    expect(await first!).toBe('ok');
  });

  it('a failed command still clears busy, and the error still reaches the caller', async () => {
    const { result } = renderHook(() => useBusy());
    const d = deferred<string>();

    let done: Promise<string | typeof BUSY_DECLINED>;
    act(() => { done = result.current[1](() => d.promise); });
    expect(result.current[0]).toBe(true);

    await act(async () => {
      d.reject(new Error('write failed'));
      await done!.catch(() => {});
    });
    expect(result.current[0]).toBe(false);
    await expect(done!).rejects.toThrow('write failed');
  });

  // Why a sentinel and not `undefined`: most commands here resolve void, so an
  // `undefined` decline is indistinguishable from an ordinary success — which is
  // how a declined recategorize closed its picker and wrote nothing, silently.
  it('a declined call is distinguishable from a void command that succeeded', async () => {
    const { result } = renderHook(() => useBusy());
    const d = deferred<void>();

    let first:  Promise<void | typeof BUSY_DECLINED>;
    let second: Promise<void | typeof BUSY_DECLINED>;
    act(() => {
      first  = result.current[1](() => d.promise);
      second = result.current[1](async () => {});
    });

    expect(await second!).toBe(BUSY_DECLINED);
    await act(async () => { d.resolve(); await first; });
    // The one that ran resolves undefined — the sentinel tells them apart.
    expect(await first!).toBeUndefined();
  });

  it('accepts a new command once the first one has finished', async () => {
    const { result } = renderHook(() => useBusy());
    const fn = vi.fn(async () => 'ok');

    await act(async () => { await result.current[1](fn); });
    await act(async () => { await result.current[1](fn); });

    expect(fn).toHaveBeenCalledTimes(2);
    expect(result.current[0]).toBe(false);
  });
});
