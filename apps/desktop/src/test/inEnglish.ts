import { act } from "@testing-library/react";

import i18n from "@/i18n";

/** Switches the open page to English for `check`, then back to es-CL. */
export async function inEnglish(check: () => unknown): Promise<void> {
  await act(async () => void (await i18n.changeLanguage("en")));
  try {
    await check();
  } finally {
    await act(async () => void (await i18n.changeLanguage("es-CL")));
  }
}
