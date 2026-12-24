import { Text, View, type JSX } from "nsh";
import {
  Checkbox as BaseCheckbox,
  Select as BaseSelect,
  Switch as BaseSwitch,
  Tab as BaseTab,
  Tabs as BaseTabs,
  Toggle as BaseToggle,
  Toolbar as BaseToolbar,
  ToolbarGroup as BaseToolbarGroup,
  ToolbarSeparator as BaseToolbarSeparator,
  type SelectItem,
} from "nsh/base";
import type { ControlSize } from "./Button";
import { Icon, type IconName } from "./Icon";
import { motionClass } from "./motion";
import { POPUP_SURFACE_CLASS, Tooltip } from "./Overlays";

/** Styled Checkbox wrapping `nsh/base`'s Checkbox. */
export function Checkbox(props: {
  checked: boolean;
  label: string;
  onChange: (checked: boolean) => void;
}) {
  return (
    <BaseCheckbox
      checked={props.checked}
      accessibilityLabel={props.label}
      onChange={({ checked }) => props.onChange(checked)}
      class="flex-row items-center gap-2 focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2"
      indicatorClass="size-4 items-center justify-center rounded-(--radius-sm) border border-input bg-background transition-colors duration-100 checked:border-primary checked:bg-primary"
      indicator={
        <If when={props.checked}>
          <Icon name="check" size="xs" tone="primary-foreground" />
        </If>
      }
    >
      <Text class="text-sm text-foreground">{props.label}</Text>
    </BaseCheckbox>
  );
}

/** Styled Switch wrapping `nsh/base`'s Switch (track & thumb styled via semantic tokens). */
export function Switch(props: {
  checked: boolean;
  label?: string;
  accessibilityLabel?: string;
  onChange: (checked: boolean) => void;
}) {
  return (
    <BaseSwitch
      checked={props.checked}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      onChange={({ checked }) => props.onChange(checked)}
      class="flex-row items-center gap-2.5 focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2"
      trackClass="w-9 rounded-(--radius-full) bg-input p-0.5 transition-colors duration-150 checked:bg-primary"
      thumbClass="size-4 rounded-(--radius-full) bg-background shadow-sm transition-transform duration-150 checked:translate-x-4"
    >
      <If when={props.label}>
        {(lbl) => <Text class="text-sm text-foreground">{lbl()}</Text>}
      </If>
    </BaseSwitch>
  );
}

interface SelectOption {
  value: string;
  label: string;
}

/** Styled Select wrapping `nsh/base`'s Select with trigger-matched popup width. */
export function Select(props: {
  items: SelectOption[];
  value: string | null;
  onChange: (value: string | null) => void;
  accessibilityLabel: string;
  size?: ControlSize;
  class?: string;
}) {
  const size = () => props.size ?? "sm";
  const selectItems = (): SelectItem[] => props.items.map((item) => ({ value: item.value, title: item.label }));
  const selectedLabel = () => props.items.find((i) => i.value === props.value)?.label ?? "Select…";

  return (
    <BaseSelect
      items={selectItems()}
      value={props.value}
      accessibilityLabel={props.accessibilityLabel}
      onChange={({ value }) => props.onChange(value)}
      offset={4}
      class={props.class}
      popupClass={`${POPUP_SURFACE_CLASS} ${motionClass.popup}`}
      popupStartingClass={motionClass.popupStarting}
      popupEndingClass={motionClass.popupEnding}
      listClass="max-h-60"
      itemClass="group flex-row items-center justify-between gap-2 rounded-(--radius) px-2.5 py-1.5 text-xs text-popover-foreground focus:bg-muted selected:bg-accent selected:text-accent-foreground"
      renderItem={(entry) => (
        <View class="flex-row flex-1 items-center justify-between gap-2">
          <Text class="truncate text-xs font-medium text-popover-foreground group-selected:text-accent-foreground">
            {entry.title}
          </Text>
          <View class="opacity-0 group-selected:opacity-100">
            <Icon name="check" size="xs" tone="primary" />
          </View>
        </View>
      )}
      trigger={
        <View
          class={`flex-row items-center justify-between gap-2 rounded-(--radius) bg-muted/65 hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2 ${
            size() === "xs"
              ? "min-h-6 px-2.5"
              : size() === "sm"
                ? "min-h-7 px-2.5"
                : "min-h-8 px-3"
          }`}
        >
          <Text
            class={`truncate text-xs font-medium ${props.value ? "text-foreground" : "text-muted-foreground"}`}
          >
            {selectedLabel()}
          </Text>
          <Icon name="chevronDown" size="xs" tone="muted-foreground" />
        </View>
      }
    />
  );
}

/** Styled formatting / mode Toggle wrapping `nsh/base`'s Toggle. */
export function Toggle(props: {
  pressed: boolean;
  onChange: (pressed: boolean) => void;
  icon?: IconName;
  label?: string;
  accessibilityLabel: string;
  tooltip?: string;
  size?: "xs" | "sm";
  testID?: string;
}) {
  const size = () => props.size ?? "sm";
  const boxClass = () => {
    if (props.label) {
      return size() === "xs"
        ? "min-h-6 px-2 gap-1 rounded-(--radius-sm)"
        : "min-h-7 px-2.5 gap-1.5 rounded-(--radius)";
    }
    return size() === "xs" ? "size-6 rounded-(--radius-sm)" : "size-7 rounded-(--radius)";
  };

  return (
    <BaseToggle
      pressed={props.pressed}
      accessibilityLabel={props.accessibilityLabel}
      testID={props.testID}
      tooltip={props.tooltip ? <Tooltip text={props.tooltip} /> : undefined}
      onChange={({ pressed }) => props.onChange(pressed)}
      class={`group flex-row items-center justify-center bg-transparent hover:bg-muted active:bg-secondary aria-pressed:bg-accent focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2 ${motionClass.iconControl} ${boxClass()}`}
    >
      <If when={props.icon}>
        {(name) => (
          <Icon
            name={name()}
            size="sm"
            tone={props.pressed ? "accent-foreground" : "muted-foreground"}
          />
        )}
      </If>
      <If when={props.label}>
        {(lbl) => (
          <Text class="text-xs font-medium text-muted-foreground group-aria-pressed:text-accent-foreground">
            {lbl()}
          </Text>
        )}
      </If>
    </BaseToggle>
  );
}

/** Styled Toolbar wrapping `nsh/base`'s Toolbar. */
export function Toolbar(props: {
  accessibilityLabel: string;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <BaseToolbar
      axis="horizontal"
      accessibilityLabel={props.accessibilityLabel}
      class={`flex-row items-center gap-1 ${props.class ?? ""}`}
    >
      {props.children}
    </BaseToolbar>
  );
}

export function ToolbarGroup(props: {
  accessibilityLabel: string;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <BaseToolbarGroup
      accessibilityLabel={props.accessibilityLabel}
      class={`flex-row items-center gap-0.5 ${props.class ?? ""}`}
    >
      {props.children}
    </BaseToolbarGroup>
  );
}

export function ToolbarSeparator() {
  return <BaseToolbarSeparator class="mx-1 h-4 w-px bg-border" />;
}

/** Segmented / Pill Tabs wrapping `nsh/base`'s Tabs with native spring sliding indicator. */
export function SegmentedTabs(props: {
  accessibilityLabel: string;
  children: JSX.Element;
}) {
  return (
    <BaseTabs
      orientation="horizontal"
      accessibilityLabel={props.accessibilityLabel}
      indicatorClass="inset-y-0.5 rounded-(--radius-sm) bg-background shadow-xs"
      class="self-start flex-row items-center rounded-(--radius) bg-muted/70 p-0.5"
    >
      {props.children}
    </BaseTabs>
  );
}

export function SegmentedTab(props: {
  label: string;
  icon?: IconName;
  selected: boolean;
  testID?: string;
  onPress: () => void;
}) {
  return (
    <BaseTab
      selected={props.selected}
      testID={props.testID}
      onPress={props.onPress}
      desktop={{ windowDrag: false }}
      class="group flex-row items-center gap-1.5 rounded-(--radius-sm) px-2.5 py-1 focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-1"
    >
      <If when={props.icon}>
        {(name) => (
          <Icon
            name={name()}
            size="xs"
            tone={props.selected ? "foreground" : "muted-foreground"}
          />
        )}
      </If>
      <Text
        class="truncate text-xs font-medium text-muted-foreground group-selected:text-foreground"
      >
        {props.label}
      </Text>
    </BaseTab>
  );
}

/** Underline document Tabs wrapping `nsh/base`'s Tabs. */
export function UnderlineTabs(props: {
  accessibilityLabel: string;
  children: JSX.Element;
}) {
  return (
    <BaseTabs
      orientation="horizontal"
      accessibilityLabel={props.accessibilityLabel}
      indicatorClass="bottom-0 h-[2px] bg-primary rounded-(--radius-full)"
      class="flex-row items-center"
    >
      {props.children}
    </BaseTabs>
  );
}

/** The tab of a sheet in a workbook, with the color the sheet has in its file. */
export function SheetTab(props: {
  label: string;
  selected: boolean;
  color?: string | null;
  onPress: () => void;
  onMenu: (place: { x: number; y: number }) => void;
}) {
  return (
    <BaseTab
      selected={props.selected}
      onPress={props.onPress}
      onContextMenu={({ pagePosition }) => props.onMenu(pagePosition)}
      class={`group h-8 flex-row items-center gap-1.5 px-3 hover:bg-muted/65 focus-visible:outline-2 focus-visible:outline-ring focus-visible:-outline-offset-2 ${motionClass.row}`}
    >
      <If when={props.color}>
        {(color) => <View class="size-2 rounded-(--radius-full)" style={{ backgroundColor: color() }} />}
      </If>
      <Text class="max-w-40 truncate text-xs font-medium text-muted-foreground group-selected:text-foreground">{props.label}</Text>
    </BaseTab>
  );
}

type BadgeTone = "neutral" | "primary" | "info" | "success" | "example";

const BADGE_CLASSES: Record<BadgeTone, string> = {
  neutral: "bg-muted/85 text-muted-foreground",
  primary: "bg-accent text-accent-foreground",
  info: "bg-info-soft text-info",
  success: "bg-success-soft text-success",
  example: "bg-example-soft text-example",
};

const PAGE_BADGE_CLASSES: Record<BadgeTone, string> = {
  neutral: "bg-page-muted text-page-muted-foreground",
  primary: "bg-page-accent text-page-accent-foreground",
  info: "bg-page-info-soft text-page-info",
  success: "bg-page-success-soft text-page-success",
  example: "bg-page-example-soft text-page-example",
};

/** Compact semantic Badge (colored tones scarce). */
export function Badge(props: {
  label: string;
  tone: BadgeTone;
  mono?: boolean;
  /** It lies on the document page, which has its own colors. */
  onPage?: boolean;
}) {
  const tone = () => (props.onPage ? PAGE_BADGE_CLASSES : BADGE_CLASSES)[props.tone];
  return (
    <View class={`flex-row items-center rounded-(--radius-sm) px-2 py-0.5 ${tone()}`}>
      <Text
        class={`truncate text-xs font-medium ${props.mono ? "font-mono tabular-nums" : ""}`}
      >
        {props.label}
      </Text>
    </View>
  );
}

/** Grouped card Surface with soft rounded elevation and low-contrast tonal separation. */
export function Surface(props: {
  /** `page`: a block on the document page, which has its own colors. */
  variant: "card" | "soft" | "page";
  class?: string;
  children: JSX.Element;
}) {
  const bg = () => {
    switch (props.variant) {
      case "soft":
        return "bg-card/85";
      case "page":
        return "bg-page-card";
      case "card":
        return "bg-card border border-border/45";
    }
  };
  return <View class={`rounded-(--radius-lg) ${bg()} ${props.class ?? ""}`}>{props.children}</View>;
}

/** Quiet, structured EmptyState with clear primary recovery / next action. */
export function EmptyState(props: {
  icon: IconName;
  title: string;
  description: string;
  action?: JSX.Element;
  /** It lies on the document page, which has its own colors. */
  onPage?: boolean;
}) {
  return (
    <View class="items-center justify-center gap-3.5 p-8">
      <View class={`size-12 items-center justify-center rounded-(--radius-lg) ${props.onPage ? "bg-page-card" : "bg-card"}`}>
        <Icon name={props.icon} size="lg" tone={props.onPage ? "page-muted-foreground" : "muted-foreground"} />
      </View>
      <View class="max-w-sm items-center gap-1">
        <Text
          class={`text-sm font-semibold text-center ${props.onPage ? "text-page-foreground" : "text-foreground"}`}
        >
          {props.title}
        </Text>
        <Text
          class={`text-xs text-center leading-5 ${props.onPage ? "text-page-muted-foreground" : "text-muted-foreground"}`}
        >
          {props.description}
        </Text>
      </View>
      <If when={props.action}>
        {(act) => <View class="flex-row flex-wrap items-center justify-center gap-2 pt-1">{act()}</View>}
      </If>
    </View>
  );
}

/** Subtle inline loading indicator. */
export function Spinner(props: { label: string }) {
  return (
    <View role="progressbar" accessibilityLabel={props.label} class="flex-row items-center gap-2">
      <View class="size-3.5 rounded-(--radius-full) border-2 border-border border-t-primary animate-spin motion-reduce:animate-none" />
      <Text class="text-xs text-muted-foreground">{props.label}</Text>
    </View>
  );
}
