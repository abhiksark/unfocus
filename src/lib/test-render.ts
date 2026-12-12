// src/lib/test-render.ts
import { compile } from "svelte/compiler";

// Load the actual components, including their child components, in Bun tests.
Bun.plugin({
  name: "svelte-component-tests",
  setup(build) {
    build.onLoad({ filter: /\.svelte$/ }, async ({ path }) => ({
      contents: compile(await Bun.file(path).text(), {
        filename: path,
        generate: "server"
      }).js.code,
      loader: "js"
    }));
  }
});

export function matchingText(html: string, selector: string, attribute?: string): string[] {
  const matches: string[] = [];
  new HTMLRewriter().on(selector, {
    element(element) {
      matches.push(attribute ? element.getAttribute(attribute) ?? "" : "");
    },
    text(chunk) {
      if (!attribute) matches[matches.length - 1] += chunk.text;
    }
  }).transform(html);
  return matches.map((text) => text.trim().replace(/\s+/g, " "));
}
