import { useId, useMemo, useRef, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { MoreHorizontal } from "lucide-react";
import type { TFunction } from "i18next";
import { api, ApiError, type ImportMappingDto, type ImportProfileDto, type ImportTarget } from "@mr-krabs/api-client";

import { CutText } from "@/components/CutText";
import { focusPageTitle } from "@/components/PageTitle";
import { Button } from "@/components/ui/button";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { useFocusAfterRefetch } from "@/lib/focusAfterRefetch";

import { ChangeMappingDialog } from "./ChangeMappingDialog";
import type { RuleNames } from "./names";
import { mappingsQuery, profilesQuery, useRuleData } from "./queries";
import { useRowFocus, WindowList, type RevealRef } from "./RowList";
import { ScopeLabel } from "./ScopeLabel";
import { EmptyLine, SectionCard } from "./SectionCard";
import { useActionError } from "./useActionError";

/** The side or the part of the sheet a remembered name is for, when it is for one. */
function partOf(t: TFunction, m: ImportMappingDto) {
  if (m.part) return t(`rules.mappings.${m.part}`);
  return m.appliesTo === "both" ? undefined : t(`rules.mappings.${m.appliesTo}`);
}

/** "Varios (cargos)": the name in titles and accessible names. */
function nameOf(t: TFunction, m: ImportMappingDto) {
  const part = partOf(t, m);
  return part ? t("rules.mappings.namePart", { name: m.name, part }) : m.name;
}

interface Group {
  id: string;
  /** Missing when this version can't read the format. */
  profile?: ImportProfileDto;
  items: ImportMappingDto[];
}

/** By saved format, in Rust's order; formats that aren't listed come last. */
function groupsOf(mappings: ImportMappingDto[], profiles: ImportProfileDto[]): Group[] {
  const known = new Set(profiles.map((p) => p.id));
  const groups: Group[] = profiles.map((profile) => ({
    id: profile.id,
    profile,
    items: mappings.filter((m) => m.profileId === profile.id),
  }));
  groups.push({ id: "unknown", items: mappings.filter((m) => !known.has(m.profileId)) });
  return groups.filter((g) => g.items.length > 0);
}

/** pages/reglas.md "Categorías recordadas". */
export function MappingsSection() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const mappings = useQuery(mappingsQuery);
  const profiles = useQuery(profilesQuery);
  const data = useRuleData();
  const groups = useMemo(() => groupsOf(mappings.data ?? [], profiles.data ?? []), [mappings.data, profiles.data]);
  const ids = useMemo(() => groups.flatMap((g) => g.items.map((m) => m.id)), [groups]);
  const { lists, focusRow } = useRowFocus();
  const focusAfter = useFocusAfterRefetch(ids, mappings.dataUpdatedAt, focusRow);
  const actionError = useActionError();
  const [changing, setChanging] = useState<{ mapping: ImportMappingDto; profile?: ImportProfileDto } | null>(null);
  const forgetting = useRef(false);
  const refresh = () => qc.invalidateQueries({ queryKey: mappingsQuery.queryKey });

  const close = () => {
    if (changing) focusAfter.closed({ target: changing.mapping.id, fallback: focusPageTitle });
    setChanging(null);
  };
  const save = async (id: string, target: ImportTarget) => {
    try {
      await api.importMapping.update({ id, target });
    } catch (raw) {
      if (ApiError.from(raw).code === "NOT_FOUND") void refresh();
      throw raw;
    }
    focusAfter.arm(id, focusPageTitle);
    close();
    void refresh();
  };
  const forget = async (m: ImportMappingDto, menu: HTMLElement) => {
    if (forgetting.current) return; // one at a time (MASTER §7.3 R5)
    forgetting.current = true;
    focusAfter.opened(menu);
    try {
      await api.importMapping.delete(m.id).catch((raw: unknown) => {
        if (ApiError.from(raw).code !== "NOT_FOUND") throw raw; // already forgotten
      });
      focusAfter.arm(m.id, focusPageTitle);
      await refresh();
    } catch (raw) {
      actionError(raw);
    } finally {
      forgetting.current = false;
    }
  };

  return (
    <>
      <SectionCard focusTitle queries={[mappings, profiles, ...data.queries]}>
        {() =>
          groups.length === 0 ? (
            <EmptyLine>{t("rules.mappings.empty")}</EmptyLine>
          ) : (
            groups.map((g) => (
              <MappingGroup
                key={g.id}
                group={g}
                names={data.names}
                lists={lists}
                onChange={(mapping, opener) => {
                  focusAfter.opened(opener);
                  setChanging({ mapping, profile: g.profile });
                }}
                onForget={(m, menu) => void forget(m, menu)}
              />
            ))
          )
        }
      </SectionCard>
      {changing && (
        <ChangeMappingDialog
          mapping={changing.mapping}
          profile={changing.profile}
          name={nameOf(t, changing.mapping)}
          accounts={data.accounts}
          categories={data.categories}
          names={data.names}
          onSubmit={(target) => save(changing.mapping.id, target)}
          onClose={close}
          onCloseAutoFocus={focusAfter.onCloseAutoFocus}
        />
      )}
    </>
  );
}

function MappingGroup({
  group,
  names,
  lists,
  onChange,
  onForget,
}: {
  group: Group;
  names: RuleNames;
  lists: RevealRef;
  onChange: (m: ImportMappingDto, opener: HTMLElement) => void;
  onForget: (m: ImportMappingDto, menu: HTMLElement) => void;
}) {
  const { t } = useTranslation();
  const caption = useId();
  return (
    <div className="not-first:border-t">
      <p id={caption} className="text-muted-foreground flex items-center gap-2 p-2 text-xs font-medium">
        <span className="min-w-0 break-words">{group.profile?.name ?? t("rules.mappings.unknownFormat")}</span>
        {group.profile && <ScopeLabel scope={group.profile.scope} />}
      </p>
      <WindowList items={group.items} rowHeight={49} lists={lists} aria-labelledby={caption}>
        {(m) => <MappingRow mapping={m} names={names} onChange={onChange} onForget={onForget} />}
      </WindowList>
    </div>
  );
}

function MappingRow({
  mapping: m,
  names,
  onChange,
  onForget,
}: {
  mapping: ImportMappingDto;
  names: RuleNames;
  onChange: (m: ImportMappingDto, opener: HTMLElement) => void;
  onForget: (m: ImportMappingDto, menu: HTMLElement) => void;
}) {
  const { t } = useTranslation();
  const menu = useRef<HTMLButtonElement>(null);
  const part = partOf(t, m);
  const target = (m.target.type === "category" ? names.category(m.target.categoryId) : names.account(m.target.accountId)).name;
  return (
    <div className="flex items-center gap-2 p-2 text-sm">
      <CutText className="min-w-0 flex-1">
        {part ? t("rules.mappings.itemPart", { name: m.name, part, target }) : t("rules.mappings.item", { name: m.name, target })}
      </CutText>
      <Button
        variant="outline"
        size="sm"
        data-row-focus={m.id}
        aria-label={t("rules.mappings.changeName", { name: nameOf(t, m) })}
        onClick={(e) => onChange(m, e.currentTarget)}
      >
        {t("rules.mappings.change")}
      </Button>
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button ref={menu} variant="ghost" size="icon" className="size-8" aria-label={t("rules.more", { name: nameOf(t, m) })}>
            <MoreHorizontal aria-hidden />
          </Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent align="end">
          <DropdownMenuItem onSelect={() => onForget(m, menu.current!)}>{t("rules.mappings.forget")}</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>
    </div>
  );
}
