// A new day under a preview the user is about to confirm (Design/DEC-1047, criterion 7 of X-1029).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";

import { api, applyRow, preview, resetApi } from "./m5-rules-fixtures";
import { choose, openRules } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetApi();
  vi.useFakeTimers({ toFake: ["Date"], now: new Date(2026, 11, 30, 23, 59, 50) });
});
afterEach(() => vi.useRealTimers());

it("Aplicar a movimientos keeps its rows, its ticks and its token; the page behind is read again", async () => {
  api.rule.applyPreview.mockResolvedValueOnce(preview([applyRow("t-1", "FARMACIA SUR"), applyRow("t-2", "FARMACIA NORTE")]));
  await openRules();
  await choose("Supermercados", "Aplicar a movimientos…");
  const d = within(await screen.findByRole("dialog", { name: "Aplicar «Supermercados»" }));
  fireEvent.click(await d.findByRole("checkbox", { name: /FARMACIA NORTE/ }));
  // What a second answer would put in their place.
  api.rule.applyPreview.mockResolvedValue(preview([applyRow("t-9", "FARMACIA OESTE")], { token: "tok-2" }));
  const behind = api.rule.list.mock.calls.length;

  vi.setSystemTime(new Date(2026, 11, 31, 0, 0, 1));
  await act(async () => void window.dispatchEvent(new Event("focus")));
  await waitFor(() => expect(api.rule.list.mock.calls.length).toBe(behind + 1));

  expect(api.rule.applyPreview).toHaveBeenCalledTimes(1);
  expect(d.getAllByRole("listitem")).toHaveLength(2);
  expect(d.getByRole("checkbox", { name: /FARMACIA SUR/ })).toBeChecked();
  expect(d.getByRole("checkbox", { name: /FARMACIA NORTE/ })).not.toBeChecked();
  fireEvent.click(d.getByRole("button", { name: /^Aplicar a 1 movimiento$/ }));
  await waitFor(() => expect(api.rule.apply).toHaveBeenCalledWith({ ruleId: "r-1", entryIds: ["t-1"], token: "tok-1" }));
});
