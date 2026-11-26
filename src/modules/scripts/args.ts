/**
 * Split a command-line-like string into arguments: whitespace separates, "double" or
 * 'single' quotes group, backslash escapes the next character outside single quotes.
 * Throws on an unterminated quote.
 */
export function splitArgs(input: string): string[] {
  const args: string[] = [];
  let cur = "";
  let has = false;
  let quote: '"' | "'" | null = null;
  for (let i = 0; i < input.length; i++) {
    const ch = input[i];
    if (quote) {
      if (ch === quote) quote = null;
      else if (ch === "\\" && quote === '"' && i + 1 < input.length) cur += input[++i];
      else cur += ch;
    } else if (ch === '"' || ch === "'") {
      quote = ch;
      has = true;
    } else if (ch === "\\" && i + 1 < input.length) {
      cur += input[++i];
      has = true;
    } else if (/\s/.test(ch)) {
      if (has) args.push(cur);
      cur = "";
      has = false;
    } else {
      cur += ch;
      has = true;
    }
  }
  if (quote) throw new Error(`Unterminated ${quote} quote in arguments`);
  if (has) args.push(cur);
  return args;
}
