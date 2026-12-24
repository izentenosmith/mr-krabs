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

describe("import.onProgress (M5, N-502)", () => {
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
    vi.useFakeTimers();
    const unhandled = vi.fn();
    process.on("unhandledRejection", unhandled);
    const invoke = vi.fn().mockResolvedValue(progress);
    const stop = createApi(invoke).import.onProgress(() => {
      throw new Error("x");
    });
    await vi.advanceTimersByTimeAsync(1200);
    expect(invoke).toHaveBeenCalledTimes(3);
    stop();
    vi.useRealTimers();
    await new Promise((resolve) => setTimeout(resolve));
    process.off("unhandledRejection", unhandled);
  });

  it("in the desktop app the default client says at once where the import is, then listens", async () => {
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
    vi.unstubAllGlobals();
    vi.doUnmock("@tauri-apps/api/event");
    vi.doUnmock("@tauri-apps/api/core");
    vi.resetModules();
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
