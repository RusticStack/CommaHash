import { LayoutAnimation, reduceMotion } from "nsh";

/** Semantic motion duration tokens (milliseconds). */
export const motionDuration = {
  instant: 120,
  fast: 160,
  base: 220,
  slow: 280,
} as const;

/** Shared Tailwind transition classes for controls and popups. */
export const motionClass = {
  control:
    "transition duration-150 active:scale-[0.97] motion-reduce:transition-none motion-reduce:active:scale-100",
  iconControl:
    "transition duration-150 active:scale-[0.95] motion-reduce:transition-none motion-reduce:active:scale-100",
  row: "transition-colors duration-100 motion-reduce:transition-none",
  chevron: "transition-transform duration-150 motion-reduce:transition-none",
  popup: "transition duration-150 motion-reduce:transition-none",
  popupStarting: "opacity-0 scale-[0.97] -translate-y-1 motion-reduce:opacity-100 motion-reduce:scale-100 motion-reduce:translate-y-0",
  popupEnding: "opacity-0 scale-[0.97] motion-reduce:opacity-100 motion-reduce:scale-100",
  tooltipStarting: "opacity-0 scale-95 motion-reduce:opacity-100 motion-reduce:scale-100",
  tooltipEnding: "opacity-0 motion-reduce:opacity-100",
  fade: "transition-opacity duration-150 motion-reduce:transition-none",
} as const;

/** Runs a native layout animation for a user-initiated structural change (e.g. sidebar collapse). */
export function animateLayoutChange(): void {
  if (reduceMotion()) return;
  LayoutAnimation.configureNext({
    duration: motionDuration.base,
    update: { type: "easeInEaseOut" },
    create: { type: "easeOut", property: "opacity" },
    delete: { type: "easeIn", property: "opacity" },
  });
}
