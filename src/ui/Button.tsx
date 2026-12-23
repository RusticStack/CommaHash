import { Text, View, type JSX } from "nsh";
import { Button as BaseButton } from "nsh/base";
import { Icon, type ColorToken, type IconName, type IconSize } from "./Icon";
import { motionClass } from "./motion";
import { Tooltip } from "./Overlays";

export type ButtonVariant = "default" | "primary" | "secondary" | "outline" | "ghost" | "danger" | "page";
export type ControlSize = "xs" | "sm" | "md" | "lg";

const VARIANT_BG: Record<ButtonVariant, string> = {
  default:
    "bg-secondary hover:bg-secondary-hover active:bg-secondary-active selected:bg-accent",
  primary:
    "bg-primary hover:bg-primary-hover active:bg-primary-active selected:bg-primary-active",
  secondary:
    "bg-secondary hover:bg-secondary-hover active:bg-secondary-active selected:bg-accent",
  outline:
    "border border-border/80 bg-transparent hover:bg-muted/70 active:bg-secondary selected:bg-accent selected:border-primary/35",
  ghost:
    "bg-transparent hover:bg-muted/70 active:bg-secondary/80 selected:bg-accent/80",
  danger:
    "bg-destructive hover:bg-destructive-hover active:opacity-90",
  // A quiet button on the document page, which has its own colors.
  page:
    "bg-transparent hover:bg-page-muted active:bg-page-border selected:bg-page-accent",
};

const VARIANT_TEXT: Record<ButtonVariant, string> = {
  default: "text-secondary-foreground",
  primary: "text-primary-foreground",
  secondary: "text-secondary-foreground",
  outline: "text-foreground",
  ghost: "text-foreground",
  danger: "text-destructive-foreground",
  page: "text-page-foreground",
};

const VARIANT_ICON_TONE: Record<ButtonVariant, ColorToken> = {
  default: "secondary-foreground",
  primary: "primary-foreground",
  secondary: "secondary-foreground",
  outline: "foreground",
  ghost: "foreground",
  danger: "destructive-foreground",
  page: "page-muted-foreground",
};

const SIZE_CLASSES: Record<ControlSize, string> = {
  xs: "min-h-6 px-2 gap-1 rounded-(--radius-sm)",
  sm: "min-h-7 px-2.5 gap-1.5 rounded-(--radius)",
  md: "min-h-8 px-3 gap-2 rounded-(--radius)",
  lg: "min-h-9 px-4 gap-2 rounded-(--radius)",
};

const ICON_BTN_SIZE: Record<ControlSize, string> = {
  xs: "size-6 rounded-(--radius-sm)",
  sm: "size-7 rounded-(--radius)",
  md: "size-8 rounded-(--radius)",
  lg: "size-9 rounded-(--radius)",
};

const TEXT_SIZE: Record<ControlSize, string> = {
  xs: "text-xs font-medium",
  sm: "text-xs font-medium",
  md: "text-sm font-medium",
  lg: "text-sm font-medium",
};

const ICON_FOR_SIZE: Record<ControlSize, IconSize> = {
  xs: "xs",
  sm: "sm",
  md: "sm",
  lg: "md",
};

export interface ButtonProps {
  /** Semantic treatment by decision hierarchy. */
  variant?: ButtonVariant;
  /** Unified control size scale. */
  size?: ControlSize;
  /** Visible button label. */
  label?: string;
  /** Optional leading icon. */
  icon?: IconName;
  /** Optional trailing icon. */
  trailingIcon?: IconName;
  /** Selected / active popup state. */
  selected?: boolean;
  /** Disabled state. */
  disabled?: boolean;
  /** Loading / busy state. */
  loading?: boolean;
  /** Optional tooltip text. */
  tooltip?: string;
  /** Accessible name when label is omitted or needs clarification. */
  accessibilityLabel?: string;
  /** Optional test ID. */
  testID?: string;
  /** Layout classes (flex, self-*, w-*, ml-*). Never colors or radii. */
  class?: string;
  /** Press callback. */
  onPress?: () => void;
  /** Optional custom children (must wrap strings in Text). */
  children?: JSX.Element;
}

/** Styled semantic Button wrapping `nsh/base`'s Button. */
export function Button(props: ButtonProps) {
  const variant = () => props.variant ?? "default";
  const size = () => props.size ?? "md";
  const iconTone = (): ColorToken => {
    if (props.selected && variant() === "ghost") return "accent-foreground";
    return VARIANT_ICON_TONE[variant()];
  };
  const textToneClass = () => {
    if (props.selected && variant() === "ghost") return "text-accent-foreground";
    return VARIANT_TEXT[variant()];
  };

  return (
    <BaseButton
      disabled={props.disabled || props.loading}
      selected={props.selected}
      busy={props.loading}
      accessibilityLabel={props.accessibilityLabel ?? props.label}
      testID={props.testID}
      onPress={props.onPress}
      tooltip={props.tooltip ? <Tooltip text={props.tooltip} /> : undefined}
      desktop={{ windowDrag: false }}
      class={`flex-row items-center justify-center focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2 disabled:opacity-45 ${motionClass.control} ${SIZE_CLASSES[size()]} ${VARIANT_BG[variant()]} ${props.class ?? ""}`}
    >
      <If when={props.icon}>
        {(name) => <Icon name={name()} size={ICON_FOR_SIZE[size()]} tone={iconTone()} />}
      </If>
      <If when={props.label}>
        {(lbl) => (
          <Text class={`truncate ${TEXT_SIZE[size()]} ${textToneClass()}`}>
            {lbl()}
          </Text>
        )}
      </If>
      {props.children}
      <If when={props.trailingIcon}>
        {(name) => <Icon name={name()} size={ICON_FOR_SIZE[size()]} tone={iconTone()} />}
      </If>
    </BaseButton>
  );
}

export interface IconButtonProps {
  /** Icon name. */
  icon: IconName;
  /** Accessible name (required for icon-only controls). */
  accessibilityLabel: string;
  /** Optional tooltip text (defaults to accessibilityLabel when provided). */
  tooltip?: string;
  /** Semantic treatment. */
  variant?: ButtonVariant;
  /** Unified control size scale. */
  size?: ControlSize;
  /** Selected / active state (also used while owning an open popup). */
  selected?: boolean;
  /** Disabled state. */
  disabled?: boolean;
  /** Optional test ID. */
  testID?: string;
  /** Layout classes only. */
  class?: string;
  /** Press callback. */
  onPress?: () => void;
}

/** Square icon-only button wrapping `nsh/base`'s Button with required accessible name. */
export function IconButton(props: IconButtonProps) {
  const variant = () => props.variant ?? "ghost";
  const size = () => props.size ?? "sm";
  const iconTone = (): ColorToken => {
    if (props.selected && variant() === "ghost") return "accent-foreground";
    if (variant() === "ghost") return "muted-foreground";
    return VARIANT_ICON_TONE[variant()];
  };

  return (
    <BaseButton
      disabled={props.disabled}
      selected={props.selected}
      accessibilityLabel={props.accessibilityLabel}
      testID={props.testID}
      onPress={props.onPress}
      tooltip={props.tooltip ? <Tooltip text={props.tooltip} /> : undefined}
      desktop={{ windowDrag: false }}
      class={`items-center justify-center focus-visible:outline-2 focus-visible:outline-ring focus-visible:outline-offset-2 disabled:opacity-40 ${motionClass.iconControl} ${ICON_BTN_SIZE[size()]} ${VARIANT_BG[variant()]} ${props.class ?? ""}`}
    >
      <Icon name={props.icon} size={ICON_FOR_SIZE[size()]} tone={iconTone()} />
    </BaseButton>
  );
}

/** Compact decorative dot for unsaved / status indication (never sole carrier of meaning). */
export function StatusDot(props: { tone?: "dirty" | "success" | "danger" | "primary"; class?: string }) {
  const bg = () => {
    switch (props.tone ?? "dirty") {
      case "success":
        return "bg-success";
      case "danger":
        return "bg-danger";
      case "primary":
        return "bg-primary";
      default:
        return "bg-dirty";
    }
  };
  return (
    <View
      accessibilityElementsHidden
      class={`size-1.5 rounded-(--radius-full) ${motionClass.fade} ${bg()} ${props.class ?? ""}`}
    />
  );
}
