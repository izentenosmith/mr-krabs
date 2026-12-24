import { afterEach, describe, expect, it, vi } from "vitest";
import { ApiError, createApi, createHttpInvoke, createPromptOpenFile, createPromptOpenFolder, detectTransport, tauriOnImportProgress } from "./index";

function fakeFetch(status: number, body: unknown) {
  return vi.fn(async () => new Response(JSON.stringify(body), { status }));
}

describe("detectTransport", () => {
  it("uses tauri when the Tauri globals exist", () => {
    expect(detectTransport({ __TAURI_INTERNALS__: {} })).toBe("tauri");
    expect(detectTransport({})).toBe("http");
  });
});

describe("http transport", () => {
  it("posts JSON to /api/invoke/<command>", async () => {
    const f = fakeFetch(200, { minor: "27990", currency: "CLP", display: "$27.990" });
    const api = createApi(createHttpInvoke("http://back:7878", f as unknown as typeof fetch));
    const money = await api.money.parse({ amount: "27.990", currency: "CLP" });

    expect(money.display).toBe("$27.990");
    expect(f).toHaveBeenCalledWith(
      "http://back:7878/api/invoke/money_parse",
      expect.objectContaining({
        method: "POST",
        body: JSON.stringify({ input: { amount: "27.990", currency: "CLP" } }),
      }),
    );
  });

  it("maps backend errors to ApiError", async () => {
    const f = fakeFetch(422, { code: "VALIDATION", message: "invalid amount" });
    const api = createApi(createHttpInvoke("", f as unknown as typeof fetch));
    await expect(api.money.parse({ amount: "x", currency: "CLP" })).rejects.toMatchObject({
      name: "ApiError",
      code: "VALIDATION",
    });
  });

  it("maps network failures to TRANSPORT errors", async () => {
    const f = vi.fn(async () => {
      throw new TypeError("fetch failed");
    });
    const api = createApi(createHttpInvoke("", f as unknown as typeof fetch));
    const err = await api.app.health().catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ApiError);
    expect((err as ApiError).code).toBe("TRANSPORT");
  });
});

describe("ApiError.from", () => {
  it("parses Tauri string errors", () => {
    const e = ApiError.from('{"code":"NOT_FOUND","message":"nope"}');
    expect(e.code).toBe("NOT_FOUND");
    expect(e.message).toBe("nope");
  });
});

describe("dialog_open_file (Q-ui-fx-networth-2)", () => {
  it("createApi's dialog.openFile is the transport's picker, not a core command", async () => {
    const invoke = vi.fn();
    const openFile = vi.fn().mockResolvedValue("/data/usd.csv");
    const api = createApi(invoke, openFile);
    await expect(api.dialog.openFile({ filters: [{ name: "CSV", extensions: ["csv"] }] })).resolves.toBe("/data/usd.csv");
    expect(openFile).toHaveBeenCalledWith({ filters: [{ name: "CSV", extensions: ["csv"] }] });
    expect(invoke).not.toHaveBeenCalled();
  });

  it("the dev prompt returns the trimmed path, and null when cancelled or empty", async () => {
    await expect(createPromptOpenFile(() => "  /tmp/usd.csv ")()).resolves.toBe("/tmp/usd.csv");
    await expect(createPromptOpenFile(() => null)()).resolves.toBeNull();
    await expect(createPromptOpenFile(() => "   ")()).resolves.toBeNull();
  });
});

describe("dialog_open_file failure and defaults (round 2: F50, F51)", () => {
  afterEach(() => {
    vi.doUnmock("@tauri-apps/plugin-dialog");
    vi.resetModules();
  });

  it("F50: a plugin that fails to load reaches the caller as an ApiError", async () => {
    vi.resetModules();
    vi.doMock("@tauri-apps/plugin-dialog", () => {
      throw new Error("chunk failed to load");
    });
    const { tauriOpenFile: open } = await import("./transport");
    const { ApiError: Err } = await import("./errors");
    await expect(open()).rejects.toBeInstanceOf(Err);
    // F67: the dialog's own failure, not "cannot reach the core" (TRANSPORT).
    await expect(open()).rejects.toMatchObject({ code: "INTERNAL" });
  });

  it("F50: a picker that throws reaches the caller as an ApiError", async () => {
    vi.resetModules();
    vi.doMock("@tauri-apps/plugin-dialog", () => ({ open: () => Promise.reject(new Error("denied")) }));
    const { tauriOpenFile: open } = await import("./transport");
    const { ApiError: Err } = await import("./errors");
    await expect(open()).rejects.toBeInstanceOf(Err);
    // F67: the dialog's own failure, not "cannot reach the core" (TRANSPORT).
    await expect(open()).rejects.toMatchObject({ code: "INTERNAL" });
  });

  it("F82: a picker that rejects with a string (the plugin's own shape) reaches the caller as INTERNAL", async () => {
    vi.resetModules();
    vi.doMock("@tauri-apps/plugin-dialog", () => ({ open: () => Promise.reject("dialog.open not allowed") }));
    const { tauriOpenFile: open } = await import("./transport");
    const { ApiError: Err } = await import("./errors");
    await expect(open()).rejects.toBeInstanceOf(Err);
    await expect(open()).rejects.toMatchObject({ code: "INTERNAL", message: "dialog.open not allowed" });
  });

  it("F51: createApi without a picker never prompts; it answers null", async () => {
    const prompt = vi.fn(() => "/etc/passwd");
    vi.stubGlobal("prompt", prompt);
    const api = createApi(vi.fn());
    await expect(api.dialog.openFile()).resolves.toBeNull();
    expect(prompt).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
  });
});

describe("dialog.openFolder (B1, Q-backup-restore-2)", () => {
  it("is the transport's folder picker, not a core command, and defaults to no picker", async () => {
    const invoke = vi.fn();
    const openFolder = vi.fn().mockResolvedValue("/Users/x/Respaldos");
    await expect(createApi(invoke, undefined, openFolder).dialog.openFolder()).resolves.toBe("/Users/x/Respaldos");
    expect(openFolder).toHaveBeenCalledOnce();
    await expect(createApi(invoke).dialog.openFolder()).resolves.toBeNull();
    expect(invoke).not.toHaveBeenCalled();
  });

  it("the dev prompt returns the trimmed folder, and null when cancelled or empty", async () => {
    await expect(createPromptOpenFolder(() => " /tmp/respaldos ")()).resolves.toBe("/tmp/respaldos");
    await expect(createPromptOpenFolder(() => null)()).resolves.toBeNull();
    await expect(createPromptOpenFolder(() => "  ")()).resolves.toBeNull();
  });
});

/** Unhandled errors while `f` runs; the test runner's own handler does not see them. */
async function unhandledIn(f: () => Promise<void>): Promise<unknown[]> {
  const seen: unknown[] = [];
  const others = process.listeners("unhandledRejection");
  process.removeAllListeners("unhandledRejection");
  process.on("unhandledRejection", (e) => seen.push(e));
  try {
    await f();
    vi.useRealTimers();
    await new Promise((resolve) => setTimeout(resolve, 5));
  } finally {
    process.removeAllListeners("unhandledRejection");
    for (const l of others) process.on("unhandledRejection", l);
  }
  return seen;
}

describe("import.onProgress (M5, N-502)", () => {
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
    vi.doUnmock("@tauri-apps/api/event");
    vi.doUnmock("@tauri-apps/api/core");
    vi.resetModules();
  });

  /** The desktop client over a fake shell: `push` is its event, `answer` its reply. */
  async function desktop(event?: object) {
    let handler: (e: { payload: unknown }) => void = () => {};
    let answer: (v: unknown) => void = () => {};
    const invoke = vi.fn(() => new Promise<unknown>((resolve) => (answer = resolve)));
    const listen = async (_: string, h: typeof handler) => ((handler = h), () => {});
    vi.doMock("@tauri-apps/api/event", () => event ?? { listen });
    vi.doMock("@tauri-apps/api/core", () => ({ invoke }));
    vi.stubGlobal("__TAURI_INTERNALS__", {});
    vi.resetModules();
    const { api } = await import("./index");
    return { api, invoke, push: (p: unknown) => handler({ payload: p }), answer: (v: unknown) => answer(v) };
  }
  const settle = () => new Promise((resolve) => setTimeout(resolve, 5));

  it("in the desktop app an event heard before the answer wins, and nothing is told after stop", async () => {
    const saving = { ...progress, step: "saving" };
    const one = await desktop();
    const seen: unknown[] = [];
    one.api.import.onProgress((p) => seen.push(p));
    await vi.waitFor(() => expect(one.invoke).toHaveBeenCalledOnce());
    one.push(saving);
    one.answer(progress);
    await settle();
    expect(seen).toEqual([saving]);

    const two = await desktop();
    const later: unknown[] = [];
    const stop = two.api.import.onProgress((p) => later.push(p));
    await vi.waitFor(() => expect(two.invoke).toHaveBeenCalledOnce());
    stop();
    two.answer(progress);
    await settle();
    expect(later).toEqual([]);
  });

  it("in the desktop app it asks only once it listens, and only once", async () => {
    let ready: (stop: () => void) => void = () => {};
    const listen = vi.fn(() => new Promise((resolve) => (ready = resolve)));
    const { api, invoke, answer } = await desktop({ listen });
    const seen: unknown[] = [];
    api.import.onProgress((p) => seen.push(p));
    await vi.waitFor(() => expect(listen).toHaveBeenCalled());
    await settle();
    expect(invoke).not.toHaveBeenCalled();
    ready(() => {});
    await vi.waitFor(() => expect(invoke).toHaveBeenCalledOnce());
    answer(progress);
    await settle();
    expect(seen).toEqual([progress]);
    expect(invoke).toHaveBeenCalledOnce();
  });

  it("in the desktop app nothing is told without the event: its end would never come", async () => {
    const tried = vi.fn(() => {
      throw new Error("x");
    });
    // The second is a module that is broken itself.
    for (const event of [{ listen: async () => tried() }, { get listen() { return tried(); } }]) {
      tried.mockClear();
      const { api, invoke } = await desktop(event);
      invoke.mockResolvedValue(progress);
      const seen: unknown[] = [];
      const errors = await unhandledIn(async () => {
        api.import.onProgress((p) => seen.push(p));
        await vi.waitFor(() => expect(tried).toHaveBeenCalled());
        await settle();
      });
      expect([seen, errors]).toEqual([[], []]);
    }
  });

  it("in the desktop app a listener that can't be removed is not an error of the page", async () => {
    const unlisten = vi.fn(() => Promise.reject(new Error("x")));
    let ready: (stop: () => void) => void = () => {};
    const listen = vi.fn(() => new Promise((resolve) => (ready = resolve)));
    const slow = await desktop({ listen });
    const early = await unhandledIn(async () => {
      const stop = slow.api.import.onProgress(() => {});
      await vi.waitFor(() => expect(listen).toHaveBeenCalled());
      stop();
      ready(unlisten);
      await vi.waitFor(() => expect(unlisten).toHaveBeenCalledOnce());
    });
    const quick = await desktop({ listen: async () => unlisten });
    const late = await unhandledIn(async () => {
      const stop = quick.api.import.onProgress(() => {});
      await vi.waitFor(() => expect(quick.invoke).toHaveBeenCalled());
      stop();
      await settle();
    });
    expect([early, late]).toEqual([[], []]);
  });

  it("in the desktop app an error of the callback is not swallowed, and following goes on", async () => {
    const { api, invoke, push, answer } = await desktop();
    const seen: unknown[] = [];
    const errors = await unhandledIn(async () => {
      api.import.onProgress((p) => {
        seen.push(p);
        if (seen.length === 1) throw new Error("page");
      });
      await vi.waitFor(() => expect(invoke).toHaveBeenCalledOnce());
      answer(progress);
      await settle();
      push(null);
    });
    expect(errors).toEqual([new Error("page")]);
    expect(seen).toEqual([progress, null]);
  });

  const progress = { step: "reading", done: 1, total: null, cancellable: true };

  it("over HTTP it asks again after a failed question, one question at a time", async () => {
    vi.useFakeTimers();
    let answer: (v: unknown) => void = () => {};
    const invoke = vi
      .fn()
      .mockRejectedValueOnce(new ApiError("TRANSPORT", "x"))
      .mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
    const seen: unknown[] = [];
    const stop = createApi(invoke).import.onProgress((p) => seen.push(p));
    await vi.advanceTimersByTimeAsync(5000);
    expect(invoke).toHaveBeenCalledTimes(2);
    expect(seen).toEqual([]);
    // Stopped while a question is open: its answer is not reported and nothing more is asked.
    stop();
    answer(progress);
    await vi.advanceTimersByTimeAsync(5000);
    expect(seen).toEqual([]);
    expect(invoke).toHaveBeenCalledTimes(2);
    vi.useRealTimers();
  });

  it("over HTTP the null at the end is told, and stopping inside the callback asks nothing more", async () => {
    vi.useFakeTimers();
    const invoke = vi.fn().mockResolvedValueOnce(progress).mockResolvedValue(null);
    const seen: unknown[] = [];
    const stop = createApi(invoke).import.onProgress((p) => {
      seen.push(p);
      if (p === null) stop();
    });
    await vi.advanceTimersByTimeAsync(5000);
    expect(seen).toEqual([progress, null]);
    expect(invoke).toHaveBeenCalledTimes(2);
    vi.useRealTimers();
  });

  it("over HTTP it goes on after the callback throws", async () => {
    const invoke = vi.fn().mockResolvedValue(progress);
    const errors = await unhandledIn(async () => {
      vi.useFakeTimers();
      const stop = createApi(invoke).import.onProgress(() => {
        throw new Error("page");
      });
      await vi.advanceTimersByTimeAsync(1200);
      stop();
    });
    expect(invoke).toHaveBeenCalledTimes(3);
    expect(errors).toEqual([new Error("page"), new Error("page"), new Error("page")]);
  });

  it("in the desktop app the default client listens, then asks where the import is", async () => {
    let push: (e: { payload: unknown }) => void = () => {};
    vi.doMock("@tauri-apps/api/event", () => ({
      listen: vi.fn(async (_: string, handler: typeof push) => ((push = handler), () => {})),
    }));
    const invoke = vi.fn(async () => progress as unknown);
    vi.doMock("@tauri-apps/api/core", () => ({ invoke }));
    vi.stubGlobal("__TAURI_INTERNALS__", {});
    vi.resetModules();
    const { api } = await import("./index");
    const seen: unknown[] = [];
    const stop = api.import.onProgress((p) => seen.push(p));
    await vi.waitFor(() => expect(seen).toEqual([progress]));
    expect(invoke.mock.calls).toEqual([["import_progress", undefined]]);
    push({ payload: null });
    stop();
    push({ payload: progress });
    expect(seen).toEqual([progress, null]);

    // What Tauri says of arguments it refuses quotes them: it goes no further.
    invoke.mockRejectedValueOnce('invalid args `input` for command `import_detect`: invalid type: string "/x/SECRETO.csv"');
    const refused = await api.import.detect({ path: "/x" }).catch((e: unknown) => e);
    expect(refused).toMatchObject({ code: "VALIDATION", message: "invalid arguments" });
  });

  it("in the desktop app, stopping before the listener is ready still removes it", async () => {
    const unlisten = vi.fn();
    let ready: (stop: () => void) => void = () => {};
    const listen = vi.fn(() => new Promise((resolve) => (ready = resolve)));
    vi.doMock("@tauri-apps/api/event", () => ({ listen }));
    const stop = tauriOnImportProgress(() => {});
    await vi.waitFor(() => expect(listen).toHaveBeenCalled());
    stop();
    ready(unlisten);
    await vi.waitFor(() => expect(unlisten).toHaveBeenCalledOnce());
    vi.doUnmock("@tauri-apps/api/event");
  });
});
