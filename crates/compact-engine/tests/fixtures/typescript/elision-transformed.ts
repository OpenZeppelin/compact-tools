// biome-ignore lint/style/useImportType: the engine keeps this import, so linking fails.
import { Shape } from './shapes.ts';

// The enum sends this file through the Transform pass.
export enum Kind {
  Unit = 0,
}

export const unit: Shape = { kind: 'unit', side: Kind.Unit };
