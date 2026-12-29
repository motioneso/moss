export interface GateRequirement {
  readonly gates: RegExp;
  readonly env: readonly { readonly name: string; readonly fix: string }[];
}
export interface GateNote {
  readonly gates: RegExp;
  readonly note: string;
}
export const REQUIREMENTS: readonly GateRequirement[];
export const NOTES: readonly GateNote[];
export function preflight(
  gate: string,
  env?: Readonly<Record<string, string | undefined>>,
  root?: string
): { missing: { name: string; fix: string }[]; notes: string[] };
