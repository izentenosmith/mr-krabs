import type { ImportProgressDto, LockStatusDto } from "./bindings";
import { ApiError } from "./errors";

/**
 * The ONLY place in the frontend allowed to talk to a backend.
 * - Inside the Tauri app: IPC via `@tauri-apps/api` `invoke`.
 * - In the browser (docker compose dev): HTTP to the devserver, `POST /api/invoke/<command>`.
 */
export type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

export type TransportKind = "tauri" | "http";

export function detectTransport(g: object = globalThis): TransportKind {
  return "__TAURI_INTERNALS__" in g ? "tauri" : "http";
}

export function createHttpInvoke(baseUrl = "", fetchImpl: typeof fetch = fetch): Invoke {
  return async <T>(command: string, args: Record<string, unknown> = {}): Promise<T> => {
    let res: Response;
    try {
      res = await fetchImpl(`${baseUrl}/api/invoke/${encodeURIComponent(command)}`, {
        method: "POST",
        headers: { "content-type": "application/json" },
        body: JSON.stringify(args),
      });
    } catch (e) {
      throw ApiError.from(e);
    }
    const text = await res.text();
    let body: unknown = null;
    if (text) {
      try {
        body = JSON.parse(text);
      } catch {
        body = text;
      }
    }
    if (!res.ok) throw ApiError.from(body ?? `HTTP ${res.status}`);
    return body as T;
  };
}

export const tauriInvoke: Invoke = async <T>(command: string, args?: Record<string, unknown>) => {
  const { invoke } = await import("@tauri-apps/api/core");
  try {
    return await invoke<T>(command, args);
  } catch (e) {
    // Tauri quotes the value it refused, which may be a path or a bank's text (DEC-504).
    if (typeof e === "string" && e.startsWith("invalid args")) {
      throw new ApiError("VALIDATION", "invalid arguments");
    }
    throw ApiError.from(e);
  }
};

/**
 * Follows the running import: calls back at once with where it is, then as it moves, and with
 * `null` while nothing is running (before it starts too). It may never call back, when the desktop
 * app can't listen: don't wait for it. Returns the function that stops following.
 */
export type OnImportProgress = (callback: (progress: ImportProgressDto | null) => void) => () => void;

/** Inside the Tauri app: the shell's `import:progress` event; once it listens, it asks where the import is. */
export const tauriOnImportProgress: OnImportProgress = (callback) => {
  let stopped = false;
  let heard = false;
  let unlisten: (() => void) | undefined;
  // Tauri's function to stop listening is async, and may fail: nobody could do anything about it.
  const quietly = (stop: () => unknown) => void (async () => stop())().catch(() => {});
  const follow = async () => {
    try {
      const { listen } = await import("@tauri-apps/api/event");
      const stop = await listen<ImportProgressDto | null>("import:progress", (event) => {
        heard = true;
        if (!stopped) callback(event.payload);
      });
      if (stopped) return quietly(stop);
      unlisten = () => quietly(stop);
    } catch {
      // The import still runs and answers. Nothing is told: without the event, neither is its end.
      return;
    }
    const now = await tauriInvoke<ImportProgressDto | null>("import_progress").catch(() => undefined);
    // An event heard meanwhile is newer. Outside the catch: an error of the callback is the page's.
    if (now !== undefined && !stopped && !heard) callback(now);
  };
  void follow();
  return () => {
    stopped = true;
    unlisten?.();
    unlisten = undefined;
  };
};

const PROGRESS_POLL_MS = 500;

/** Over HTTP there are no events: it asks `import_progress`, one question at a time. */
export function createPollImportProgress(invoke: Invoke): OnImportProgress {
  return (callback) => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = async () => {
      // A question that fails is asked again: the import's own call reports real failures.
      const progress = await invoke<ImportProgressDto | null>("import_progress").catch(() => undefined);
      if (stopped) return;
      // Before the callback: it may stop this, or throw.
      timer = setTimeout(() => void ask(), PROGRESS_POLL_MS);
      if (progress !== undefined) callback(progress);
    };
    void ask();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  };
}

/**
 * Follows the app lock (REQ-909): calls back soon with its status, and then each time it changes, or with
 * `null` when it can't be asked. Returns the function that stops following.
 */
export type OnLockStatus = (callback: (status: LockStatusDto | null) => void) => () => void;

/** Inside the Tauri app: `lock:changed` carries nothing, so each one asks for the status. */
export const tauriOnLockStatus: OnLockStatus = (callback) => {
  let stopped = false;
  let asked = 0;
  let unlisten: (() => void) | undefined;
  const ask = async () => {
    const turn = ++asked;
    const status = await tauriInvoke<LockStatusDto>("lock_status").catch(() => null);
    if (!stopped && turn === asked) callback(status); // else a later question knows better
  };
  const follow = async () => {
    try {
      const { listen } = await import("@tauri-apps/api/event");
      const stop = await listen("lock:changed", () => void ask());
      unlisten = () => void (async () => stop())().catch(() => {});
      if (stopped) unlisten();
    } catch {
      // Rust refuses whatever is asked while locked, heard or not.
    }
    void ask();
  };
  void follow();
  return () => {
    stopped = true;
    unlisten?.();
  };
};

const LOCK_POLL_MS = 1000;

/** Over HTTP there are no events: it asks `lock_status`, one question at a time. */
export function createPollLockStatus(invoke: Invoke): OnLockStatus {
  return (callback) => {
    let stopped = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const ask = async () => {
      const status = await invoke<LockStatusDto>("lock_status").catch(() => null);
      if (stopped) return;
      timer = setTimeout(() => void ask(), LOCK_POLL_MS);
      callback(status);
    };
    void ask();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  };
}

/** A filter for the shell's file dialog, e.g. `{ name: "CSV", extensions: ["csv", "txt"] }`. */
export interface FileFilter {
  name: string;
  extensions: string[];
}

/**
 * `dialog_open_file` (docs/04 "Shell-only"): the path of one file the user picked, or `null`
 * when they cancelled. The picker is convenience, not a boundary: any webview code can send a
 * command any path, so Rust treats the path as untrusted input (bounded read, regular file).
 */
export type OpenFile = (options?: { filters?: FileFilter[] }) => Promise<string | null>;

/** Inside the Tauri app: the native open dialog (`tauri-plugin-dialog`, `dialog:allow-open`). */
export const tauriOpenFile: OpenFile = async (options = {}) => {
  try {
    // Inside the try: a failed plugin load reaches the caller as an ApiError too.
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ multiple: false, directory: false, filters: options.filters });
    return typeof picked === "string" ? picked : null;
  } catch (e) {
    // The dialog failed on this machine (a denied permission, a chunk that did not load): not the
    // core connection, which is what TRANSPORT means. Plugin rejections are strings (INTERNAL).
    throw e instanceof Error ? new ApiError("INTERNAL", e.message) : ApiError.from(e);
  }
};

/** No picker: what `createApi` uses unless its transport passes one (it never prompts by default). */
export const noOpenFile: OpenFile = async () => null;

/**
 * `dialog_open_folder` (B1, Q-backup-restore-2): the folder the user picked for a backup, or
 * `null` when they cancelled. Like a file pick, the path is untrusted input to Rust.
 */
export type OpenFolder = () => Promise<string | null>;

/** Inside the Tauri app: the native folder dialog (`open` with `directory`, `dialog:allow-open`). */
export const tauriOpenFolder: OpenFolder = async () => {
  try {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const picked = await open({ multiple: false, directory: true });
    return typeof picked === "string" ? picked : null;
  } catch (e) {
    throw e instanceof Error ? new ApiError("INTERNAL", e.message) : ApiError.from(e);
  }
};

/** No folder picker: what `createApi` uses unless its transport passes one. */
export const noOpenFolder: OpenFolder = async () => null;

/**
 * Dev only (devserver over HTTP, Q-ui-fx-networth-2): a browser cannot hand a path to the
 * server, so the developer types a path on the devserver's machine. Empty or cancelled → null.
 */
export function createPromptOpenFile(prompt: (message: string) => string | null = (m) => globalThis.prompt?.(m) ?? null): OpenFile {
  return async () => {
    const path = prompt("Path of the file on the dev server's machine")?.trim();
    return path ? path : null;
  };
}

/**
 * `dialog_save_file` (docs/04 "Shell-only", M9 E1): the path the user chose in a save dialog,
 * or `null` when they cancelled. Like `OpenFile`, the picker is convenience, not a boundary:
 * Rust checks the path it is given (DEC-902 Q5).
 */
export type SaveFile = (options?: { defaultPath?: string; filters?: FileFilter[] }) => Promise<string | null>;

/** Inside the Tauri app: the native save dialog (`tauri-plugin-dialog`, `dialog:allow-save`). */
export const tauriSaveFile: SaveFile = async (options = {}) => {
  try {
    // Inside the try: a failed plugin load reaches the caller as an ApiError too.
    const { save } = await import("@tauri-apps/plugin-dialog");
    const picked = await save(options);
    return typeof picked === "string" ? picked : null;
  } catch (e) {
    // As the open dialog: a failure on this machine is INTERNAL, not TRANSPORT.
    throw e instanceof Error ? new ApiError("INTERNAL", e.message) : ApiError.from(e);
  }
};

/** No save dialog: what `createApi` uses unless its transport passes one (it never prompts). */
export const noSaveFile: SaveFile = async () => null;

/** Dev only (devserver over HTTP): the developer types a path on the devserver's machine. */
export function createPromptSaveFile(prompt: (message: string) => string | null = (m) => globalThis.prompt?.(m) ?? null): SaveFile {
  return async () => {
    const path = prompt("Path of the CSV file to write on the dev server's machine")?.trim();
    return path ? path : null;
  };
}

/** Dev only, as [`createPromptOpenFile`]: the developer types a folder on the devserver's machine. */
export function createPromptOpenFolder(prompt: (message: string) => string | null = (m) => globalThis.prompt?.(m) ?? null): OpenFolder {
  return async () => {
    const path = prompt("Folder on the dev server's machine")?.trim();
    return path ? path : null;
  };
}
