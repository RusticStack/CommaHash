import type { CalloutTone } from "../../lib/obsidian";

/** The box and the title of a callout, by its tone. */
export const CALLOUT_LOOK: Record<CalloutTone, { box: string; title: string }> = {
  info: { box: "bg-page-info-soft", title: "text-page-info" },
  tip: { box: "bg-page-tip-soft", title: "text-page-tip" },
  success: { box: "bg-page-success-soft", title: "text-page-success" },
  warning: { box: "bg-page-warning-soft", title: "text-page-warning" },
  danger: { box: "bg-page-danger-soft", title: "text-page-danger" },
  example: { box: "bg-page-example-soft", title: "text-page-example" },
  quote: { box: "bg-page-quote-soft", title: "text-page-quote" },
};
