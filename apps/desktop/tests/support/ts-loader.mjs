import { existsSync } from "node:fs";
import { register } from "node:module";
import { fileURLToPath } from "node:url";

const resolver = `
import { existsSync } from "node:fs";
import { fileURLToPath } from "node:url";
export function resolve(specifier, context, next) {
  if (specifier.startsWith(".") || specifier.startsWith("/")) {
    const base = fileURLToPath(new URL(specifier, context.parentURL));
    if (!existsSync(base)) {
      for (const suffix of [".ts", ".tsx", "/index.ts"]) {
        const candidate = specifier + suffix;
        if (existsSync(fileURLToPath(new URL(candidate, context.parentURL)))) {
          return next(candidate, context);
        }
      }
    }
  }
  return next(specifier, context);
}
`;

register(`data:text/javascript,${encodeURIComponent(resolver)}`, import.meta.url);
