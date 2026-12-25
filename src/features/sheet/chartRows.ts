import type { NativeChart, NativeChartData } from "commahash-native";

/** Colors are for telling series apart: past this many they no longer do. */
export const MOST_SERIES = 8;

/** What a plot draws for one category: `s0`, `s1`, … are the values of the series. */
export type ChartRow = Record<string, number | string | null>;

export const seriesKey = (index: number): string => `s${index}`;

export function chartRows({ categories, series }: NativeChartData): ChartRow[] {
  const count = Math.max(categories.length, ...series.map(({ values }) => values.length));
  return Array.from({ length: count }, (_, at) => {
    const row: ChartRow = { name: categories[at] ?? String(at + 1) };
    series.slice(0, MOST_SERIES).forEach((one, index) => (row[seriesKey(index)] = one.values[at] ?? null));
    return row;
  });
}

/** The slices of a pie: the small ones past the last color together. */
export function pieRows({ categories, series }: NativeChartData): { name: string; value: number }[] {
  const slices = (series[0]?.values ?? [])
    .map((value, at) => ({ name: categories[at] ?? String(at + 1), value: value ?? 0 }))
    .filter(({ value }) => value > 0);
  if (slices.length <= MOST_SERIES) return slices;
  const rest = slices.slice(MOST_SERIES - 1).reduce((sum, { value }) => sum + value, 0);
  return [...slices.slice(0, MOST_SERIES - 1), { name: "Other", value: rest }];
}

export function scatterRows({ series }: NativeChartData): { x: number; y: number; series: string }[] {
  return series.slice(0, MOST_SERIES).flatMap((one, index) =>
    one.values.flatMap((y, at) => {
      const x = one.across ? one.across[at] : at + 1;
      return y == null || x == null ? [] : [{ x, y, series: seriesKey(index) }];
    }),
  );
}

/** A round step that covers a span in about `count` parts. */
function roundStep(span: number, count: number): number {
  const rough = span / count;
  const power = 10 ** Math.floor(Math.log10(rough));
  return ([1, 2, 5, 10].find((factor) => factor * power >= rough) ?? 10) * power;
}

/** The round values an axis is labelled with, from below the smallest value to above the largest. Bars start at 0. */
export function axisTicks(values: number[], count: number, fromZero: boolean): number[] {
  let low = fromZero ? 0 : Infinity;
  let high = fromZero ? 0 : -Infinity;
  for (const value of values) {
    low = Math.min(low, value);
    high = Math.max(high, value);
  }
  if (values.length === 0 || !Number.isFinite(low) || !Number.isFinite(high)) return [0, 1];
  const step = roundStep(high - low || Math.abs(high) || 1, Math.max(1, count));
  const first = Math.floor(low / step);
  const last = Math.max(first + 1, Math.ceil(high / step));
  // Counted in steps: adding 0.1 up gives 0.30000000000000004.
  return Array.from({ length: last - first + 1 }, (_, i) => Number(((first + i) * step).toPrecision(12)));
}

/** All the values the axis of a chart has to reach: with stacked series, their sums. */
export function valuesOf(chart: Pick<NativeChart, "stacked">, { series }: NativeChartData): number[] {
  const shown = series.slice(0, MOST_SERIES);
  if (!chart.stacked) return shown.flatMap(({ values }) => values.filter((value) => value !== null));
  const count = Math.max(0, ...shown.map(({ values }) => values.length));
  return Array.from({ length: count }, (_, at) => shown.map(({ values }) => values[at] ?? 0)).flatMap((column) => [
    column.filter((value) => value > 0).reduce((sum, value) => sum + value, 0),
    column.filter((value) => value < 0).reduce((sum, value) => sum + value, 0),
  ]);
}

/** A number for an axis or a tooltip: `1 234.5` as `1,234.5`, and on an axis with large ones `12K`. */
export function chartNumber(value: number, compact = false): string {
  if (compact) {
    for (const [size, letter] of [[1e9, "B"], [1e6, "M"], [1e3, "K"]] as const) {
      if (Math.abs(value) >= size) return `${Number((value / size).toPrecision(3))}${letter}`;
    }
  }
  const [whole, decimals] = String(Number(value.toPrecision(10))).split(".");
  const grouped = whole.replace(/\B(?=(\d{3})+$)/g, ",");
  return decimals ? `${grouped}.${decimals}` : grouped;
}
