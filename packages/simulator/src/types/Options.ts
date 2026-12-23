import type {
  CoinPublicKey,
  ContractAddress,
} from '@midnightntwrk/compact-runtime-v1';
import type { BackendKind } from '../backend/Backend.js';
import type { LiveContext } from '../live/LiveContext.js';

/**
 * Base configuration options for simulator constructors.
 *
 * @template P - Private state type
 * @template W - Witnesses type
 */
export type BaseSimulatorOptions<P, W> = {
  /** Initial private state (uses default if not provided) */
  privateState?: P;
  /** Witness functions (uses default if not provided) */
  witnesses?: W;
  /** Coin public key for transactions */
  coinPK?: CoinPublicKey;
  /** Contract deployment address */
  contractAddress?: ContractAddress;
  /**
   * Block time the kernel's time operations observe, in seconds since the
   * epoch. Defaults to `0` so simulated runs are reproducible; the runtime
   * would otherwise stamp wall-clock time.
   */
  time?: number;
};

/**
 * Options for `createSimulator`'s async `create`. Extends the base construction
 * options with backend selection and the live-world injection seam.
 *
 * @template P - Private state type.
 * @template W - Witnesses type.
 */
export interface SimulatorOptions<P, W> extends BaseSimulatorOptions<P, W> {
  /**
   * Force a backend instead of reading `MIDNIGHT_BACKEND`. Mainly for tests that
   * pin a backend regardless of the environment.
   */
  backend?: BackendKind;
  /**
   * The live world, supplied by the caller's harness. In live mode this
   * is used if provided; otherwise the globally registered live backend (see
   * `registerLiveBackend`) is used. Ignored in dry mode.
   */
  live?: LiveContext<P>;
  /** Dry only: override the deterministic alias→key derivation (OQ4). */
  signerKeys?: Readonly<Record<string, CoinPublicKey>>;
  /** Live only: the prefunded alias pool (max `MAX_LIVE_SIGNERS`). */
  liveAliases?: readonly string[];
  /** Live only: resolve an alias to its wallet's coin public key. */
  resolveLiveKey?: (alias: string) => CoinPublicKey | Promise<CoinPublicKey>;
}
