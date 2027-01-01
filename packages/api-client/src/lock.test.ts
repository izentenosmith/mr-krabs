import { afterEach, describe, expect, it, vi } from "vitest";
import { createApi, tauriOnLockStatus } from "./index";

const locked = { state: "locked", problem: null };
const unlocked = { state: "unlocked", problem: null };

describe("over HTTP", () => {
  afterEach(() => vi.useRealTimers());

  it("asks at once and then every second, says null when it can't, and stops", async () => {
    vi.useFakeTimers();
    const answers = [async () => unlocked, async () => Promise.reject(new Error("gone")), async () => locked];
    const invoke = vi.fn(() => answers.shift()!());
    const told = vi.fn();
    const stop = createApi(invoke as never).lock.onStatus(told);
    await vi.advanceTimersByTimeAsync(2000);
    expect(told.mock.calls).toEqual([[unlocked], [null], [locked]]);
    stop();
    await vi.advanceTimersByTimeAsync(5000);
    expect(invoke).toHaveBeenCalledTimes(3);
  });
});

describe("in the desktop app", () => {
  afterEach(() => {
    vi.doUnmock("@tauri-apps/api/event");
    vi.doUnmock("@tauri-apps/api/core");
  });

  function shell(listens = true) {
    const asked: ((status: unknown) => void)[] = []; // a rejected promise is a question that fails
    let changed: () => void = () => {};
    const unlisten = vi.fn();
    vi.doMock("@tauri-apps/api/core", () => ({ invoke: vi.fn(() => new Promise((answer) => asked.push(answer))) }));
    vi.doMock("@tauri-apps/api/event", () => ({
      listen: vi.fn(async (name: string, tell: (event: { payload: null }) => void) => {
        if (!listens) throw new Error("no events");
        if (name === "lock:changed") changed = () => tell({ payload: null });
        return unlisten;
      }),
    }));
    return { asked, change: () => changed(), unlisten };
  }

  it("asks at the start and on each lock:changed; an older answer that comes late is ignored", async () => {
    const { asked, change, unlisten } = shell();
    const told = vi.fn();
    const stop = tauriOnLockStatus(told);
    await vi.waitFor(() => expect(asked).toHaveLength(1));
    change();
    await vi.waitFor(() => expect(asked).toHaveLength(2));
    asked[1]!(locked);
    await vi.waitFor(() => expect(told).toHaveBeenCalledWith(locked));
    asked[0]!(unlocked);
    await new Promise((done) => setTimeout(done, 0));
    expect(told).toHaveBeenCalledOnce();
    stop();
    expect(unlisten).toHaveBeenCalledOnce();
  });

  it("if it can't listen, it asks every second as over HTTP, and stops", async () => {
    const { asked } = shell(false);
    const told = vi.fn();
    const stop = tauriOnLockStatus(told);
    await vi.waitFor(() => expect(asked).toHaveLength(1));
    asked[0]!(unlocked);
    await vi.waitFor(() => expect(asked).toHaveLength(2), { timeout: 2000 });
    asked[1]!(locked);
    await vi.waitFor(() => expect(told.mock.calls).toEqual([[unlocked], [locked]]));
    stop();
    await new Promise((done) => setTimeout(done, 1200));
    expect(asked).toHaveLength(2);
  });

  it("a question that fails says null, and is asked again", async () => {
    const { asked, change } = shell();
    const told = vi.fn();
    const stop = tauriOnLockStatus(told);
    await vi.waitFor(() => expect(asked).toHaveLength(1));
    asked[0]!(unlocked);
    await vi.waitFor(() => expect(told).toHaveBeenCalledWith(unlocked));
    change();
    await vi.waitFor(() => expect(asked).toHaveLength(2));
    asked[1]!(Promise.reject(new Error("gone")));
    await vi.waitFor(() => expect(told).toHaveBeenCalledWith(null));
    await vi.waitFor(() => expect(asked).toHaveLength(3), { timeout: 2000 });
    asked[2]!(locked);
    await vi.waitFor(() => expect(told).toHaveBeenLastCalledWith(locked));
    await new Promise((done) => setTimeout(done, 1200));
    expect(asked).toHaveLength(3); // answered: it waits for the next event
    stop();
  });
});
