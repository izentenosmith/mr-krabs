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
 * when they cancelled. Only a path the user chose reaches a command (design Security).
 */
export type OpenFile = (options?: { filters?: FileFilter[] }) => Promise<string | null>;

/** Inside the Tauri app: the native open dialog (`tauri-plugin-dialog`, `dialog:allow-open`). */
export const tauriOpenFile: OpenFile = async (options = {}) => {
  const { open } = await import("@tauri-apps/plugin-dialog");
  try {
    const picked = await open({ multiple: false, directory: false, filters: options.filters });
    return typeof picked === "string" ? picked : null;
  } catch (e) {
    throw ApiError.from(e);
  }
};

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
