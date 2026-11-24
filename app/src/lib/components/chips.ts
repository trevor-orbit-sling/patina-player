/** One option in a ChipGroup. */
export interface Option<V> {
  value: V;
  label: string;
  icon?: string;
  solidIcon?: boolean;
  /** A colour swatch shown before the label (seed presets). The value is data, not a UI literal. */
  swatch?: string;
  /** Why the option cannot be chosen. Shown as its tooltip. */
  disabledReason?: string;
}
