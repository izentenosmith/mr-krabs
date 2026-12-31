import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api } from "@mr-krabs/api-client";

import { ruleStartOf, type RuleStart } from "@/features/rules/ruleForm";
import { useIsShown } from "@/features/rules/useActionError";

const OFFER_MS = 8000; // as the undo toast (MASTER §7.2)

/**
 * "Crear regla" after a transaction's category changed (pages/reglas.md). Rust says what the rule
 * would start with and whether one already covers it. The offer is extra: when Rust can't answer,
 * nothing shows. It leaves with the page.
 */
export function useRuleOffer() {
  const { t } = useTranslation();
  const [start, setStart] = useState<RuleStart | null>(null);
  const shown = useIsShown();
  const lastAsked = useRef(0);
  // Each offer is a toast of its own: sonner removes a dismissed one some frames later, along with
  // any shown meanwhile under the same id.
  const shownOffer = useRef<string | number | undefined>(undefined);
  /** Takes the offer away: the transaction changed again, was deleted, or the page is left. */
  const withdraw = useCallback(() => {
    lastAsked.current += 1; // an answer still on its way offers nothing
    // Without an id sonner would dismiss every toast.
    if (shownOffer.current !== undefined) toast.dismiss(shownOffer.current);
    shownOffer.current = undefined;
  }, []);
  useEffect(() => withdraw, [withdraw]);
  const offer = async (entryId: string, category: string) => {
    if (!shown.current) return;
    withdraw();
    const asked = lastAsked.current;
    const proposal = await api.rule.propose({ type: "entry", entryId }).catch(() => null);
    if (!proposal || proposal.isCovered || asked !== lastAsked.current) return;
    shownOffer.current = toast(t("rules.offer.changed", { category }), {
      duration: OFFER_MS,
      action: {
        label: t("rules.offer.create"),
        onClick: () => {
          // As focus leaves the toast sonner returns it to what had it before, here the row. Let it do so
          // now: later, it would take it from the dialog as that opens.
          (document.activeElement as HTMLElement | null)?.blur();
          setStart(ruleStartOf(proposal));
        },
      },
    });
  };
  return { start, offer, withdraw, close: () => setStart(null) };
}
