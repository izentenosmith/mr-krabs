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
 * The trigger takes `Field`'s `id` and aria props, so the label names it. While it is `aria-disabled` it keeps
 * focus and doesn't open (MASTER "Disabled with a reason").
 */
export function SearchSelect({
  value,
  onChange,
  options,
  placeholder,
  searchPlaceholder,
  emptyText,
  className,
  onMouseDown,
  ...trigger
}: SearchSelectProps) {
  const [open, setOpen] = useState(false);
  const isLocked = trigger["aria-disabled"] === true || trigger["aria-disabled"] === "true";
  if (isLocked && open) setOpen(false);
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
  const groups = [...new Set(options.flatMap((o) => o.group ?? []))];
  return (
    <Popover open={open} onOpenChange={(next) => setOpen(next && !isLocked)}>
      <PopoverTrigger asChild>
        <button
          type="button"
          role="combobox"
          aria-expanded={open}
          {...CUT_ROW}
          className={cn(controlClass, "flex items-center justify-between gap-2 text-left aria-disabled:opacity-50", className)}
          {...trigger}
          onMouseDown={(e) => {
            if (!isLocked) return onMouseDown?.(e);
            // WebKit would take focus to the page (X-1023).
            e.preventDefault();
            e.currentTarget.focus();
          }}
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
            {groups.map((group) => (
              <CommandGroup key={group} heading={group}>
                {options.filter((o) => o.group === group).map(item)}
              </CommandGroup>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
