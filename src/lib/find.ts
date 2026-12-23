/** In lower case with every character where it was, so a place in the result is the same place in the text. */
function fold(text: string): string {
  const lower = text.toLowerCase();
  if (lower.length === text.length) return lower;
  return Array.from(text, (char) => (char.toLowerCase().length === char.length ? char.toLowerCase() : char)).join("");
}

/** Where `query` starts in `text`, in upper or lower case. Matches do not overlap, and a blank query has none. */
export function findMatches(text: string, query: string): number[] {
  if (query.trim() === "") return [];
  const haystack = fold(text);
  const needle = fold(query);
  const starts: number[] = [];
  for (let at = haystack.indexOf(needle); at >= 0; at = haystack.indexOf(needle, at + needle.length)) starts.push(at);
  return starts;
}
