import { describe, expect, test } from "bun:test";
import { compile, type AST } from "svelte/compiler";
import { activityIntervals, activityShares, activityStripBoundaries, activityWindowLabel, breakEventLabel, createBreakMarkerLoader, visibleAxisLabels } from "./activity-strip";
import type { BreakHistoryEvent } from "./history";

describe("activity interval presentation", () => {
  test("reserves measured endpoint space and prioritizes the selected day boundary", () => {
    const labels = [
      { left: -3, width: 30, isDayStart: false },
      { left: 120, width: 40, isDayStart: false },
      { left: 165, width: 40, isDayStart: true },
      { left: 727, width: 15, isDayStart: false }
    ];
    expect(visibleAxisLabels(labels, 802, 72)).toEqual([false, false, true, false]);
    expect(visibleAxisLabels(labels, 802, 22)).toEqual([false, false, true, true]);
    expect(visibleAxisLabels(labels, 100, 72)).toEqual([false, false, false, false]);
  });

  test("uses label widths after a font or locale change", () => {
    expect(visibleAxisLabels([
      { left: 30, width: 20, isDayStart: false },
      { left: 70, width: 20, isDayStart: false }
    ], 200, 20)).toEqual([true, true]);
    expect(visibleAxisLabels([
      { left: 30, width: 48, isDayStart: false },
      { left: 70, width: 48, isDayStart: false }
    ], 200, 20)).toEqual([true, false]);
  });
  test("preserves equal active and away shares rather than overlapping them", () => {
    expect(activityShares({ activeRatio: 0.5, afkRatio: 0.5 })).toEqual({ active: 0.5, away: 0.5, unknown: 0 });
    expect(activityShares({ activeRatio: 0.25, afkRatio: 0.25 })).toEqual({ active: 0.25, away: 0.25, unknown: 0.5 });
    expect(activityShares({ activeRatio: NaN, afkRatio: -1 })).toEqual({ active: 0, away: 0, unknown: 1 });
    expect(activityShares({ activeRatio: 0.8, afkRatio: 0.8 }).away).toBeCloseTo(0.2);
  });

  test("places event boundaries in one half-open interval and excludes outside events", () => {
    const end = new Date(2026, 8, 14, 14, 0).getTime();
    const start = end - 3_600_000;
    const events: BreakHistoryEvent[] = [
      { atMs: start - 1, kind: "naturalIdle" },
      { atMs: start, kind: "scheduledShown" },
      { atMs: start + 1_800_000, kind: "manualTakeBreak" },
      { atMs: end, kind: "fullscreenSuppress" }
    ];
    const intervals = activityIntervals({ windowSeconds: 3_600, strip: [
      { activeRatio: 0.5, afkRatio: 0.5 }, { activeRatio: 0, afkRatio: 0 }
    ] }, end, events);
    expect(intervals[0].events).toEqual([events[1]]);
    expect(intervals[1].events).toEqual([events[2]]);
    expect(intervals[0].details).toBe("15m active · 15m away · 0m unclassified");
    expect(intervals[1].details).toBe("0m active · 0m away · 30m unclassified");
    expect(intervals[1].endMs).toBe(end);
    const formatter = new Intl.DateTimeFormat([], {
      month: "short", day: "numeric", hour: "numeric", minute: "2-digit"
    });
    expect(activityWindowLabel(86_400, end)).toBe(
      `${formatter.format(end - 86_400_000)} – ${formatter.format(end)}`
    );
    expect(breakEventLabel(events[1])).toContain("Scheduled break shown");
  });
});

test("late marker responses cannot replace a newer window or survive cancellation", async () => {
  const requests: Array<{ resolve: (events: BreakHistoryEvent[]) => void; reject: () => void }> = [];
  const applied: BreakHistoryEvent[][] = [];
  let failures = 0;
  const loader = createBreakMarkerLoader(
    () => new Promise((resolve, reject) => requests.push({ resolve, reject })),
    (events) => applied.push(events),
    () => failures++
  );
  const first = loader.load(0, 100);
  const second = loader.load(100, 200);
  const fresh: BreakHistoryEvent[] = [{ atMs: 150, kind: "manualTakeBreak" }];
  requests[1].resolve(fresh);
  await second;
  requests[0].reject();
  await first;
  expect(applied).toEqual([fresh]);
  expect(failures).toBe(0);
  const hidden = loader.load(200, 300);
  loader.cancel();
  requests[2].resolve([]);
  await hidden;
  expect(applied).toEqual([fresh]);
  const failed = loader.load(200, 300);
  requests[3].reject();
  await failed;
  expect(failures).toBe(1);
});

test("activityStripBoundaries and activityIntervals include per-bucket focus switches", () => {
  const endMs = 1_700_000_000_000;
  const boundaries = activityStripBoundaries(3_600, endMs, 2);
  expect(boundaries).toEqual([endMs - 3_600_000, endMs - 1_800_000, endMs]);

  const intervals = activityIntervals(
    {
      windowSeconds: 3_600,
      strip: [
        { activeRatio: 0.5, afkRatio: 0 },
        { activeRatio: 1, afkRatio: 0 }
      ]
    },
    endMs,
    [],
    [0, 9]
  );
  expect(intervals[0].focusSwitches).toBe(0);
  expect(intervals[0].details).not.toContain("switch");
  expect(intervals[1].focusSwitches).toBe(9);
  expect(intervals[1].details).toContain("9 switches");
});

function staticAttribute(element: AST.RegularElement, name: string): string | null {
  const attribute = element.attributes.find(
    (candidate): candidate is AST.Attribute =>
      candidate.type === "Attribute" && candidate.name === name
  );
  if (!attribute || attribute.value === true || !Array.isArray(attribute.value)) return null;
  if (attribute.value.length !== 1 || attribute.value[0].type !== "Text") return null;
  return attribute.value[0].data;
}

function hasAttribute(element: AST.RegularElement, name: string): boolean {
  return element.attributes.some(
    (candidate) => candidate.type === "Attribute" && candidate.name === name
  );
}

describe("ActivityStrip decluttered markup and SVG markers", () => {
  test("removes permanent instructional/unclassified filler, replaces raw diamond glyphs with SVGs, and compiles with zero warnings", async () => {
    const source = await Bun.file(new URL("./ActivityStrip.svelte", import.meta.url)).text();
    const compiled = compile(source, {
      filename: "src/lib/ActivityStrip.svelte",
      generate: false,
      modernAst: true
    });
    expect(compiled.warnings).toEqual([]);
    expect(source).not.toContain("◆");
    expect(source).not.toContain("Each bar represents 30 minutes");
    expect(source).not.toContain("Unclassified time has no confirmed active or away reading.");
    expect(source).not.toContain(".chart-note");
    expect(source).toContain('title="No confirmed active or away reading"');
    expect(source).toContain("<svg");
    expect(source).toContain("onmouseleave");
    expect(source).toContain("onfocusout");
    expect(source).toContain("min-height: 1.6em; max-height: 5.5em;");

    let chartHasFocusOut = false;
    let stripHasMouseLeave = false;
    let readoutHasDynamicTabIndex = false;
    let unclassifiedLegendTitle = null as string | null;
    const diamondSvgs: Array<{ ancestors: string[]; pathD: string | null }> = [];

    function visit(value: unknown, ancestors: string[]) {
      if (Array.isArray(value)) {
        for (const item of value) visit(item, ancestors);
        return;
      }
      if (value === null || typeof value !== "object") return;

      let nextAncestors = ancestors;
      if ((value as { type?: string }).type === "RegularElement") {
        const element = value as AST.RegularElement;
        const classes = new Set(
          (staticAttribute(element, "class") ?? "").split(/\s+/).filter(Boolean)
        );
        const tagKey = `${element.name}${classes.size ? `.${[...classes].join(".")}` : ""}`;

        if (classes.has("activity-chart")) {
          chartHasFocusOut = hasAttribute(element, "onfocusout");
        }
        if (classes.has("strip")) {
          stripHasMouseLeave = hasAttribute(element, "onmouseleave");
        }
        if (classes.has("readout")) {
          readoutHasDynamicTabIndex =
            hasAttribute(element, "tabindex") && staticAttribute(element, "tabindex") === null;
        }
        if (
          element.name === "li" &&
          ancestors.some((key) => key === "ul.legend") &&
          element.fragment.nodes.some(
            (node) =>
              node.type === "RegularElement" &&
              node.name === "i" &&
              staticAttribute(node, "class") === "unknown"
          )
        ) {
          unclassifiedLegendTitle = staticAttribute(element, "title");
        }
        if (element.name === "svg") {
          expect(staticAttribute(element, "width")).toBe("12");
          expect(staticAttribute(element, "height")).toBe("12");
          expect(staticAttribute(element, "viewBox")).toBe("0 0 12 12");
          expect(staticAttribute(element, "fill")).toBe("none");
          expect(staticAttribute(element, "stroke")).toBe("currentColor");
          expect(staticAttribute(element, "stroke-width")).toBe("1.5");
          expect(staticAttribute(element, "stroke-linejoin")).toBe("round");
          expect(staticAttribute(element, "aria-hidden")).toBe("true");
          const pathNode = element.fragment.nodes.find(
            (node): node is AST.RegularElement =>
              node.type === "RegularElement" && node.name === "path"
          );
          diamondSvgs.push({
            ancestors,
            pathD: pathNode ? staticAttribute(pathNode, "d") : null
          });
        }

        nextAncestors = [...ancestors, tagKey];
      }

      for (const child of Object.values(value as Record<string, unknown>)) {
        visit(child, nextAncestors);
      }
    }

    visit(compiled.ast.fragment, []);

    expect(chartHasFocusOut).toBe(true);
    expect(stripHasMouseLeave).toBe(true);
    expect(readoutHasDynamicTabIndex).toBe(true);
    expect(unclassifiedLegendTitle).toBe("No confirmed active or away reading");
    expect(diamondSvgs).toHaveLength(2);
    expect(diamondSvgs.every((svg) => svg.pathD === "M6 1.75L10.25 6L6 10.25L1.75 6Z")).toBe(true);
    expect(diamondSvgs.some((svg) => svg.ancestors.includes("span.marker"))).toBe(true);
    expect(diamondSvgs.some((svg) => svg.ancestors.includes("ul.legend"))).toBe(true);
    expect(source).toMatch(/!stripElement\?\.contains\(next\)\s*&&\s*!readoutElement\?\.contains\(next\)/);
  });

  test("focuses event.currentTarget in .bucket onclick so macOS WebKit pointer clicks pin .readout", async () => {
    const source = await Bun.file(new URL("./ActivityStrip.svelte", import.meta.url)).text();
    const compiled = compile(source, {
      filename: "src/lib/ActivityStrip.svelte",
      generate: false,
      modernAst: true
    });
    expect(compiled.warnings).toEqual([]);

    let bucketOnclickSource = null as string | null;
    let bucketOnclickCallsCurrentTargetFocus = false;

    function callsParamCurrentTargetFocus(node: unknown, paramName: string): boolean {
      if (Array.isArray(node)) {
        return node.some((item) => callsParamCurrentTargetFocus(item, paramName));
      }
      if (node === null || typeof node !== "object") return false;
      const record = node as Record<string, unknown>;
      if (record.type === "CallExpression" && Array.isArray(record.arguments) && record.arguments.length === 0) {
        const callee = record.callee as Record<string, unknown> | undefined;
        if (
          callee?.type === "MemberExpression" &&
          callee.computed === false &&
          (callee.property as { type?: string; name?: string } | undefined)?.type === "Identifier" &&
          (callee.property as { name?: string }).name === "focus"
        ) {
          const target = callee.object as Record<string, unknown> | undefined;
          if (
            target?.type === "MemberExpression" &&
            target.computed === false &&
            (target.property as { type?: string; name?: string } | undefined)?.type === "Identifier" &&
            (target.property as { name?: string }).name === "currentTarget" &&
            (target.object as { type?: string; name?: string } | undefined)?.type === "Identifier" &&
            (target.object as { name?: string }).name === paramName
          ) {
            return true;
          }
        }
      }
      return Object.values(record).some((child) => callsParamCurrentTargetFocus(child, paramName));
    }

    function visit(value: unknown) {
      if (Array.isArray(value)) {
        for (const item of value) visit(item);
        return;
      }
      if (value === null || typeof value !== "object") return;

      if ((value as { type?: string }).type === "RegularElement") {
        const element = value as AST.RegularElement;
        const classes = new Set(
          (staticAttribute(element, "class") ?? "").split(/\s+/).filter(Boolean)
        );
        if (element.name === "button" && classes.has("bucket")) {
          const onclickAttr = element.attributes.find(
            (candidate): candidate is AST.Attribute =>
              candidate.type === "Attribute" && candidate.name === "onclick"
          );
          if (onclickAttr) {
            bucketOnclickSource = source.slice(onclickAttr.start, onclickAttr.end);
            const attrValue = onclickAttr.value as unknown as {
              type?: string;
              expression?: {
                type?: string;
                params?: Array<{ type?: string; name?: string }>;
                body?: unknown;
              };
            };
            const expr = attrValue?.type === "ExpressionTag" ? attrValue.expression : undefined;
            const firstParam =
              expr?.type === "ArrowFunctionExpression" && expr.params?.length === 1
                ? expr.params[0]
                : undefined;
            if (firstParam?.type === "Identifier" && firstParam.name) {
              bucketOnclickCallsCurrentTargetFocus = callsParamCurrentTargetFocus(
                expr?.body,
                firstParam.name
              );
            }
          }
        }
      }

      for (const child of Object.values(value as Record<string, unknown>)) {
        visit(child);
      }
    }

    visit(compiled.ast.fragment);

    expect(bucketOnclickSource).toBe(
      "onclick={(event) => { focusedIndex = index; selectedIndex = index; event.currentTarget.focus(); }}"
    );
    expect(bucketOnclickCallsCurrentTargetFocus).toBe(true);
  });
});
