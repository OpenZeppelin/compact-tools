import type {
  CircuitContext,
  CoinPublicKey,
  StateValue,
} from '@midnightntwrk/compact-runtime-v1';
import type {
  ContextlessCircuits,
  IContractSimulator,
} from '../types/index.js';

/** The caller fields of a simulator, as a call takes them. */
interface CallerFields {
  callerOverride: CoinPublicKey | null;
  hasCallerOverride: boolean;
  persistentCallerOverride: CoinPublicKey | null;
}

const callerFields = (sim: CallerFields): CallerFields => ({
  callerOverride: sim.callerOverride,
  hasCallerOverride: sim.hasCallerOverride,
  persistentCallerOverride: sim.persistentCallerOverride,
});

/**
 * Takes the caller for a call that starts now and spends the single-use
 * caller. A call started while this one is pending runs as the persistent or
 * default caller.
 */
function takeCaller(sim: CallerFields): CallerFields {
  const taken = callerFields(sim);
  taken.hasCallerOverride ||= taken.callerOverride !== null;
  sim.callerOverride = null;
  sim.hasCallerOverride = false;
  return taken;
}

/** Builds a call's context as the caller it took when it started. */
function buildContext<P>(
  sim: CallerFields,
  caller: CallerFields,
  context: () => CircuitContext<P>,
): CircuitContext<P> {
  const current = callerFields(sim);
  Object.assign(sim, caller);
  try {
    return context();
  } finally {
    Object.assign(sim, current);
  }
}

/** The last impure call each simulator started, settled once it commits or fails. */
const impureCalls = new WeakMap<object, Promise<void>>();

/**
 * Runs `call` after the impure call `sim` started before it has committed or
 * failed, or at once when none is pending. A circuit that awaited another
 * circuit of `sim` would wait on itself; witnesses run synchronously, so none
 * can.
 */
function enqueue<T>(sim: object, call: () => Promise<T>): Promise<T> {
  const previous = impureCalls.get(sim);
  const result = previous ? previous.then(call) : call();
  const release = (): void => {
    if (impureCalls.get(sim) === settled) impureCalls.delete(sim);
  };
  const settled = result.then(release, release);
  impureCalls.set(sim, settled);
  return result;
}

/**
 * Abstract base class for simulating contract behavior.
 *
 * Provides common functionality for managing circuit contexts and creating proxies
 * for pure and impure circuit functions.
 */
export abstract class AbstractSimulator<P, L>
  implements IContractSimulator<P, L>
{
  /**
   * Single-use caller override (cleared when the next circuit call starts).
   * Set via `as(caller)` for one-time caller context switching.
   */
  public callerOverride: CoinPublicKey | null = null;

  /**
   * Whether the single-use caller is set, also to `null` (the default caller),
   * which takes precedence over the persistent caller. A non-null
   * `callerOverride` is set without it.
   */
  public hasCallerOverride = false;

  /**
   * Persistent caller override (until explicitly cleared).
   * Set via `setPersistentCaller(caller)` for ongoing caller context.
   */
  public persistentCallerOverride: CoinPublicKey | null = null;

  /** The deployed contract's address */
  abstract readonly contractAddress: string;

  /** The current circuit context */
  abstract circuitContext: CircuitContext<P>;

  /** Retrieves the current public ledger state */
  abstract getPublicState(): L;

  /**
   * Sets the caller context for the next circuit call only (auto-resets).
   *
   * @notice ownPublicKey() is a witness value and MUST NOT be used
   * as an authentication mechanism. Any contract using ownPublicKey()
   * directly for access control is insecure. This method exists to
   * support circuits that use ownPublicKey() as an input to other
   * computations (e.g., commitment derivation).
   *
   * @param caller - The coin public key to use as the caller for the next circuit execution
   * @returns This simulator instance for method chaining
   */
  public as(caller: CoinPublicKey): this {
    this.callerOverride = caller;
    return this;
  }

  /**
   * Sets a persistent caller that will be used for all subsequent circuit calls.
   *
   * @notice ownPublicKey() is a witness value and MUST NOT be used
   * as an authentication mechanism. Any contract using ownPublicKey()
   * directly for access control is insecure. This method exists to
   * support circuits that use ownPublicKey() as an input to other
   * computations (e.g., commitment derivation).
   *
   * @param caller - The public key to use as the caller for all future calls, or null to clear
   */
  public setPersistentCaller(caller: CoinPublicKey | null): void {
    this.persistentCallerOverride = caller;
  }

  /**
   * Clears persistent caller overrides.
   *
   * @notice ownPublicKey() is a witness value and MUST NOT be used
   * as an authentication mechanism. Any contract using ownPublicKey()
   * directly for access control is insecure. This method exists to
   * support circuits that use ownPublicKey() as an input to other
   * computations (e.g., commitment derivation).
   *
   * @returns This simulator instance for method chaining
   */
  public resetCaller(): this {
    this.callerOverride = null;
    this.hasCallerOverride = false;
    this.persistentCallerOverride = null;
    return this;
  }

  /**
   * Retrieves the current private state from the circuit context.
   *
   * @returns The current private state of type P
   */
  public getPrivateState(): P {
    // The runtime types this `P | undefined`; the simulator always seeds a
    // private state, so it is set after init.
    return this.circuitContext.callContext.currentPrivateState as P;
  }

  /**
   * Retrieves the current contract state data.
   *
   * @returns The current state value containing the ledger data
   */
  public getContractState(): StateValue {
    return this.circuitContext.callContext.currentQueryContext.state.state;
  }

  /**
   * Creates a proxy wrapper around pure circuits.
   * Pure circuits do not modify contract state, so only the result is returned.
   *
   * @param circuits - The pure circuit functions to wrap
   * @param context - Function that provides the current circuit context
   * @returns A contextless proxy that automatically injects context and extracts results
   */
  public createPureCircuitProxy<Circuits extends object>(
    circuits: Circuits,
    context: () => CircuitContext<P>,
  ): ContextlessCircuits<Circuits, P> {
    return new Proxy(circuits, {
      /**
       * Proxy getter that wraps circuit functions to handle context injection.
       *
       * @param target - The original circuits object
       * @param prop - The property being accessed
       * @param receiver - The proxy object
       * @returns The original property or a wrapped function
       */
      get: (target, prop, receiver) => {
        const original = Reflect.get(target, prop, receiver);
        if (typeof original !== 'function') return original;

        return async (...args: unknown[]) => {
          const fn = original as (
            ctx: CircuitContext<P>,
            ...args: unknown[]
          ) => { result: unknown } | Promise<{ result: unknown }>;
          const ctx = buildContext(this, takeCaller(this), context);
          // 0.18 circuits are async; `await` also tolerates the older sync shape.
          const { result } = await fn(ctx, ...args);
          return result;
        };
      },
    }) as ContextlessCircuits<Circuits, P>;
  }

  /**
   * Creates a proxy wrapper around impure circuits.
   * Impure circuits can modify contract state, so the circuit context is updated accordingly.
   * Calls run one at a time in the order they start; each takes its caller
   * when it starts and its context when the previous call has committed or
   * failed.
   *
   * @param circuits - The impure circuit functions to wrap
   * @param context - Function that provides the current circuit context
   * @param updateContext - Function to update the circuit context after execution
   * @returns A contextless proxy that handles context injection and state updates
   */
  public createImpureCircuitProxy<Circuits extends object>(
    circuits: Circuits,
    context: () => CircuitContext<P>,
    updateContext: (ctx: CircuitContext<P>) => void,
  ): ContextlessCircuits<Circuits, P> {
    return new Proxy(circuits, {
      /**
       * Proxy getter that wraps circuit functions to handle context injection and updates.
       *
       * @param target - The original circuits object
       * @param prop - The property being accessed
       * @param receiver - The proxy object
       * @returns The original property or a wrapped function
       */
      get: (target, prop, receiver) => {
        const original = Reflect.get(target, prop, receiver);
        if (typeof original !== 'function') return original;

        return (...args: unknown[]) => {
          const fn = original as (
            ctx: CircuitContext<P>,
            ...args: unknown[]
          ) =>
            | { result: unknown; context: CircuitContext<P> }
            | Promise<{ result: unknown; context: CircuitContext<P> }>;

          const caller = takeCaller(this);
          return enqueue(this, async () => {
            const ctx = buildContext(this, caller, context);
            // 0.18 circuits are async; `await` also tolerates the older sync shape.
            const { result, context: newCtx } = await fn(ctx, ...args);
            updateContext(newCtx);
            return result;
          });
        };
      },
    }) as ContextlessCircuits<Circuits, P>;
  }

  /**
   * Optional method to reset any cached circuit proxies.
   * Implementations can override this to clear cached proxy instances.
   */
  public resetCircuitProxies?(): void {}
}
