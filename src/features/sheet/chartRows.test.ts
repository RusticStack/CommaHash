import { expect, test } from "nsh/test";
import { axisTicks, chartNumber, chartRows, pieRows, scatterRows, valuesOf } from "./chartRows";

const data = {
  categories: ["Jan", "Feb"],
  series: [
    { name: "Sales", values: [10, null] },
    { name: "Costs", values: [4, 6, -2] },
  ],
};

test("each category is a row, also those without a name or a value", () => {
  expect(chartRows(data)).toEqual([
    { name: "Jan", s0: 10, s1: 4 },
    { name: "Feb", s0: null, s1: 6 },
    { name: "3", s0: null, s1: -2 },
  ]);
  expect(valuesOf({ stacked: false }, data)).toEqual([10, 4, 6, -2]);
  expect(valuesOf({ stacked: true }, data)).toEqual([14, 0, 6, 0, 0, -2]);
});

test("a pie has no more slices than there are colors", () => {
  const values = Array.from({ length: 12 }, (_, i) => 12 - i);
  const slices = pieRows({ categories: values.map((value) => `c${value}`), series: [{ name: "", values }] });
  expect(slices.length).toBe(8);
  expect(slices[7]).toEqual({ name: "Other", value: 5 + 4 + 3 + 2 + 1 });
});

test("a point needs both of its numbers", () => {
  expect(scatterRows({ categories: [], series: [{ name: "a", values: [1, 2, null], across: [5, null, 7] }] })).toEqual([
    { x: 5, y: 1, series: "s0" },
  ]);
});

test("an axis has round numbers around the values", () => {
  expect(axisTicks([3, 47], 5, true)).toEqual([0, 10, 20, 30, 40, 50]);
  expect(axisTicks([0.12, 0.31], 4, false)).toEqual([0.1, 0.15, 0.2, 0.25, 0.3, 0.35]);
  expect(axisTicks([-5, 12], 4, true)).toEqual([-5, 0, 5, 10, 15]);
  expect(axisTicks([], 4, true)).toEqual([0, 1]);
  expect(axisTicks([7, 7], 4, false).length).toBeGreaterThan(1);
  expect(axisTicks(Array.from({ length: 200_000 }, (_, i) => i), 4, true)).toEqual([0, 50_000, 100_000, 150_000, 200_000]);
});

test("large numbers are short on an axis and whole in a tooltip", () => {
  expect(chartNumber(1234567.5)).toBe("1,234,567.5");
  expect(chartNumber(-1200)).toBe("-1,200");
  expect(chartNumber(12000, true)).toBe("12K");
  expect(chartNumber(2500000, true)).toBe("2.5M");
});
