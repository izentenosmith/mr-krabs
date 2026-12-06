// X-32 (DEC-69): the app talks to its own core over IPC (or the local devserver), so being
// offline must not pause it. TanStack's default networkMode "online" would.
import { onlineManager } from "@tanstack/react-query";

import { createAppQueryClient } from "./query-client";

afterEach(() => onlineManager.setOnline(true));

describe("createAppQueryClient offline (X-32)", () => {
  it("a query resolves while the Mac is offline", async () => {
    onlineManager.setOnline(false);
    const client = createAppQueryClient();
    const queryFn = vi.fn().mockResolvedValue("tree");
    await expect(client.fetchQuery({ queryKey: ["x"], queryFn })).resolves.toBe("tree");
    expect(queryFn).toHaveBeenCalledTimes(1);
  });

  it("a mutation runs while the Mac is offline", async () => {
    onlineManager.setOnline(false);
    const client = createAppQueryClient();
    const mutationFn = vi.fn().mockResolvedValue("saved");
    const mutation = client.getMutationCache().build(client, { mutationFn });
    await expect(mutation.execute(undefined)).resolves.toBe("saved");
    expect(mutationFn).toHaveBeenCalledTimes(1);
  });

  it("sets networkMode always for queries and mutations, and keeps the retry policy", () => {
    const { queries } = createAppQueryClient().getDefaultOptions();
    expect(queries?.networkMode).toBe("always");
    expect(createAppQueryClient().getDefaultOptions().mutations?.networkMode).toBe("always");
    expect(typeof queries?.retry).toBe("function");
  });
});
