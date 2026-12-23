import { signal, Text, View, type InputRef, type ViewRef } from "nsh";
import { Input as BaseInput } from "nsh/base";
import { Icon, type IconName } from "./Icon";
import type { ControlSize } from "./Button";

const INPUT_SIZE: Record<ControlSize, string> = {
  xs: "min-h-6 px-2 text-xs rounded-(--radius-sm)",
  sm: "min-h-7 px-2.5 text-xs rounded-(--radius)",
  md: "min-h-8 px-3 text-sm rounded-(--radius)",
  lg: "min-h-9 px-3 text-sm rounded-(--radius)",
};

export interface InputProps {
  /** Controlled text value. */
  value: string;
  /** Change callback receiving the new string. */
  onChange: (value: string) => void;
  /** Optional submit callback (Enter key). */
  onSubmit?: () => void;
  /** Placeholder example hint (never a substitute for a visible label). */
  placeholder?: string;
  /** Accessible name for screen readers. */
  accessibilityLabel: string;
  /** Element describing help or validation text. */
  accessibilityDescribedBy?: ViewRef | null;
  /** Unified control size scale. */
  size?: ControlSize;
  /** Soft borderless inset surface for quiet inline filters. */
  variant?: "default" | "soft";
  /** Leading icon inside the input box. */
  leadingIcon?: IconName;
  /** Whether the value is currently invalid. */
  invalid?: boolean;
  /** Disabled state. */
  disabled?: boolean;
  /** Read-only state. */
  readOnly?: boolean;
  /** Multiline textarea mode. */
  multiline?: boolean;
  /** Focus immediately when mounted (e.g. search bar). */
  autoFocus?: boolean;
  /** Whether the system checks and corrects the spelling (default true). */
  autoCorrect?: boolean;
  /** Monospace font for paths / code inputs. */
  mono?: boolean;
  /** Optional test ID. */
  testID?: string;
  /** Ref handle for programmatic focus. */
  ref?: InputRef | ((node: InputRef) => void);
  /** Layout classes (w-*, flex-1). */
  class?: string;
}

/** Styled text input wrapping `nsh/base`'s Input. */
export function Input(props: InputProps) {
  const size = () => props.size ?? "md";
  const soft = () => props.variant === "soft";
  return (
    <View
      class={`flex-row items-center gap-2 border transition-colors duration-100 focus-within:border-ring/70 ${
        props.invalid
          ? "border-destructive bg-background"
          : soft()
            ? "border-transparent bg-muted/65 focus-within:bg-background"
            : "border-input/80 bg-card/65 focus-within:bg-background"
      } ${props.disabled ? "opacity-50" : ""} ${
        props.multiline ? "min-h-20 items-start py-2 px-3 rounded-(--radius)" : INPUT_SIZE[size()]
      } ${props.class ?? ""}`}
    >
      <If when={props.leadingIcon}>
        {(name) => <Icon name={name()} size="sm" tone="muted-foreground" />}
      </If>
      <BaseInput
        ref={props.ref}
        value={props.value}
        onChange={({ value }) => props.onChange(value)}
        onSubmit={() => props.onSubmit?.()}
        placeholder={props.placeholder}
        accessibilityLabel={props.accessibilityLabel}
        accessibilityState={{ invalid: !!props.invalid }}
        accessibilityDescribedBy={props.accessibilityDescribedBy ?? null}
        multiline={props.multiline}
        disabled={props.disabled}
        readonly={props.readOnly}
        autoFocus={props.autoFocus}
        autoCorrect={props.autoCorrect}
        testID={props.testID}
        class={`flex-1 min-w-0 text-foreground placeholder:text-muted-foreground ${
          props.mono ? "font-mono text-xs" : size() === "xs" || size() === "sm" ? "text-xs" : "text-sm"
        }`}
      />
    </View>
  );
}

export interface TextareaProps extends Omit<InputProps, "multiline" | "leadingIcon"> {}

/** Styled multiline textarea wrapping `src/ui/Input`. */
export function Textarea(props: TextareaProps) {
  return (
    <Input
      value={props.value}
      onChange={props.onChange}
      onSubmit={props.onSubmit}
      placeholder={props.placeholder}
      accessibilityLabel={props.accessibilityLabel}
      accessibilityDescribedBy={props.accessibilityDescribedBy}
      size={props.size}
      invalid={props.invalid}
      disabled={props.disabled}
      readOnly={props.readOnly}
      autoFocus={props.autoFocus}
      mono={props.mono}
      testID={props.testID}
      ref={props.ref}
      class={props.class}
      multiline
    />
  );
}

export interface FieldProps {
  /** Visible label above the field (also used as accessibilityLabel). */
  label: string;
  /** Controlled text value. */
  value: string;
  /** Change handler. */
  onChange: (value: string) => void;
  /** Optional submit handler. */
  onSubmit?: () => void;
  /** Validation error message (shown in destructive tone). */
  error?: string | null;
  /** Optional helper description below the field. */
  help?: string;
  /** Example placeholder text. */
  placeholder?: string;
  /** Unified control size scale. */
  size?: ControlSize;
  /** Multiline mode. */
  multiline?: boolean;
  /** Monospace font for paths/identifiers. */
  mono?: boolean;
  /** Disabled state. */
  disabled?: boolean;
  /** Optional test ID. */
  testID?: string;
  /** Input ref callback. */
  ref?: InputRef | ((node: InputRef) => void);
  /** Layout classes. */
  class?: string;
}

/** Form field with visible label, input control, and accessible help/error line. */
export function Field(props: FieldProps) {
  const descRef = signal<ViewRef>();
  const message = () => props.error ?? props.help;
  return (
    <View class={`gap-1.5 ${props.class ?? ""}`}>
      <Text class="text-xs font-medium text-foreground">{props.label}</Text>
      <Input
        ref={props.ref}
        value={props.value}
        onChange={props.onChange}
        onSubmit={props.onSubmit}
        placeholder={props.placeholder}
        accessibilityLabel={props.label}
        accessibilityDescribedBy={message() ? descRef() ?? null : null}
        size={props.size ?? "md"}
        invalid={!!props.error}
        multiline={props.multiline}
        mono={props.mono}
        disabled={props.disabled}
        testID={props.testID}
      />
      <If when={message()}>
        {(msg) => (
          <Text
            ref={descRef}
            class={`text-xs ${props.error ? "text-destructive" : "text-muted-foreground"}`}
          >
            {msg()}
          </Text>
        )}
      </If>
    </View>
  );
}
