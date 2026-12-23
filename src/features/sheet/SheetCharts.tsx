import type { NativeChart, NativeChartData, NativeChartKind } from "commahash-native";
import { computed, keymap, effect, signal, Text, token, untracked, View } from "nsh";
import { Area, Bar, Dot, Grid, Line, Pie, Plot, PlotAxis } from "nsh/base/plot";
import { Button, Dialog, Field, IconButton, Menu, MenuItem, MenuSeparator, Submenu, type IconName } from "../../ui";
import {
  axisTicks,
  chartNumber,
  chartRows,
  MOST_SERIES,
  pieRows,
  scatterRows,
  seriesKey,
  valuesOf,
  type ChartRow,
} from "./chartRows";
import type { OpenSheet } from "./openSheet";
import { HEAD_HEIGHT, type SheetView } from "./sheetView";

const KINDS: { kind: NativeChartKind; label: string; icon: IconName }[] = [
  { kind: "column", label: "Columns", icon: "chartColumn" },
  { kind: "bar", label: "Bars", icon: "alignLeft" },
  { kind: "line", label: "Lines", icon: "chartLine" },
  { kind: "area", label: "Area", icon: "chartLine" },
  { kind: "pie", label: "Pie", icon: "chartPie" },
  { kind: "scatter", label: "Points", icon: "sparkles" },
];
const SMALLEST = { width: 200, height: 140 };
const MOTION = { enter: { duration: 120 }, exit: { duration: 160 }, pointer: { stiffness: 320, damping: 32 } };

const FILL = [1, 2, 3, 4, 5, 6, 7, 8].map((n) => `fill-page-chart-${n}`);
const WASH = [1, 2, 3, 4, 5, 6, 7, 8].map((n) => `fill-page-chart-${n}/15`);
const STROKE = [1, 2, 3, 4, 5, 6, 7, 8].map((n) => `stroke-page-chart-${n}`);
const KEY = [1, 2, 3, 4, 5, 6, 7, 8].map((n) => `bg-page-chart-${n}`);
const LABEL = "text-[11px] tabular-nums text-page-muted-foreground";

/** The charts on the sheet, over its cells. */
export function SheetCharts(props: { open: OpenSheet; view: SheetView; onFocusCells: () => void }) {
  const open = untracked(() => props.open);
  const charts = computed(() => {
    void open.version();
    return open.book.charts(open.sheetId());
  });
  const selected = signal<number | null>(null);
  const deselect = () => {
    selected.set(null);
    props.onFocusCells();
  };
  effect(() => {
    // Selecting a cell leaves the chart.
    void open.selection();
    void open.sheetId();
    selected.set(null);
  });
  effect(() => {
    const id = selected();
    if (id === null) return;
    const remove = () => {
      open.act((book) => book.deleteChart(id));
      deselect();
    };
    return keymap.bind({ delete: remove, backspace: remove, escape: deselect }, { when: "always", forFocus: true, overFocused: true });
  });

  return (
    <View
      class="absolute bottom-0 right-0 overflow-hidden"
      style={{ left: props.view.headWidth, top: HEAD_HEIGHT, pointerEvents: "box-none" }}
    >
      <Each of={charts()} key={(chart: NativeChart) => chart.id}>
        {(chart) => (
          <SheetChart
            open={open}
            view={props.view}
            chart={chart()}
            selected={selected() === chart().id}
            onSelect={() => selected.set(chart().id)}
            onDeselect={deselect}
          />
        )}
      </Each>
    </View>
  );
}

function SheetChart(props: {
  open: OpenSheet;
  view: SheetView;
  chart: NativeChart;
  selected: boolean;
  onSelect: () => void;
  onDeselect: () => void;
}) {
  const { open } = untracked(() => ({ open: props.open }));
  /** How far it is being moved or stretched, before it is let go. */
  const moving = signal({ x: 0, y: 0 });
  const sizing = signal({ x: 0, y: 0 });
  const titleDraft = signal<string | null>(null);
  const zoom = () => open.zoom();

  const box = () => ({
    left: props.view.x(props.chart.col) - props.view.headWidth + props.chart.offsetX * zoom() + moving().x,
    top: props.view.y(props.chart.row) - HEAD_HEIGHT + props.chart.offsetY * zoom() + moving().y,
    width: Math.max(SMALLEST.width * zoom(), props.chart.width * zoom() + sizing().x),
    height: Math.max(SMALLEST.height * zoom(), props.chart.height * zoom() + sizing().y),
  });
  const data = computed((): NativeChartData => {
    void open.version();
    return open.book.chartData(props.chart.id);
  });
  const change = (what: Parameters<typeof open.book.updateChart>[1]) => {
    const { id } = untracked(() => props.chart);
    open.act((book) => book.updateChart(id, what));
  };

  const drop = () => {
    const { x, y } = untracked(moving);
    if (x === 0 && y === 0) return;
    const { left, top } = untracked(box);
    const view = untracked(() => props.view);
    const col = view.columnAt(Math.max(view.headWidth, left + view.headWidth));
    const row = view.rowAt(Math.max(HEAD_HEIGHT, top + HEAD_HEIGHT));
    change({
      col,
      row,
      offsetX: Math.max(0, Math.round((left + view.headWidth - view.x(col)) / untracked(zoom))),
      offsetY: Math.max(0, Math.round((top + HEAD_HEIGHT - view.y(row)) / untracked(zoom))),
    });
    moving.set({ x: 0, y: 0 });
  };
  const resize = () => {
    const { width, height } = untracked(box);
    change({ width: Math.round(width / untracked(zoom)), height: Math.round(height / untracked(zoom)) });
    sizing.set({ x: 0, y: 0 });
  };
  /** Follows the pointer from where it went down. */
  const drag = (moved: (x: number, y: number) => void, done: () => void) => {
    let from = { x: 0, y: 0 };
    return {
      onStartShouldSetResponder: () => true,
      onResponderTerminationRequest: () => false,
      onResponderGrant: (event: { pageX: number; pageY: number }) => {
        from = { x: event.pageX, y: event.pageY };
        props.onSelect();
        return true;
      },
      onResponderMove: (event: { pageX: number; pageY: number }) => moved(event.pageX - from.x, event.pageY - from.y),
      onResponderRelease: done,
      onResponderTerminate: done,
    };
  };

  const names = () => (props.chart.kind === "pie" ? pieRows(data()).map(({ name }) => name) : data().series.slice(0, MOST_SERIES).map(({ name }) => name));
  const left = () => data().series.length - MOST_SERIES;

  return (
    <View
      testID={`chart-${props.chart.id}`}
      class={`group absolute gap-2 rounded-(--radius-lg) border bg-page p-3 transition-colors duration-100 ${
        props.selected ? "border-page-primary outline-1 outline-page-primary" : "border-page-border"
      }`}
      style={box()}
      accessibilityLabel={`Chart${props.chart.title ? `, ${props.chart.title}` : ""}`}
    >
      {/* Under the plot, so that the plot has the pointer for its values. */}
      <View
        class="absolute inset-0 cursor-move"
        {...drag((x, y) => moving.set({ x, y }), drop)}
      />
      <View class="h-6 flex-row items-center gap-2" style={{ pointerEvents: "box-none" }}>
        <Text class="pointer-events-none min-w-0 flex-1 truncate text-sm font-semibold text-page-foreground">{props.chart.title}</Text>
        <Menu
          align="end"
          trigger={<IconButton icon="moreHorizontal" size="xs" accessibilityLabel="Chart options" tooltip="Chart options" variant="page" />}
        >
          <Submenu label="Chart type" icon="chartColumn">
            <Each of={KINDS} key={(one: (typeof KINDS)[number]) => one.kind}>
              {(one) => (
                <MenuItem
                  label={one().label}
                  icon={one().icon}
                  checked={props.chart.kind === one().kind}
                  onSelect={() => change({ kind: one().kind })}
                />
              )}
            </Each>
          </Submenu>
          <MenuItem label="Title…" icon="type" onSelect={() => titleDraft.set(props.chart.title)} />
          <If when={props.chart.kind !== "pie" && props.chart.kind !== "scatter" && props.chart.kind !== "line"}>
            <MenuItem label="Stack the series" checked={props.chart.stacked} onSelect={() => change({ stacked: !props.chart.stacked })} />
          </If>
          <MenuItem label="First row is a header" checked={props.chart.hasHeader} onSelect={() => change({ hasHeader: !props.chart.hasHeader })} />
          <MenuSeparator />
          <MenuItem
            label="Delete chart"
            icon="trash"
            destructive
            onSelect={() => {
              const { id } = props.chart;
              open.act((book) => book.deleteChart(id));
              props.onDeselect();
            }}
          />
        </Menu>
      </View>
      <View class="min-h-0 flex-1" style={{ pointerEvents: "box-none" }}>
        <ChartPlot chart={props.chart} data={data()} width={box().width} height={box().height} />
      </View>
      <If when={names().length > 1}>
        <View class="pointer-events-none flex-row flex-wrap justify-center gap-x-3 gap-y-1">
          <Each of={names()} key="index">
            {(name, index) => (
              <View class="flex-row items-center gap-1.5">
                <View class={`size-2 rounded-[2px] ${KEY[index()]}`} />
                <Text class="max-w-32 truncate text-[11px] text-page-muted-foreground">{name() || `Series ${index() + 1}`}</Text>
              </View>
            )}
          </Each>
          <If when={props.chart.kind !== "pie" && left() > 0}>
            <Text class="text-[11px] text-page-muted-foreground">{left()} more not drawn</Text>
          </If>
        </View>
      </If>
      <View
        class="absolute bottom-0 right-0 size-4 cursor-nwse-resize opacity-0 group-hover:opacity-100"
        accessibilityElementsHidden
        {...drag((x, y) => sizing.set({ x, y }), resize)}
      >
        <View class="absolute bottom-1 right-1 size-2 border-b-2 border-r-2 border-page-muted-foreground" />
      </View>
      <If when={titleDraft() !== null}>
        <Dialog
          open
          onOpenChange={(isOpen) => !isOpen && titleDraft.set(null)}
          title="Chart title"
          width="sm"
          footer={
            <>
              <Button variant="secondary" label="Cancel" onPress={() => titleDraft.set(null)} />
              <Button
                variant="primary"
                label="Save"
                onPress={() => {
                  change({ title: titleDraft()?.trim() ?? "" });
                  titleDraft.set(null);
                }}
              />
            </>
          }
        >
          <Field
            label="Title"
            value={titleDraft() ?? ""}
            onChange={titleDraft.set}
            onSubmit={() => {
              change({ title: titleDraft()?.trim() ?? "" });
              titleDraft.set(null);
            }}
            help="Leave it empty for a chart without a title."
          />
        </Dialog>
      </If>
    </View>
  );
}

function ChartPlot(props: { chart: NativeChart; data: NativeChartData; width: number; height: number }) {
  const hovered = signal<number | null>(null);
  const series = () => props.data.series.slice(0, MOST_SERIES);
  const rows = computed(() => chartRows(props.data));
  const kind = () => props.chart.kind;
  const isBars = () => kind() === "column" || kind() === "bar" || kind() === "area";
  const ticks = computed(() => axisTicks(valuesOf(props.chart, props.data), Math.max(2, Math.floor(props.height / 60)), isBars()));
  const acrossTicks = computed(() => axisTicks(valuesOf(props.chart, props.data), Math.max(2, Math.floor(props.width / 90)), true));
  const domain = (values: number[]): [number, number] => [values[0], values[values.length - 1]];
  const isLarge = () => Math.max(...ticks().map(Math.abs)) >= 10_000;
  const short = (text: unknown, most: number) => {
    const all = String(text ?? "");
    return all.length > most ? `${all.slice(0, most - 1)}…` : all;
  };
  const labelCount = () => Math.max(2, Math.floor(props.width / 70));
  const label = () => `${props.chart.title || "Chart"}, ${series().map(({ name }) => name).filter(Boolean).join(", ")}`;
  const spoken = () => {
    const row = hovered() === null ? undefined : rows()[hovered()!];
    return row && `${row.name}: ${series().map((one, i) => `${one.name} ${row[seriesKey(i)] ?? "none"}`).join(", ")}`;
  };

  const tooltip = () => (
    <If when={hovered() !== null && rows()[hovered()!]}>
      {(row) => (
        <View class="gap-0.5 rounded-(--radius) border border-page-border bg-page px-2 py-1.5 shadow-md">
          <Text class="text-[11px] font-medium text-page-foreground">{short((row() as ChartRow).name, 40)}</Text>
          <Each of={series()} key="index">
            {(one, index) => (
              <View class="flex-row items-center gap-1.5">
                <View class={`h-0.5 w-2.5 rounded-(--radius-full) ${KEY[index()]}`} />
                <Text class="text-[11px] text-page-muted-foreground">{one().name}</Text>
                <Text class="text-[11px] tabular-nums text-page-foreground">
                  {(row() as ChartRow)[seriesKey(index())] == null ? "–" : chartNumber(Number((row() as ChartRow)[seriesKey(index())]))}
                </Text>
              </View>
            )}
          </Each>
        </View>
      )}
    </If>
  );

  return (
    <If when={series().length > 0 && rows().length > 0} else={<Text class="text-xs text-page-muted-foreground">There are no numbers in {props.chart.range}</Text>}>
      <If when={kind() === "column"}>
        <Plot
          data={rows()}
          xScale={{ type: "band", paddingInner: 0.3, paddingOuter: 0.15, maxBandWidth: 24 * series().length + 8, groupPadding: 0.1 }}
          yScale={{ type: "linear", domain: domain(ticks()) }}
          accessibilityLabel={label()}
          accessibilityValue={{ text: spoken() }}
          motion={MOTION}
          crossLineClass="w-full h-full bg-page-foreground/5"
          tooltipPlacement="pointer"
          tooltipOffset={8}
          tooltipContent={tooltip()}
          onHoverChange={({ index }) => hovered.set(index)}
          class="mb-6 ml-10 min-h-0 flex-1"
        >
          <Grid y={ticks()} class="stroke-page-border" />
          <Each of={series()} key="index">
            {(_, index) => (
              <Bar
                value={seriesKey(index())}
                stack={props.chart.stacked ? "all" : undefined}
                cornerRadii={!props.chart.stacked || index() === series().length - 1 ? { topLeft: 4, topRight: 4 } : 0}
                class={`${FILL[index()]} ${props.chart.stacked ? "stroke-page stroke-1" : ""}`}
              />
            )}
          </Each>
          <Grid y={[0]} class="stroke-page-muted-foreground/60" />
          <PlotAxis placement="left" tickValues={ticks()} format={(value) => chartNumber(value, isLarge())} labelClass={`pr-2 ${LABEL}`} />
          <PlotAxis ticks={labelCount()} format={(at) => short(rows()[at]?.name, 12)} labelClass={`pt-1.5 ${LABEL}`} />
        </Plot>
      </If>
      <If when={kind() === "bar"}>
        <Plot
          data={rows()}
          yScale={{ type: "band", paddingInner: 0.3, paddingOuter: 0.15, maxBandWidth: 24 * series().length + 8, groupPadding: 0.1 }}
          xScale={{ type: "linear", domain: domain(acrossTicks()) }}
          accessibilityLabel={label()}
          accessibilityValue={{ text: spoken() }}
          motion={MOTION}
          crossLineClass="w-full h-full bg-page-foreground/5"
          tooltipPlacement="pointer"
          tooltipOffset={8}
          tooltipContent={tooltip()}
          onHoverChange={({ index }) => hovered.set(index)}
          class="mb-6 ml-20 mr-3 min-h-0 flex-1"
        >
          <Grid x={acrossTicks()} class="stroke-page-border" />
          <Each of={series()} key="index">
            {(_, index) => (
              <Bar
                value={seriesKey(index())}
                stack={props.chart.stacked ? "all" : undefined}
                cornerRadii={!props.chart.stacked || index() === series().length - 1 ? { topRight: 4, bottomRight: 4 } : 0}
                class={`${FILL[index()]} ${props.chart.stacked ? "stroke-page stroke-1" : ""}`}
              />
            )}
          </Each>
          <Grid x={[0]} class="stroke-page-muted-foreground/60" />
          <PlotAxis placement="left" ticks={Math.max(2, Math.floor(props.height / 24))} format={(at) => short(rows()[at]?.name, 12)} labelClass={`pr-2 ${LABEL}`} />
          <PlotAxis tickValues={acrossTicks()} format={(value) => chartNumber(value, isLarge())} labelClass={`pt-1.5 ${LABEL}`} />
        </Plot>
      </If>
      <If when={kind() === "line" || kind() === "area"}>
        <Plot
          data={rows()}
          yScale={{ type: "linear", domain: domain(ticks()) }}
          accessibilityLabel={label()}
          accessibilityValue={{ text: spoken() }}
          motion={MOTION}
          crossLineClass="w-px h-full bg-page-muted-foreground/50"
          tooltipPlacement="pointer"
          tooltipOffset={10}
          tooltipContent={tooltip()}
          onHoverChange={({ index }) => hovered.set(index)}
          class="mb-6 ml-10 mr-2 min-h-0 flex-1"
        >
          <Grid y={ticks()} class="stroke-page-border" />
          <Each of={series()} key="index">
            {(_, index) => {
              const top = (row: ChartRow) =>
                props.chart.stacked
                  ? series().reduce((sum, __, i) => (i <= index() ? sum + Number(row[seriesKey(i)] ?? 0) : sum), 0)
                  : (row[seriesKey(index())] as number);
              return (
                <>
                  <If when={kind() === "area"}>
                    <Area
                      curve="linear"
                      y1={top}
                      y0={props.chart.stacked ? (row: ChartRow) => top(row) - Number(row[seriesKey(index())] ?? 0) : 0}
                      hoverDotClass="hidden"
                      class={WASH[index()]}
                    />
                  </If>
                  <Line
                    curve="linear"
                    y={kind() === "area" ? top : seriesKey(index())}
                    hoverDotClass={`size-2.5 rounded-(--radius-full) border-2 border-page ${KEY[index()]}`}
                    class={`${STROKE[index()]} stroke-2`}
                  />
                </>
              );
            }}
          </Each>
          <PlotAxis placement="left" tickValues={ticks()} format={(value) => chartNumber(value, isLarge())} labelClass={`pr-2 ${LABEL}`} />
          <PlotAxis ticks={labelCount()} format={(at) => short(rows()[at]?.name, 12)} labelClass={`pt-1.5 ${LABEL}`} />
        </Plot>
      </If>
      <If when={kind() === "pie"}>
        <PiePlot data={props.data} label={label()} />
      </If>
      <If when={kind() === "scatter"}>
        <ScatterPlot data={props.data} label={label()} width={props.width} height={props.height} />
      </If>
    </If>
  );
}

function PiePlot(props: { data: NativeChartData; label: string }) {
  const hovered = signal<number | null>(null);
  const slices = computed(() => pieRows(props.data));
  const total = () => slices().reduce((sum, { value }) => sum + value, 0);
  const share = (value: number) => `${Math.round((value / Math.max(total(), Number.MIN_VALUE)) * 1000) / 10}%`;
  const at = () => (hovered() === null ? undefined : slices()[hovered()!]);
  return (
    <Plot
      data={slices()}
      accessibilityLabel={props.label}
      accessibilityValue={{ text: at() && `${at()!.name}, ${chartNumber(at()!.value)}, ${share(at()!.value)}` }}
      motion={MOTION}
      tooltipPlacement="pointer"
      tooltipOffset={10}
      tooltipContent={
        <If when={at()}>
          {(slice) => (
            <View class="gap-0.5 rounded-(--radius) border border-page-border bg-page px-2 py-1.5 shadow-md">
              <Text class="text-[11px] font-medium text-page-foreground">{slice().name}</Text>
              <Text class="text-[11px] tabular-nums text-page-muted-foreground">
                {chartNumber(slice().value)} ({share(slice().value)})
              </Text>
            </View>
          )}
        </If>
      }
      onHoverChange={({ index }) => hovered.set(index)}
      class="min-h-0 flex-1"
    >
      <Pie value="value" padAngle={0.015} sliceClass={(_, index) => FILL[index % FILL.length]} hoverLift={4} hoverDim={0.7} />
    </Plot>
  );
}

function ScatterPlot(props: { data: NativeChartData; label: string; width: number; height: number }) {
  const hovered = signal<number | null>(null);
  const points = computed(() => scatterRows(props.data));
  const across = computed(() => axisTicks(points().map(({ x }) => x), Math.max(2, Math.floor(props.width / 90)), false));
  const up = computed(() => axisTicks(points().map(({ y }) => y), Math.max(2, Math.floor(props.height / 60)), false));
  const at = () => (hovered() === null ? undefined : points()[hovered()!]);
  const keys = () => props.data.series.slice(0, MOST_SERIES).map((_, index) => seriesKey(index));
  const colors = () => [
    token("page-chart-1"),
    token("page-chart-2"),
    token("page-chart-3"),
    token("page-chart-4"),
    token("page-chart-5"),
    token("page-chart-6"),
    token("page-chart-7"),
    token("page-chart-8"),
  ];
  return (
    <Plot
      data={points()}
      x="x"
      xScale={{ type: "linear", domain: [across()[0], across()[across().length - 1]] }}
      yScale={{ type: "linear", domain: [up()[0], up()[up().length - 1]] }}
      colorScale={{ type: "ordinal", domain: keys(), range: colors() }}
      accessibilityLabel={props.label}
      accessibilityValue={{ text: at() && `${chartNumber(at()!.x)}, ${chartNumber(at()!.y)}` }}
      motion={MOTION}
      tooltipPlacement="pointer"
      tooltipOffset={10}
      tooltipContent={
        <If when={at()}>
          {(point) => (
            <View class="rounded-(--radius) border border-page-border bg-page px-2 py-1.5 shadow-md">
              <Text class="text-[11px] tabular-nums text-page-foreground">
                {chartNumber(point().x)}, {chartNumber(point().y)}
              </Text>
            </View>
          )}
        </If>
      }
      onHoverChange={({ index }) => hovered.set(index)}
      class="mb-6 ml-10 mr-2 min-h-0 flex-1"
    >
      <Grid x={across()} y={up()} class="stroke-page-border" />
      <Dot value="y" r={4} color="series" class="stroke-page stroke-2" hoverDotClass="rounded-(--radius-full) outline-2 outline-offset-1 outline-page-foreground" />
      <PlotAxis placement="left" tickValues={up()} format={(value) => chartNumber(value, Math.max(...up()) >= 10_000)} labelClass={`pr-2 ${LABEL}`} />
      <PlotAxis tickValues={across()} format={(value) => chartNumber(value, Math.max(...across()) >= 1_000_000)} labelClass={`pt-1.5 ${LABEL}`} />
    </Plot>
  );
}
