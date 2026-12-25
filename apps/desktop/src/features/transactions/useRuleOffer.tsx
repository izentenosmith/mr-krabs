import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { toast } from "sonner";
import { api } from "@mr-krabs/api-client";

import { ruleStartOf, type RuleStart } from "@/features/rules/ruleForm";

const OFFER_MS = 8000; // as the undo toast (MASTER §7.2)
const OFFER_ID = "rule-offer";

/**
 * "Crear regla" after a transaction's category changed (pages/reglas.md). Rust says what the rule
 * would start with and whether one already covers it. The offer is extra: when Rust can't answer,
 * nothing shows. It leaves with the page.
 */
export function useRuleOffer() {
  const { t } = useTranslation();
  const [start, setStart] = useState<RuleStart | null>(null);
  const lastAsked = useRef(0);
  useEffect(
    () => () => {
      lastAsked.current = -1; // an answer that comes later offers nothing
      toast.dismiss(OFFER_ID);
    },
    [],
  );
  const offer = useCallback(
    async (entryId: string, category: string) => {
      const asked = ++lastAsked.current;
      const proposal = await api.rule.propose({ type: "entry", entryId }).catch(() => null);
      if (!proposal || proposal.isCovered || asked !== lastAsked.current) return;
      toast(t("rules.offer.changed", { category }), {
        id: OFFER_ID,
        duration: OFFER_MS,
        action: { label: t("rules.offer.create"), onClick: () => setStart(ruleStartOf(proposal)) },
      });
    },
    [t],
  );
  return { start, offer, close: () => setStart(null) };
}
