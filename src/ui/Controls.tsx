import { Text, View, type JSX } from "nsh";
import {
  Checkbox as BaseCheckbox,
  Select as BaseSelect,
  Switch as BaseSwitch,
  Tab as BaseTab,
  Tabs as BaseTabs,
  Toggle as BaseToggle,
  ToggleGroup as BaseToggleGroup,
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
  indeterminate?: boolean;
  disabled?: boolean;
  label?: string;
  accessibilityLabel?: string;
  onChange: (checked: boolean) => void;
  class?: string;
}) {
  return (
    <BaseCheckbox
      checked={props.checked}
      indeterminate={props.indeterminate}
      disabled={props.disabled}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      onChange={({ checked }) => props.onChange(checked)}
      class={`flex-row items-center gap-2 focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2 disabled:opacity-45 ${props.class ?? ""}`}
      indicatorClass="size-4 items-center justify-center rounded-(--radius-sm) border border-input bg-background transition-colors duration-100 checked:border-primary checked:bg-primary indeterminate:border-primary indeterminate:bg-primary"
      indicator={
        <If when={props.checked || props.indeterminate}>
          <Icon
            name={props.indeterminate ? "minus" : "check"}
            size="xs"
            tone="primary-foreground"
          />
        </If>
      }
    >
      <If when={props.label}>
        {(lbl) => <Text class="text-sm text-foreground">{lbl()}</Text>}
      </If>
    </BaseCheckbox>
  );
}

/** Styled Switch wrapping `nsh/base`'s Switch (track & thumb styled via semantic tokens). */
export function Switch(props: {
  checked: boolean;
  disabled?: boolean;
  label?: string;
  accessibilityLabel?: string;
  onChange: (checked: boolean) => void;
  class?: string;
}) {
  return (
    <BaseSwitch
      checked={props.checked}
      disabled={props.disabled}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      onChange={({ checked }) => props.onChange(checked)}
      class={`flex-row items-center gap-2.5 focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2 disabled:opacity-45 ${props.class ?? ""}`}
      trackClass="w-9 rounded-(--radius-full) bg-input p-0.5 transition-colors duration-150 checked:bg-primary"
      thumbClass="size-4 rounded-(--radius-full) bg-background shadow-sm transition-transform duration-150 checked:translate-x-4"
    >
      <If when={props.label}>
        {(lbl) => <Text class="text-sm text-foreground">{lbl()}</Text>}
      </If>
    </BaseSwitch>
  );
}

export interface SelectOption {
  value: string;
  label: string;
  disabled?: boolean;
}

/** Styled Select wrapping `nsh/base`'s Select with trigger-matched popup width. */
export function Select(props: {
  items: SelectOption[];
  value: string | null;
  onChange: (value: string | null) => void;
  placeholder?: string;
  accessibilityLabel: string;
  size?: ControlSize;
  disabled?: boolean;
  class?: string;
}) {
  const size = () => props.size ?? "sm";
  const selectItems = (): SelectItem[] =>
    props.items.map((item) => ({
      value: item.value,
      title: item.label,
      disabled: item.disabled,
    }));
  const selectedLabel = () => {
    const found = props.items.find((i) => i.value === props.value);
    return found ? found.label : props.placeholder ?? "Select…";
  };

  return (
    <BaseSelect
      items={selectItems()}
      value={props.value}
      disabled={props.disabled}
      placeholder={props.placeholder}
      accessibilityLabel={props.accessibilityLabel}
      onChange={({ value }) => props.onChange(value)}
      offset={4}
      class={props.class}
      popupClass={`${POPUP_SURFACE_CLASS} ${motionClass.popup}`}
      popupStartingClass={motionClass.popupStarting}
      popupEndingClass={motionClass.popupEnding}
      listClass="max-h-60"
      itemClass="group flex-row items-center justify-between gap-2 rounded-(--radius) px-2.5 py-1.5 text-xs text-popover-foreground focus:bg-muted selected:bg-accent selected:text-accent-foreground disabled:opacity-40"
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
          class={`flex-row items-center justify-between gap-2 rounded-(--radius) bg-muted/65 hover:bg-muted focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2 disabled:opacity-45 ${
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
  disabled?: boolean;
  size?: ControlSize;
  testID?: string;
  class?: string;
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
      disabled={props.disabled}
      accessibilityLabel={props.accessibilityLabel}
      testID={props.testID}
      tooltip={props.tooltip ? <Tooltip text={props.tooltip} /> : undefined}
      onChange={({ pressed }) => props.onChange(pressed)}
      class={`group flex-row items-center justify-center bg-transparent hover:bg-muted active:bg-secondary aria-pressed:bg-accent focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2 disabled:opacity-40 ${motionClass.iconControl} ${boxClass()} ${props.class ?? ""}`}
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

/** Styled ToggleGroup wrapping `nsh/base`'s ToggleGroup. */
export function ToggleGroup(props: {
  axis?: "horizontal" | "vertical";
  disabled?: boolean;
  class?: string;
  children: JSX.Element;
}) {
  return (
    <BaseToggleGroup
      axis={props.axis ?? "horizontal"}
      disabled={props.disabled}
      class={`flex-row items-center gap-0.5 ${props.class ?? ""}`}
    >
      {props.children}
    </BaseToggleGroup>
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
  class?: string;
  children: JSX.Element;
}) {
  return (
    <BaseTabs
      orientation="horizontal"
      accessibilityLabel={props.accessibilityLabel}
      indicatorClass="inset-y-0.5 rounded-(--radius-sm) bg-background shadow-xs"
      class={`self-start flex-row items-center rounded-(--radius) bg-muted/70 p-0.5 ${props.class ?? ""}`}
    >
      {props.children}
    </BaseTabs>
  );
}

export function SegmentedTab(props: {
  label: string;
  icon?: IconName;
  selected: boolean;
  disabled?: boolean;
  testID?: string;
  onPress: () => void;
}) {
  return (
    <BaseTab
      selected={props.selected}
      disabled={props.disabled}
      testID={props.testID}
      onPress={props.onPress}
      desktop={{ windowDrag: false }}
      class="group flex-row items-center gap-1.5 rounded-(--radius-sm) px-2.5 py-1 focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-1 disabled:opacity-40"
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
  class?: string;
  children: JSX.Element;
}) {
  return (
    <BaseTabs
      orientation="horizontal"
      accessibilityLabel={props.accessibilityLabel}
      indicatorClass="bottom-0 h-[2px] bg-primary rounded-(--radius-full)"
      class={`flex-row items-center ${props.class ?? ""}`}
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

export type BadgeTone = "neutral" | "primary" | "info" | "tip" | "success" | "warning" | "danger" | "example";

const BADGE_CLASSES: Record<BadgeTone, string> = {
  neutral: "bg-muted/85 text-muted-foreground",
  primary: "bg-accent text-accent-foreground",
  info: "bg-info-soft text-info",
  tip: "bg-tip-soft text-tip",
  success: "bg-success-soft text-success",
  warning: "bg-warning-soft text-warning",
  danger: "bg-danger-soft text-danger",
  example: "bg-example-soft text-example",
};

const PAGE_BADGE_CLASSES: Record<BadgeTone, string> = {
  neutral: "bg-page-muted text-page-muted-foreground",
  primary: "bg-page-accent text-page-accent-foreground",
  info: "bg-page-info-soft text-page-info",
  tip: "bg-page-tip-soft text-page-tip",
  success: "bg-page-success-soft text-page-success",
  warning: "bg-page-warning-soft text-page-warning",
  danger: "bg-page-danger-soft text-page-danger",
  example: "bg-page-example-soft text-page-example",
};

/** Compact semantic Badge (neutral by default; colored tones scarce). */
export function Badge(props: {
  label: string;
  tone?: BadgeTone;
  mono?: boolean;
  /** It lies on the document page, which has its own colors. */
  onPage?: boolean;
  class?: string;
}) {
  const tone = () => (props.onPage ? PAGE_BADGE_CLASSES : BADGE_CLASSES)[props.tone ?? "neutral"];
  return (
    <View
      class={`flex-row items-center rounded-(--radius-sm) px-2 py-0.5 ${tone()} ${props.class ?? ""}`}
    >
      <Text
        class={`truncate text-xs font-medium ${props.mono ? "font-mono tabular-nums" : ""}`}
      >
        {props.label}
      </Text>
    </View>
  );
}

/** Hairline Separator using theme border token. */
export function Separator(props: { orientation?: "horizontal" | "vertical"; class?: string }) {
  return (
    <View
      accessibilityElementsHidden
      class={
        props.orientation === "vertical"
          ? `w-px self-stretch bg-border/60 ${props.class ?? ""}`
          : `h-px w-full bg-border/60 ${props.class ?? ""}`
      }
    />
  );
}

/** Grouped card Surface with soft rounded elevation and low-contrast tonal separation. */
export function Surface(props: {
  /** `page`: a block on the document page, which has its own colors. */
  variant?: "card" | "background" | "muted" | "soft" | "page";
  class?: string;
  children: JSX.Element;
}) {
  const bg = () => {
    switch (props.variant ?? "card") {
      case "background":
        return "bg-background border border-border/55";
      case "muted":
        return "bg-muted/70";
      case "soft":
        return "bg-card/85";
      case "page":
        return "bg-page-card";
      default:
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
  class?: string;
}) {
  return (
    <View class={`items-center justify-center gap-3.5 p-8 ${props.class ?? ""}`}>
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

/** Loading placeholder bar honoring reduced motion. */
export function Skeleton(props: { class?: string }) {
  return (
    <View
      accessibilityElementsHidden
      class={`h-4 rounded-(--radius-sm) bg-muted animate-pulse motion-reduce:animate-none ${props.class ?? ""}`}
    />
  );
}

/** Subtle inline loading indicator. */
export function Spinner(props: { label?: string; class?: string }) {
  return (
    <View
      role="progressbar"
      accessibilityLabel={props.label ?? "Loading"}
      class={`flex-row items-center gap-2 ${props.class ?? ""}`}
    >
      <View class="size-3.5 rounded-(--radius-full) border-2 border-border border-t-primary animate-spin motion-reduce:animate-none" />
      <If when={props.label}>
        {(lbl) => <Text class="text-xs text-muted-foreground">{lbl()}</Text>}
      </If>
    </View>
  );
}
