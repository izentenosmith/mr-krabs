import { useState, type ComponentProps } from "react";
import { defaultFilter } from "cmdk";
import { CheckIcon, ChevronsUpDownIcon } from "lucide-react";

import { CUT_ROW, CutText } from "@/components/CutText";
import { Command, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList } from "@/components/ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { fold } from "@/lib/fold";
import { cn } from "@/lib/utils";

import { controlClass, fieldLabelId } from "./Field";

export interface SearchSelectOption {
  value: string;
  label: string;
  /** The heading it is listed under; options of one group come together. */
  group?: string;
  /** What tells two groups with the same heading apart; else the heading does. */
  groupId?: string;
}

export interface SearchSelectProps
  extends Omit<ComponentProps<"button">, "value" | "onChange" | "children"> {
  value: string;
  onChange: (value: string) => void;
  options: SearchSelectOption[];
  /** Shown when `value` matches no option. */
  placeholder: string;
  searchPlaceholder: string;
  emptyText: string;
}

/** Matches the visible label only, never the hidden id (DEC-1032), without accents (DEC-1033). */
const byLabel = (_id: string, search: string, [label = ""]: string[] = []) =>
  defaultFilter(fold(label), fold(search));

/**
 * Searchable select for long lists (MASTER §7.1): shadcn's combobox, a Popover + Command.
 * The trigger takes `Field`'s `id` and aria props, so the label names it.
 */
export function SearchSelect({
  value,
  onChange,
  options,
  placeholder,
  searchPlaceholder,
  emptyText,
  className,
  ...trigger
}: SearchSelectProps) {
  const [open, setOpen] = useState(false);
  const label = trigger["aria-label"];
  // The popover and its list have the trigger's name: its own, or its `Field` label's.
  const named = label ? { "aria-label": label } : { "aria-labelledby": trigger.id && fieldLabelId(trigger.id) };
  const selected = options.find((o) => o.value === value);
  const item = (o: SearchSelectOption) => (
    <CommandItem
      key={o.value}
      // cmdk reads "" as "nothing highlighted", which stops the arrows and Enter.
      value={`=${o.value}`}
      keywords={[o.label]}
      onSelect={() => {
        onChange(o.value);
        setOpen(false);
      }}
    >
      <CheckIcon aria-hidden className={cn("size-4", o.value === value ? "opacity-100" : "opacity-0")} />
      {o.label}
    </CommandItem>
  );
  const groups = new Map<string, { heading: string; items: SearchSelectOption[] }>();
  for (const o of options) {
    if (o.group === undefined) continue;
    const key = o.groupId ?? o.group;
    const group = groups.get(key);
    if (group) group.items.push(o);
    else groups.set(key, { heading: o.group, items: [o] });
  }
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <button
          type="button"
          role="combobox"
          aria-expanded={open}
          {...CUT_ROW}
          className={cn(controlClass, "flex items-center justify-between gap-2 text-left", className)}
          {...trigger}
        >
          <CutText className={cn(!selected && "text-muted-foreground")}>{selected?.label ?? placeholder}</CutText>
          <ChevronsUpDownIcon aria-hidden className="size-4 shrink-0 opacity-50" />
        </button>
      </PopoverTrigger>
      <PopoverContent {...named} className="flex w-(--radix-popover-trigger-width) flex-col p-0" align="start">
        <Command filter={byLabel} className="h-auto min-h-0">
          <CommandInput placeholder={searchPlaceholder} />
          {/* Outside the list, which may hold only options, and there before its text so it is announced. */}
          <div role="status">
            <CommandEmpty>{emptyText}</CommandEmpty>
          </div>
          <CommandList {...named} label={label}>
            {options.filter((o) => o.group === undefined).map(item)}
            {[...groups].map(([key, { heading, items }]) => (
              // cmdk takes its value from the heading, which two groups may share.
              <CommandGroup key={key} value={key} heading={heading}>
                {items.map(item)}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
