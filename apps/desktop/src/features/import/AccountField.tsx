import { useMemo, type RefObject } from "react";
import { useQuery } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";

import { controlClass, Field } from "@/components/form/Field";
import { groupAccounts } from "@/features/accounts/groups";
import { accountsListQuery } from "@/features/accounts/queries";

import { QueryNote } from "./QueryNote";

/** The accounts a file can be of, and the chosen one while it is still live. */
export function useFileAccounts(accountId: string) {
  const accounts = useQuery(accountsListQuery("combined"));
  // "Por cobrar" keeps itself; no file is of it.
  const offered = useMemo(() => accounts.data?.filter((a) => a.account.systemRole === null) ?? [], [accounts.data]);
  return {
    query: accounts,
    offered,
    account: offered.find((a) => a.account.id === accountId)?.account,
    /** Loading, failed or none at all. */
    hasNone: offered.length === 0,
  };
}

export type FileAccounts = ReturnType<typeof useFileAccounts>;

/** "Cuenta" of Asociar columnas and of a PDF; `noneId` names why there is none to choose. */
export function AccountField({
  accounts: { query, offered, account, hasNone },
  noneId,
  primary,
  error,
  onChange,
}: {
  accounts: FileAccounts;
  noneId: string;
  primary?: RefObject<HTMLButtonElement | null>;
  error?: string;
  onChange: (accountId: string) => void;
}) {
  const { t } = useTranslation();
  return (
    <>
      <Field label={t("import.columns.account")} error={error}>
        <select value={account?.id ?? ""} onChange={(e) => onChange(e.target.value)} className={controlClass}>
          <option value="">{t("import.columns.chooseOne")}</option>
          {groupAccounts(offered).map((g) => (
            <optgroup key={g.id} label={t(`accounts.group.${g.id}`)}>
              {g.accounts.map((a) => (
                <option key={a.account.id} value={a.account.id}>
                  {a.account.name}
                </option>
              ))}
            </optgroup>
          ))}
        </select>
      </Field>
      <QueryNote query={query} id={noneId} primary={primary} />
      {query.data && hasNone && (
        <p id={noneId} className="text-muted-foreground text-xs">
          {t("import.columns.noAccounts")}
        </p>
      )}
    </>
  );
}
