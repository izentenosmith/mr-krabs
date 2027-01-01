import { beforeEach, expect, it, vi } from "vitest";

const start = async () => {
  vi.resetModules(); // as when the app opens
  const { default: i18n } = await import("./index");
  return { i18n, ...(await import("./language")) };
};
beforeEach(() => localStorage.clear());

it("starts in the language last shown here, before the household is known", async () => {
  const first = await start();
  first.applyHouseholdLanguage("en"); // nobody chose: it is the household's
  expect((await start()).i18n.language).toBe("en");
});

it("having shown a language is no choice: the household's still applies", async () => {
  localStorage.setItem("mrk.shownLanguage", "en");
  const next = await start();
  expect(next.i18n.language).toBe("en");
  next.applyHouseholdLanguage("es-CL");
  expect(next.i18n.language).toBe("es-CL");
});

it("a language chosen here wins over the one last shown", async () => {
  const first = await start();
  first.chooseLanguage("es-CL");
  first.rememberShownLanguage("en");
  expect((await start()).i18n.language).toBe("es-CL");
});
