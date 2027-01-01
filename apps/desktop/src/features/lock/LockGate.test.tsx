// The lock's gate alone (REQ-909), with the client's answers in the order each test gives them. What the
// whole app does behind the lock is in acceptance/app-lock.acceptance.test.tsx.
import { useEffect, useState, type ReactNode } from "react";
import { QueryClientProvider, useQuery } from "@tanstack/react-query";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { ApiError, type LockStatusDto } from "@mr-krabs/api-client";

import { Dialog, DialogContent, DialogTitle } from "@/components/ui/dialog";
import "@/i18n";
import { createAppQueryClient } from "@/lib/query-client";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";

import { LockGate } from "./LockGate";

const lock = vi.hoisted(() => ({ status: vi.fn(), unlock: vi.fn(), onStatus: vi.fn() }));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({ ...(await importOriginal<object>()), api: { lock } }));

const unlocked: LockStatusDto = { state: "unlocked", problem: null };
const locked: LockStatusDto = { state: "locked", problem: null };

let follower: (status: LockStatusDto | null) => void;
beforeEach(() => void lock.onStatus.mockImplementation((tell) => ((follower = tell), () => {})));

const hears = (status: LockStatusDto | null) => act(async () => follower(status));
const settle = () => act(() => new Promise<void>((done) => setTimeout(done, 20)));
const title = () => screen.queryByRole("heading", { name: "Mr Krabs está bloqueado" });
const press = () => act(async () => void fireEvent.click(screen.getByRole("button", { name: "Desbloquear" })));
const renderGate = (app: ReactNode) =>
  render(
    <QueryClientProvider client={createAppQueryClient()}>
      <LockGate>{app}</LockGate>
    </QueryClientProvider>,
  );

it("an older answer to the unlock never shows the page after a newer lock", async () => {
  let answer!: (status: LockStatusDto) => void;
  lock.unlock.mockReturnValue(new Promise((resolve) => (answer = resolve)));
  lock.status.mockResolvedValue(locked);
  renderGate(<p>Cuenta inventada</p>);
  await hears(locked);
  await press();
  await hears(unlocked);
  await hears(locked); // locked again at once
  await act(async () => answer(unlocked));
  expect(title()).toBeInTheDocument();
  expect(screen.queryByText("Cuenta inventada")?.closest("[hidden]")).not.toBeNull();
});

it("a read its screen froze, refused while locked, is read after unlocking", async () => {
  const read = vi.fn().mockRejectedValueOnce(new ApiError("APP_LOCKED", "x")).mockResolvedValue("leído");
  // As the preview of undoing an import: never again under the person's eyes.
  function Preview() {
    const { data } = useQuery({ queryKey: ["preview"], queryFn: read, staleTime: Infinity, refetchOnWindowFocus: false });
    return <p>{data ?? "Cargando…"}</p>;
  }
  renderGate(<Preview />);
  await hears(unlocked); // Rust has locked, and the page hasn't heard
  await hears(locked);
  await settle();
  await hears(unlocked);
  await settle();
  expect(screen.getByText("leído")).toBeInTheDocument();
  // What it has is frozen still.
  await hears(locked);
  await hears(unlocked);
  await settle();
  expect(read).toHaveBeenCalledTimes(2);
});

it("a dialog that opens behind the lock leaves the lock screen to a screen reader", async () => {
  let ask!: () => void;
  // As an import that turns out to need the file's password.
  function Import() {
    const [isOpen, setOpen] = useState(false);
    useEffect(() => void (ask = () => setOpen(true)), []);
    return (
      <Dialog open={isOpen}>
        <DialogContent aria-describedby={undefined}>
          <DialogTitle>Contraseña del archivo</DialogTitle>
        </DialogContent>
      </Dialog>
    );
  }
  renderGate(
    <>
      <button>Una fila</button>
      <Import />
    </>,
  );
  await hears(unlocked);
  act(() => screen.getByRole("button", { name: "Una fila" }).focus());
  await hears(locked);
  await act(async () => ask());
  await settle();
  expect(title()).toBeInTheDocument();
  expect(screen.getByRole("button", { name: "Desbloquear" })).toHaveAccessibleDescription(/Touch ID/);
  expect(screen.getByRole("button", { name: "Desbloquear" })).toHaveFocus();
  await hears(unlocked);
  // And then the keyboard is in it, not on the page behind it.
  expect(await screen.findByRole("dialog", { name: "Contraseña del archivo" })).toHaveFocus();
});

it("an unlock that fails for a reason nobody knows says it couldn't be unlocked", async () => {
  lock.unlock.mockRejectedValue(new Error("gone"));
  renderGate(<p>Cuenta inventada</p>);
  await hears(locked);
  await press();
  expect(screen.getByRole("alert")).toHaveTextContent("No se pudo desbloquear.");
  expect(screen.getByRole("button", { name: "Desbloquear" })).not.toHaveAttribute("aria-disabled", "true");
});

it("a status that can't be had opens the app at the start, and leaves it locked once it was", async () => {
  renderGate(<p>Cuenta inventada</p>);
  expect(screen.queryByText("Cuenta inventada")).not.toBeInTheDocument();
  await hears(null);
  expect(screen.getByText("Cuenta inventada")).toBeInTheDocument();
  await hears(locked);
  await hears(null);
  expect(title()).toBeInTheDocument();
});

it("a reread refused while locked shows no error, not even while it is read again", async () => {
  let answer!: (text: string) => void;
  const read = vi
    .fn()
    .mockResolvedValueOnce("lo de antes")
    .mockRejectedValueOnce(new ApiError("APP_LOCKED", "x"))
    .mockReturnValueOnce(new Promise((resolve) => (answer = resolve)));
  function List() {
    const { data, isError, refetch } = useQuery({ queryKey: ["list"], queryFn: read });
    return <button onClick={() => void refetch()}>{isError ? "Reintentar" : data}</button>;
  }
  renderGate(<List />);
  await hears(unlocked);
  await settle();
  await act(async () => void fireEvent.click(screen.getByText("lo de antes"))); // Rust has locked
  await settle();
  await hears(locked);
  await hears(unlocked);
  expect(screen.getByText("lo de antes")).toBeInTheDocument();
  await act(async () => answer("lo de ahora"));
  expect(await screen.findByText("lo de ahora")).toBeInTheDocument();
});

describe("before an approval shows the page, it is asked whether it still holds", () => {
  const hidden = () => {
    expect(title()).toBeInTheDocument();
    expect(screen.queryByText("Cuenta inventada")?.closest("[hidden]")).not.toBeNull();
  };
  async function approved() {
    lock.unlock.mockResolvedValue(unlocked);
    renderGate(<p>Cuenta inventada</p>);
    await hears(unlocked);
    await hears(locked);
  }

  it("if it locked again and nobody has said so yet, the page stays hidden", async () => {
    await approved();
    lock.status.mockResolvedValue(locked);
    await press();
    hidden();
  });

  it("if that can't be had, the page stays hidden and it can be tried again", async () => {
    await approved();
    lock.status.mockRejectedValue(new Error("gone"));
    await press();
    hidden();
    expect(screen.getByRole("alert")).toHaveTextContent("No se pudo desbloquear.");
  });

  it("if it locks while that is asked, it is asked again", async () => {
    await approved();
    let first!: (status: LockStatusDto) => void;
    lock.status.mockReturnValueOnce(new Promise((resolve) => (first = resolve))).mockResolvedValue(locked);
    await press();
    await hears(locked);
    await act(async () => first(unlocked));
    hidden();
  });
});

it("a dialog that closes behind the lock gives focus back to what opened it", async () => {
  let close!: () => void;
  function Page() {
    const [isOpen, setOpen] = useState(false);
    const focus = useFocusAfterRefetch([], 0, () => false);
    close = () => (setOpen(false), focus.closed());
    return (
      <main>
        <h1>Cuentas</h1>
        <button onClick={() => (focus.opened(), setOpen(true))}>Nueva cuenta</button>
        {isOpen && <input aria-label="Nombre" />}
      </main>
    );
  }
  renderGate(<Page />);
  await hears(unlocked);
  const opener = screen.getByRole("button", { name: "Nueva cuenta" });
  act(() => opener.focus());
  fireEvent.click(opener);
  act(() => screen.getByLabelText("Nombre").focus());
  await hears(locked);
  await act(async () => close());
  await settle();
  await hears(unlocked);
  expect(opener).toHaveFocus();
});
