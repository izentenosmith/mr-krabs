import { useEffect } from "react";
import { useQuery } from "@tanstack/react-query";
import { createRoute } from "@tanstack/react-router";
import { useTranslation } from "react-i18next";

import { accountsListQuery } from "@/features/accounts/queries";
import { CardPage } from "@/features/cards/CardPage";
import { appLayoutRoute } from "@/routes/tree";

function CardRoutePage() {
  const { t } = useTranslation();
  const { accountId } = cardRoute.useParams();
  const navigate = cardRoute.useNavigate();
  const accounts = useQuery(accountsListQuery("combined"));
  // A linked USD section has no page of its own: an old or hand-typed URL goes to its CLP
  // card's, replacing history (cards.md Layout, DEC-115).
  const owner = accounts.data?.find((s) => s.account.linkedAccountId === accountId)?.account.id;
  useEffect(() => {
    if (owner) void navigate({ to: "/cards/$accountId", params: { accountId: owner }, replace: true });
  }, [owner, navigate]);
  if (accounts.isPending || owner) {
    return (
      <p className="text-muted-foreground text-sm" aria-busy>
        {t("shell.loading")}
      </p>
    );
  }
  // One page per card: another card's page starts fresh (its dialogs, its focus targets).
  return <CardPage key={accountId} accountId={accountId} />;
}

/** `/cards/{accountId}`: a credit card's page, inside the app shell (cards.md). */
export const cardRoute = createRoute({
  getParentRoute: () => appLayoutRoute,
  path: "/cards/$accountId",
  component: CardRoutePage,
});
