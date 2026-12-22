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
    throw ApiError.from(e);
  }
};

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
 * Rust checks the path it is given (DEC-902 Q5). Declared by acceptance-tests; tdd builds it.
 */
export type SaveFile = (options?: { defaultPath?: string; filters?: FileFilter[] }) => Promise<string | null>;

const saveNotImplemented = () => new ApiError("NOT_IMPLEMENTED", "dialog_save_file is not implemented yet");

/** Inside the Tauri app: the native save dialog (`tauri-plugin-dialog`, `dialog:allow-save`). */
export const tauriSaveFile: SaveFile = async () => {
  throw saveNotImplemented();
};

/** No save dialog: what `createApi` uses unless its transport passes one. */
export const noSaveFile: SaveFile = async () => {
  throw saveNotImplemented();
};

/** Dev only (devserver over HTTP): the developer types a path on the devserver's machine. */
export function createPromptSaveFile(_prompt?: (message: string) => string | null): SaveFile {
  return async () => {
    throw saveNotImplemented();
  };
}
