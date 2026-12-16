/// Whether a pane shows the viewer's side of the mines: a pane of a local
/// player or a teammate, and every pane when the viewer only spectates.
export function ownPane(
  spectating: boolean,
  paneTeam: number,
  localTeams: Set<number>,
): boolean {
  return spectating || localTeams.has(paneTeam);
}

/// Whether a burying mine is drawn in a pane: in every pane while secrecy is
/// off, and only in an own pane while it is on.
export function mineVisible(secrecy: boolean, own: boolean): boolean {
  return !secrecy || own;
}
