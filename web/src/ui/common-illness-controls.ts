/**
 * The household's common illness setting in the Options flyout: whether
 * colds and flu can begin (issue 380, [IL-settings] in
 * docs/specs/2026-11-28-illness.md). Like the death setting, the box reflects
 * the simulation's state and a change only enqueues a command, which the drain
 * applies on the next flush. Build mode refuses the command, so the box is
 * disabled there as the death setting's is.
 */
export class CommonIllnessControls {
  constructor(
    private readonly source: {
      commonIllnessEnabled(): boolean;
      setCommonIllnessEnabled(enabled: boolean): boolean;
    },
    private readonly input: { checked: boolean; disabled: boolean },
  ) {}

  update(): void { this.input.checked = this.source.commonIllnessEnabled(); }
  change(): boolean { return this.source.setCommonIllnessEnabled(this.input.checked); }
  setDisabled(disabled: boolean): void { this.input.disabled = disabled; }
}
