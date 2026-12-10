import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");

const skippedDirectories = new Set([
  ".git",
  "target",
  "node_modules",
  "dist",
  "build",
  "out",
  "coverage",
  ".vite",
  ".idea",
  ".vscode",
  "deliverables",
  "scratch",
  ".alma-snapshots"
]);

const languages = {
  ".rs": "rust",
  ".sql": "sql",
  ".js": "js",
  ".mjs": "js",
  ".cjs": "js",
  ".ts": "js",
  ".tsx": "js",
  ".vue": "vue",
  ".css": "css",
  ".scss": "scss",
  ".less": "scss",
  ".toml": "toml",
  ".json": "json",
  ".jsonc": "json",
  ".yaml": "yaml",
  ".yml": "yaml",
  ".html": "html"
};

const generatedName = /(^|[._-])(generated|gen|min|bundle)([._-]|$)/i;

function collectFiles(directory, result) {
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const fullPath = path.join(directory, entry.name);
    if (entry.isDirectory()) {
      if (!skippedDirectories.has(entry.name)) {
        collectFiles(fullPath, result);
      }
      continue;
    }
    if (!entry.isFile()) {
      continue;
    }
    if (generatedName.test(entry.name) || entry.name.endsWith(".d.ts")) {
      continue;
    }
    const language = languages[path.extname(entry.name)];
    if (language) {
      result.push({ fullPath, language });
    }
  }
}

function startsWith(text, index, token) {
  return text.startsWith(token, index);
}

function isWordCharacter(character) {
  return character !== undefined && /[A-Za-z0-9_$]/.test(character);
}

function regexCanStart(text, index) {
  let cursor = index - 1;
  while (cursor >= 0 && /\s/.test(text[cursor])) {
    cursor -= 1;
  }
  if (cursor < 0) {
    return true;
  }
  const before = text[cursor];
  if ("=([{!,:;?&|+-*%^~<>".includes(before)) {
    return true;
  }
  if (before === "/") {
    return false;
  }
  let end = cursor + 1;
  let start = end - 1;
  while (start > 0 && isWordCharacter(text[start - 1])) {
    start -= 1;
  }
  const word = text.slice(start, end);
  return ["return", "throw", "case", "delete", "void", "typeof", "instanceof", "in", "of", "yield", "await", "new"].includes(word);
}

function lineCommentTokens(language) {
  if (language === "sql") {
    return ["-" + "-"];
  }
  if (language === "toml" || language === "yaml") {
    return ["#"];
  }
  if (language === "js" || language === "vue" || language === "scss") {
    return ["/" + "/"];
  }
  if (language === "rust") {
    return ["/" + "/"];
  }
  return [];
}

function hasBlockComments(language) {
  return ["rust", "sql", "js", "vue", "css", "scss", "html"].includes(language);
}

function canStartString(language, quote, text, index) {
  if (language === "rust" && quote === "'") {
    let cursor = index + 1;
    if (text[cursor] === "\\") {
      cursor += 2;
    } else {
      cursor += 1;
    }
    return text[cursor] === "'";
  }
  return true;
}

function consumeQuoted(text, index, quote, language) {
  let cursor = index + 1;
  const triple = language === "toml" && text.startsWith(quote.repeat(3), index);
  if (triple) {
    cursor += 2;
  }
  while (cursor < text.length) {
    if (triple && text.startsWith(quote.repeat(3), cursor)) {
      return cursor + 3;
    }
    if (!triple && text[cursor] === "\\") {
      cursor += 2;
      continue;
    }
    if (text[cursor] === quote) {
      if (language === "sql" && text[cursor + 1] === quote) {
        cursor += 2;
        continue;
      }
      return cursor + 1;
    }
    cursor += 1;
  }
  return text.length;
}

function rawStringEnd(text, index, language) {
  if (language !== "rust") {
    return null;
  }
  if (index > 0 && isWordCharacter(text[index - 1])) {
    return null;
  }
  const match = /^(?:br|cr|b|c)?r(#*)"/.exec(text.slice(index));
  if (!match) {
    return null;
  }
  const terminator = `"${match[1]}`;
  const end = text.indexOf(terminator, index + match[0].length);
  return end === -1 ? text.length : end + terminator.length;
}

function consumeRegex(text, index) {
  let cursor = index + 1;
  let inClass = false;
  while (cursor < text.length) {
    const character = text[cursor];
    if (character === "\\") {
      cursor += 2;
      continue;
    }
    if (character === "\n") {
      return cursor;
    }
    if (character === "[") {
      inClass = true;
    } else if (character === "]") {
      inClass = false;
    } else if (character === "/" && !inClass) {
      cursor += 1;
      while (cursor < text.length && isWordCharacter(text[cursor])) {
        cursor += 1;
      }
      return cursor;
    }
    cursor += 1;
  }
  return text.length;
}

function scan(text, language) {
  const findings = [];
  const stack = [{ kind: "code", braceDepth: 0 }];
  const lineComments = lineCommentTokens(language);
  const blockComments = hasBlockComments(language);
  let index = 0;
  let line = 1;

  const move = (target) => {
    for (let cursor = index; cursor < target; cursor += 1) {
      if (text[cursor] === "\n") {
        line += 1;
      }
    }
    index = target;
  };

  while (index < text.length) {
    const context = stack[stack.length - 1];
    const character = text[index];

    if (context.kind === "template") {
      if (character === "\\") {
        move(Math.min(index + 2, text.length));
        continue;
      }
      if (text.startsWith("${", index)) {
        move(index + 2);
        stack.push({ kind: "code", braceDepth: 1 });
        continue;
      }
      if (character === "`") {
        move(index + 1);
        stack.pop();
        continue;
      }
      move(index + 1);
      continue;
    }

    if (context.kind === "string") {
      if (character === "\\" && context.quote !== "`") {
        move(Math.min(index + 2, text.length));
        continue;
      }
      if (text.startsWith(context.quote, index)) {
        move(index + context.quote.length);
        stack.pop();
        continue;
      }
      move(index + 1);
      continue;
    }

    const rawEnd = rawStringEnd(text, index, language);
    if (rawEnd !== null) {
      move(rawEnd);
      continue;
    }

    if (language === "sql" && character === "[" && context.kind === "code") {
      const close = text.indexOf("]", index + 1);
      move(close === -1 ? text.length : close + 1);
      continue;
    }

    if (character === '"' || character === "'" || character === "`") {
      if (character === "`" && (language === "js" || language === "vue")) {
        move(index + 1);
        stack.push({ kind: "template" });
        continue;
      }
      if (canStartString(language, character, text, index)) {
        const end = consumeQuoted(text, index, character, language);
        move(end);
        continue;
      }
    }

    if (language === "js" && character === "/" && regexCanStart(text, index)) {
      move(consumeRegex(text, index));
      continue;
    }

    const lineComment = lineComments.find((token) => startsWith(text, index, token));
    if (lineComment) {
      if (lineComment === "#" && language === "yaml" && index > 0 && !/\s/.test(text[index - 1])) {
        move(index + 1);
        continue;
      }
      if (
        language === "rust" &&
        ((startsWith(text, index, "///") && !startsWith(text, index, "////")) ||
          startsWith(text, index, "//!") ||
          startsWith(text, index, "// SAFETY:"))
      ) {
        const end = text.indexOf("\n", index);
        move(end === -1 ? text.length : end);
        continue;
      }
      findings.push({ line, token: lineComment });
      const end = text.indexOf("\n", index);
      move(end === -1 ? text.length : end);
      continue;
    }

    if (blockComments && startsWith(text, index, "<!--") && (language === "html" || language === "vue")) {
      findings.push({ line, token: "<!--" });
      const end = text.indexOf("-->", index + 4);
      move(end === -1 ? text.length : end + 3);
      continue;
    }

    if (blockComments && startsWith(text, index, "/*")) {
      findings.push({ line, token: "/*" });
      let depth = 1;
      let cursor = index + 2;
      while (cursor < text.length && depth > 0) {
        if (language === "rust" && text.startsWith("/*", cursor)) {
          depth += 1;
          cursor += 2;
        } else if (text.startsWith("*/", cursor)) {
          depth -= 1;
          cursor += 2;
        } else {
          cursor += 1;
        }
      }
      move(cursor);
      continue;
    }

    if (language === "js" && character === "{") {
      if (context.braceDepth > 0) {
        context.braceDepth += 1;
      }
      move(index + 1);
      continue;
    }

    if (language === "js" && character === "}") {
      if (context.braceDepth > 0) {
        context.braceDepth -= 1;
        if (context.braceDepth === 0 && stack.length > 1) {
          move(index + 1);
          stack.pop();
          continue;
        }
      }
      move(index + 1);
      continue;
    }

    move(index + 1);
  }

  return findings;
}

const files = [];
collectFiles(root, files);
files.sort((left, right) => left.fullPath.localeCompare(right.fullPath));

const violations = [];
for (const file of files) {
  const text = fs.readFileSync(file.fullPath, "utf8");
  for (const finding of scan(text, file.language)) {
    violations.push({
      file: path.relative(root, file.fullPath).split(path.sep).join("/"),
      line: finding.line,
      token: finding.token
    });
  }
}

if (violations.length > 0) {
  console.error(`Found ${violations.length} comment(s):`);
  for (const violation of violations) {
    console.error(`${violation.file}:${violation.line}: ${violation.token}`);
  }
  process.exit(1);
}

console.log(`Checked ${files.length} code files: no comments found.`);
process.exit(0);
