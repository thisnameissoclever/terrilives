export interface CareerMinigameSource {
  careerMinigamesEnabled(): boolean;
  setCareerMinigamesEnabled(enabled: boolean): boolean;
}

export class CareerMinigameControls {
  private last: boolean | null = null;
  private blocked = false;

  constructor(private readonly sim: CareerMinigameSource, private readonly input: HTMLInputElement) {}

  update(): void {
    const enabled = this.sim.careerMinigamesEnabled();
    if (this.last === enabled) return;
    this.last = enabled;
    this.input.checked = enabled;
  }

  change(): void {
    const checked = this.input.checked;
    this.last = this.sim.setCareerMinigamesEnabled(checked) ? checked : this.sim.careerMinigamesEnabled();
    this.input.checked = this.last;
  }

  setDisabled(disabled: boolean): void {
    if (this.blocked === disabled) return;
    this.blocked = disabled;
    this.input.disabled = disabled;
  }
}
