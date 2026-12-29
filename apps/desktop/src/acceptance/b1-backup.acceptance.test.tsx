// M9 B1 (REQ-903, REQ-904) acceptance: Ajustes → Respaldo (pages/settings.md "M9: Respaldo",
// DEC-908), through the whole App against a mocked `api`. Tests act only through what a user
// sees (labels, roles, text).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type BackupDto, type RestoreDto, type SettingsDto } from "@mr-krabs/api-client";

import { expectNoAxeViolations } from "@/test/axe";

import { renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  settings: { get: vi.fn(), update: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  dialog: { openFile: vi.fn(), openFolder: vi.fn() },
  backup: { create: vi.fn(), restore: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const PASS = "correct horse battery";
const FOLDER = "/Users/persona/Library/Mobile Documents/com~apple~CloudDocs/Respaldos";
const FILE = `${FOLDER}/mrkrabs-20261222-130000.mrkbackup`;

const settings: SettingsDto = { baseCurrency: "CLP", locale: "es-CL", budgetMode: "per_installment" };
const created: BackupDto = { fileName: "mrkrabs-20261222-130000.mrkbackup", schemaVersion: 3, appVersion: "0.1.0" };
const restored: RestoreDto = {
  backupSchemaVersion: 3,
  schemaVersion: 3,
  preRestoreFileName: "mrkrabs.pre-restore-20261222T130000123Z.sqlite",
};

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => ((resolve = res), (reject = rej)));
  return { promise, resolve, reject };
}

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.settings.get.mockResolvedValue(settings);
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.dialog.openFolder.mockResolvedValue(FOLDER);
  api.dialog.openFile.mockResolvedValue(FILE);
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(() => vi.resetAllMocks());

const card = async () => (await screen.findByRole("heading", { level: 3, name: "Respaldo" })).closest("section")!;
const createButton = async () => within(await card()).getByRole("button", { name: "Crear respaldo…" });
const restoreButton = async () => within(await card()).getByRole("button", { name: "Restaurar…" });

async function openCreate() {
  fireEvent.click(await createButton());
  return screen.findByRole("dialog", { name: "Crear respaldo" });
}

function typePassphrases(dialog: HTMLElement, first: string, second = first) {
  fireEvent.change(within(dialog).getByLabelText("Contraseña"), { target: { value: first } });
  fireEvent.change(within(dialog).getByLabelText("Repetir contraseña"), { target: { value: second } });
}

async function openRestore() {
  fireEvent.click(await restoreButton());
  return screen.findByRole("alertdialog", { name: "¿Restaurar este respaldo?" });
}

/** Everything the app keeps around: query and mutation caches, local and session storage. */
function kept(qc: ReturnType<typeof testQueryClient>) {
  return JSON.stringify([
    qc.getQueryCache().getAll().map((q) => [q.queryKey, q.state.data]),
    qc.getMutationCache().getAll().map((m) => m.state.variables),
    { ...localStorage },
    { ...sessionStorage },
  ]);
}

describe("B1 — Ajustes → Respaldo", () => {
  it("the third card, after Hogar, offers Crear respaldo… and Restaurar…; no axe violations", async () => {
    renderApp("/settings");
    const c = await card();
    const titles = screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent);
    expect(titles.indexOf("Respaldo")).toBe(titles.indexOf("Hogar") + 1);
    expect(
      within(c).getByText(
        "Guarda una copia cifrada de todos los datos en la carpeta que elijas (por ejemplo, iCloud Drive).",
      ),
    ).toBeInTheDocument();
    expect(within(c).getByRole("button", { name: "Crear respaldo…" })).toBeInTheDocument();
    expect(within(c).getByRole("button", { name: "Restaurar…" })).toBeInTheDocument();
    await expectNoAxeViolations();
  });

  it("the card says what a backup keeps of an import under review, under its description, in both languages (DEC-936)", async () => {
    const { default: i18n } = await import("@/i18n");
    const line = async (card: string, desc: RegExp) => {
      const c = (await screen.findByRole("heading", { level: 3, name: card })).closest("section")!;
      return within(c).getByText(desc).nextElementSibling?.textContent;
    };
    renderApp("/settings");
    expect(await line("Respaldo", /^Guarda una copia cifrada/)).toBe(
      "Si creas un respaldo con una importación en revisión, el archivo conserva su texto del banco, aunque después termines o descartes la revisión.",
    );
    await act(async () => void (await i18n.changeLanguage("en")));
    try {
      expect(await line("Backup", /^Save an encrypted copy/)).toBe(
        "If you create a backup while an import is under review, the file keeps its bank text, even if you later finish or discard the review.",
      );
    } finally {
      await act(async () => void (await i18n.changeLanguage("es-CL")));
    }
  });

  it("REQ-903: folder pick → passphrase twice with the unrecoverable warning → backup_create; the file name shows and focus returns", async () => {
    const qc = testQueryClient();
    renderApp("/settings", qc);
    const dialog = await openCreate();
    expect(api.dialog.openFolder).toHaveBeenCalledOnce();
    expect(within(dialog).getByText("Carpeta: Respaldos")).toBeInTheDocument();
    expect(
      within(dialog).getByText(
        "Si olvidas esta contraseña no hay forma de recuperar el respaldo. Nadie puede restablecerla.",
      ),
    ).toBeInTheDocument();
    expect(within(dialog).getByLabelText("Contraseña")).toHaveFocus();
    expect(within(dialog).getByLabelText("Contraseña")).toHaveAttribute("type", "password");
    await expectNoAxeViolations();

    const answer = deferred<BackupDto>();
    api.backup.create.mockReturnValueOnce(answer.promise);
    typePassphrases(dialog, PASS);
    const submit = within(dialog).getByRole("button", { name: "Crear respaldo" });
    fireEvent.click(submit);
    await waitFor(() => expect(api.backup.create).toHaveBeenCalledWith({ folder: FOLDER, passphrase: PASS }));

    // In flight (R4): aria-disabled + aria-busy, never native disabled; a second submit sends nothing.
    const busy = within(dialog).getByRole("button", { name: /Cifrando…/ });
    expect(busy).toHaveAttribute("aria-disabled", "true");
    expect(busy).not.toBeDisabled();
    expect(within(dialog).getByLabelText("Contraseña")).not.toBeDisabled();
    expect(dialog.querySelector("form")).toHaveAttribute("aria-busy", "true");
    fireEvent.click(busy);
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(api.backup.create).toHaveBeenCalledOnce();
    expect(screen.getByRole("dialog", { name: "Crear respaldo" })).toBeInTheDocument();

    await act(async () => answer.resolve(created));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(within(await card()).getByRole("status")).toHaveTextContent(
      "Respaldo guardado: mrkrabs-20261222-130000.mrkbackup",
    );
    expect(within(await card()).getByRole("status")).not.toHaveTextContent("Respaldos/");
    await waitFor(() => expect(screen.getByRole("button", { name: "Crear respaldo…" })).toHaveFocus());
    // Never stored (DEC-902 Q4): nothing the app keeps holds the passphrase.
    expect(kept(qc)).not.toContain(PASS);
  });

  it("mismatched or empty passphrases block submission; nothing is sent", async () => {
    renderApp("/settings");
    const dialog = await openCreate();
    typePassphrases(dialog, PASS, `${PASS}x`);
    fireEvent.click(within(dialog).getByRole("button", { name: "Crear respaldo" }));
    expect(await within(dialog).findByText("Las contraseñas no coinciden.")).toBeInTheDocument();
    typePassphrases(dialog, "", "");
    fireEvent.click(within(dialog).getByRole("button", { name: "Crear respaldo" }));
    expect((await within(dialog).findAllByText("Este campo es obligatorio")).length).toBeGreaterThan(0);
    expect(api.backup.create).not.toHaveBeenCalled();
  });

  it("DEC-907: Rust's too-short passphrase shows under Contraseña, and the dialog stays", async () => {
    renderApp("/settings");
    const dialog = await openCreate();
    api.backup.create.mockRejectedValueOnce(
      new ApiError("VALIDATION", "too short", { passphrase: "errors.field.passphraseTooShort" }),
    );
    typePassphrases(dialog, "corto");
    fireEvent.click(within(dialog).getByRole("button", { name: "Crear respaldo" }));
    expect(await within(dialog).findByText("La contraseña debe tener al menos 8 caracteres.")).toBeInTheDocument();
    expect(within(dialog).getByLabelText("Contraseña")).toHaveAttribute("aria-invalid", "true");
    await waitFor(() => expect(within(dialog).getByLabelText("Contraseña")).toHaveFocus());
  });

  it("a failed backup keeps the dialog open with the error, focused", async () => {
    renderApp("/settings");
    const dialog = await openCreate();
    api.backup.create.mockRejectedValueOnce(new ApiError("INTERNAL", "io: PermissionDenied"));
    typePassphrases(dialog, PASS);
    fireEvent.click(within(dialog).getByRole("button", { name: "Crear respaldo" }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent("Algo salió mal. Intenta de nuevo.");
    await waitFor(() => expect(alert.closest("[tabindex='-1']")).toHaveFocus());
    expect(within(dialog).getByLabelText("Contraseña")).toHaveValue(PASS);
  });

  it("a cancelled folder or file pick sends no command and opens no dialog", async () => {
    api.dialog.openFolder.mockResolvedValueOnce(null);
    api.dialog.openFile.mockResolvedValueOnce(null);
    renderApp("/settings");
    fireEvent.click(await createButton());
    await waitFor(() => expect(api.dialog.openFolder).toHaveBeenCalledOnce());
    fireEvent.click(await restoreButton());
    await waitFor(() => expect(api.dialog.openFile).toHaveBeenCalledOnce());
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    expect(api.backup.create).not.toHaveBeenCalled();
    expect(api.backup.restore).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.getByRole("button", { name: "Restaurar…" })).toHaveFocus());
  });

  it("REQ-904: restore asks for confirmation (focus on Cancelar), sends backup_restore, then every query refetches", async () => {
    const success = vi.spyOn(toast, "success");
    const qc = testQueryClient();
    renderApp("/settings", qc);
    const dialog = await openRestore();
    expect(api.dialog.openFile).toHaveBeenCalledWith({ filters: [{ name: "Mr Krabs", extensions: ["mrkbackup"] }] });
    expect(
      within(dialog).getByText(
        "Se reemplazarán todos los datos actuales por los del respaldo mrkrabs-20261222-130000.mrkbackup. Se guardará una copia de los datos actuales en la carpeta de la aplicación.",
      ),
    ).toBeInTheDocument();
    await waitFor(() => expect(within(dialog).getByRole("button", { name: "Cancelar" })).toHaveFocus());
    expect(
      within(dialog).getByText(
        "Si olvidas esta contraseña no hay forma de recuperar el respaldo. Nadie puede restablecerla.",
      ),
    ).toBeInTheDocument();
    await expectNoAxeViolations();

    // Another page's cached data, not shown now: it must not survive the restore.
    qc.setQueryData(["another-page"], "before the restore");
    const bootstrapsBefore = api.app.bootstrap.mock.calls.length;
    const settingsBefore = api.settings.get.mock.calls.length;
    const answer = deferred<RestoreDto>();
    api.backup.restore.mockReturnValueOnce(answer.promise);
    fireEvent.change(within(dialog).getByLabelText("Contraseña"), { target: { value: PASS } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Restaurar" }));
    await waitFor(() => expect(api.backup.restore).toHaveBeenCalledWith({ path: FILE, passphrase: PASS }));
    const busy = within(dialog).getByRole("button", { name: /Restaurando…/ });
    expect(busy).toHaveAttribute("aria-disabled", "true");
    expect(busy).not.toBeDisabled();
    fireEvent.click(busy);
    expect(api.backup.restore).toHaveBeenCalledOnce();

    // As in the real app: the reset bootstrap stays in flight, so the shell remounts the page.
    const reboot = deferred<typeof withHousehold>();
    api.app.bootstrap.mockReturnValueOnce(reboot.promise);
    await act(async () => answer.resolve(restored));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    // The plain toast: no success icon (Design/DEC-1007).
    const message = await screen.findByText("Datos restaurados desde el respaldo.");
    expect(message.closest("[data-sonner-toast]")?.querySelector("[data-icon]")).toBeNull();
    expect(success).not.toHaveBeenCalled();
    await waitFor(() => expect(api.app.bootstrap.mock.calls.length).toBeGreaterThan(bootstrapsBefore));
    await act(async () => reboot.resolve(withHousehold));
    await waitFor(() => expect(api.settings.get.mock.calls.length).toBeGreaterThan(settingsBefore));
    await waitFor(() => expect(screen.getByRole("button", { name: "Restaurar…" })).toHaveFocus());
    expect(qc.getQueryData(["another-page"])).toBeUndefined();
    expect(kept(qc)).not.toContain(PASS);
  });

  it.each([
    ["BACKUP_PASSPHRASE", "La contraseña no es correcta o el archivo está dañado."],
    ["BACKUP_TOO_NEW", "Este respaldo es de una versión más nueva de Mr Krabs. Actualiza la aplicación para restaurarlo."],
    ["BACKUP_INVALID", "El archivo no es un respaldo válido de Mr Krabs."],
  ] as const)("a refused restore (%s) stays in the dialog with its message; no query refetches", async (code, text) => {
    renderApp("/settings");
    const dialog = await openRestore();
    const bootstraps = api.app.bootstrap.mock.calls.length;
    api.backup.restore.mockRejectedValueOnce(new ApiError(code, "refused"));
    fireEvent.change(within(dialog).getByLabelText("Contraseña"), { target: { value: "mal" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Restaurar" }));
    const alert = await within(dialog).findByRole("alert");
    expect(alert).toHaveTextContent(text);
    await waitFor(() => expect(alert.closest("[tabindex='-1']")).toHaveFocus());
    expect(screen.getByRole("alertdialog")).toBeInTheDocument();
    expect(api.app.bootstrap.mock.calls.length).toBe(bootstraps);
  });

  it("English copy exists for the card (no es-CL fallback)", async () => {
    // The household's locale applies at bootstrap (i18n/language.ts), so English comes from it.
    api.app.bootstrap.mockResolvedValue({
      ...withHousehold,
      household: { ...withHousehold.household!, locale: "en" },
      settings: { ...withHousehold.settings!, locale: "en" },
    });
    api.settings.get.mockResolvedValue({ ...settings, locale: "en" });
    const { default: i18n } = await import("@/i18n");
    await act(async () => void (await i18n.changeLanguage("en")));
    try {
      renderApp("/settings");
      expect(await screen.findByRole("heading", { level: 3, name: "Backup" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Create backup…" })).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Restore…" })).toBeInTheDocument();
    } finally {
      await act(async () => void (await i18n.changeLanguage("es-CL")));
    }
  });
});
