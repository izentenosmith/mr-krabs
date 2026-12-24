// M9 E1 acceptance (REQ-906, DEC-902 Q5), brief criterion C14: the save dialog the shell
// offers, how `createApi` hands it out, and the `tx_export_csv` call.
import { afterEach, describe, expect, it, vi } from "vitest";
import { createApi } from "./index";

afterEach(() => {
  vi.doUnmock("@tauri-apps/plugin-dialog");
  vi.resetModules();
  vi.unstubAllGlobals();
});

describe("E1 C14: dialog_save_file and tx.exportCsv", () => {
  it("e1_c14 tx.exportCsv sends tx_export_csv with the input under `input`", async () => {
    const invoke = vi.fn().mockResolvedValue({ rows: 3 });
    const api = createApi(invoke);
    const input = { query: { view: "personal" as const, accountId: "a" }, path: "/Users/x/t.csv" };
    await expect(api.tx.exportCsv(input)).resolves.toEqual({ rows: 3 });
    expect(invoke).toHaveBeenCalledWith("tx_export_csv", { input });
  });

  it("e1_c14 the Tauri save dialog answers the chosen path, and null when cancelled", async () => {
    const save = vi.fn().mockResolvedValueOnce("/Users/x/transacciones.csv").mockResolvedValueOnce(null);
    vi.doMock("@tauri-apps/plugin-dialog", () => ({ save }));
    const { tauriSaveFile } = await import("./transport");
    const options = { defaultPath: "transacciones.csv", filters: [{ name: "CSV", extensions: ["csv"] }] };
    await expect(tauriSaveFile(options)).resolves.toBe("/Users/x/transacciones.csv");
    await expect(tauriSaveFile(options)).resolves.toBeNull();
    expect(save).toHaveBeenCalledWith(options);
  });

  it("e1_c14 a save dialog that fails reaches the caller as INTERNAL", async () => {
    vi.doMock("@tauri-apps/plugin-dialog", () => ({ save: () => Promise.reject("dialog.save not allowed") }));
    const { tauriSaveFile } = await import("./transport");
    await expect(tauriSaveFile()).rejects.toMatchObject({ code: "INTERNAL", message: "dialog.save not allowed" });
  });

  it("e1_c14 the dev prompt answers the trimmed path, and null when cancelled or empty", async () => {
    const { createPromptSaveFile } = await import("./transport");
    await expect(createPromptSaveFile(() => "  /tmp/t.csv ")()).resolves.toBe("/tmp/t.csv");
    await expect(createPromptSaveFile(() => null)()).resolves.toBeNull();
    await expect(createPromptSaveFile(() => "  ")()).resolves.toBeNull();
  });

  it("e1_c14 with no save dialog the answer is null and nothing prompts", async () => {
    const prompt = vi.fn(() => "/etc/passwd.csv");
    vi.stubGlobal("prompt", prompt);
    const { noSaveFile } = await import("./transport");
    await expect(noSaveFile()).resolves.toBeNull();
    expect(prompt).not.toHaveBeenCalled();
  });

  it("e1_c14 createApi hands out the save dialog it is given, and null without one (F2)", async () => {
    const saveFile = vi.fn().mockResolvedValue("/Users/x/t.csv");
    const openFile = vi.fn();
    const openFolder = vi.fn();
    const invoke = vi.fn();
    const options = { defaultPath: "t.csv" };
    const api = createApi(invoke, openFile, openFolder, undefined, saveFile);
    await expect(api.dialog.saveFile(options)).resolves.toBe("/Users/x/t.csv");
    expect(saveFile).toHaveBeenCalledWith(options);
    expect(openFile).not.toHaveBeenCalled();
    expect(openFolder).not.toHaveBeenCalled();
    await expect(createApi(invoke).dialog.saveFile(options)).resolves.toBeNull();
  });

  it("e1_c14 inside the Tauri app the default api saves through the plugin's dialog (F2)", async () => {
    const save = vi.fn().mockResolvedValue("/Users/x/transacciones.csv");
    vi.doMock("@tauri-apps/plugin-dialog", () => ({ save }));
    vi.stubGlobal("__TAURI_INTERNALS__", {});
    const { api, transport } = await import("./index");
    expect(transport).toBe("tauri");
    await expect(api.dialog.saveFile({ defaultPath: "transacciones.csv" })).resolves.toBe("/Users/x/transacciones.csv");
    expect(save).toHaveBeenCalledWith({ defaultPath: "transacciones.csv" });
  });

  it("e1_c14 in the browser the default api prompts for a file to save, and openFolder for a folder (F30)", async () => {
    const prompt = vi.fn((message: string) => (message.includes("CSV") ? " /tmp/t.csv " : " /tmp/respaldos "));
    vi.stubGlobal("prompt", prompt);
    const { api, transport } = await import("./index");
    expect(transport).toBe("http");
    await expect(api.dialog.saveFile({ defaultPath: "t.csv" })).resolves.toBe("/tmp/t.csv");
    expect(prompt).toHaveBeenLastCalledWith("Path of the CSV file to write on the dev server's machine");
    await expect(api.dialog.openFolder()).resolves.toBe("/tmp/respaldos");
    expect(prompt).toHaveBeenLastCalledWith("Folder on the dev server's machine");
  });
});
