/** Wording and buttons for the Search data section of the Search model page. */
export function describe(status) {
  const run = status?.run;
  const other = Number(status?.otherModel) || 0;
  if (run?.status === "running") {
    return {
      text: `Updating ${run.staged} of ${run.total} passages`,
      button: "Cancel",
      act: "cancel"
    };
  }
  if (run?.status === "failed" && other > 0) {
    return {
      text: "The last update stopped",
      button: "Try again",
      act: "start"
    };
  }
  if (other > 0) {
    const noun = other === 1 ? "passage uses" : "passages use";
    return { text: `${other} ${noun} another model`, button: "Update", act: "start" };
  }
  return null;
}
