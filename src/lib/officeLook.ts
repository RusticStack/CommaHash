import type { ColorSwatch } from "../ui";

/** The fonts Word and Excel files use most. */
export const OFFICE_FONTS = [
  "Aptos",
  "Arial",
  "Calibri",
  "Cambria",
  "Consolas",
  "Courier New",
  "Garamond",
  "Georgia",
  "Segoe UI",
  "Tahoma",
  "Times New Roman",
  "Verdana",
];

export const FONT_SIZES = [8, 9, 10, 11, 12, 14, 16, 18, 20, 24, 28, 36, 48, 72];

export const TEXT_COLORS: ColorSwatch[] = [
  { value: "#000000", label: "Black" },
  { value: "#7f7f7f", label: "Gray" },
  { value: "#c00000", label: "Dark red" },
  { value: "#ff0000", label: "Red" },
  { value: "#ed7d31", label: "Orange" },
  { value: "#ffc000", label: "Gold" },
  { value: "#00b050", label: "Green" },
  { value: "#00b0f0", label: "Light blue" },
  { value: "#0070c0", label: "Blue" },
  { value: "#7030a0", label: "Purple" },
];
