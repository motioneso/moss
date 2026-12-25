export type AddedLines = Map<string, { line: number; text: string }[]>;
export function findStagedProblems(
  status: string,
  added: AddedLines,
  baseHas: (path: string) => boolean
): string[];
export function parseAddedLines(diff: string): AddedLines;
