export function summaryTitle(completedRound: number): string {
  return `ROUND ${completedRound}`;
}

export function preRoundTitle(completedRound: number): string {
  return `ROUND ${completedRound + 1}`;
}
