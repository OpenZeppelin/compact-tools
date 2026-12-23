import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { CompiledContract, type Contract } from '@midnightntwrk/compact-js';
import { checkRuntimeVersion } from '@midnightntwrk/compact-runtime-v1';
import type { ZKConfigProvider } from '@midnightntwrk/midnight-js-types';
import type { Types } from 'effect';
import {
  type FileOrModuleRef,
  isFileRef,
  isModuleRef,
} from '../config/schema.ts';
import { ArtifactNotFoundError, ConfigError } from '../errors.ts';
import { findArtifactEntry, resolveUnderRoot } from './artifact-path.ts';
import { LoaderContext } from './context.ts';

/**
 * A compactc artifact bundle on disk:
 *   <artifact>/contract/index.{cjs,js}   — Contract class
 *   <artifact>/keys/<circuit>.{prover,verifier}
 *   <artifact>/zkir/<circuit>.bzkir
 *   <artifact>/compiler/contract-manifest.json — digests midnight-js checks keys and zkir against
 *   <artifact>/compiler/contract-info.json — the circuits, each marked `proof` when it is proven
 * A contract with no proven circuit has no keys/ or zkir/.
 * Witnesses live outside the bundle, referenced via `[contracts.X].witnesses`.
 */

/** midnight-js checks every key and zkir file against it. */
const MANIFEST_PATH = 'compiler/contract-manifest.json';

const CONTRACT_INFO_PATH = 'compiler/contract-info.json';

/** The compiler that emits code for the pinned compact-runtime. */
const COMPILE_COMMAND = 'compact compile +0.38.0';

/** The on-chain runtime of ledger 9. The pinned packages export no such value. */
const ONCHAIN_RUNTIME_VERSION = '4.0';

type AnyContract = Contract.Any;
type AnyWitnesses = Contract.Witnesses<AnyContract>;
/**
 * `unknown` private state would not satisfy either SDK entry point that takes
 * this value, and the artifact's real private-state type is only known to the
 * dApp. `any` is the one place that gap is bridged, so no consumer casts.
 */
type AnyCompiledContract = CompiledContract.CompiledContract<AnyContract, any>;

export interface LoadArtifactOptions {
  rootDir: string;
  artifactsDir: string;
  artifact: string;
  contractName: string;
  witnesses?: FileOrModuleRef;
  /** In-code witnesses. They win, and {@link witnesses} is then never imported. */
  witnessImpls?: object;
}

/** Verifier key bytes per circuit, as read from `keys/<circuit>.verifier`. */
export type ArtifactKeys = ReadonlyMap<string, Uint8Array>;

export class Artifact {
  readonly compiledContract: AnyCompiledContract;
  readonly artifactPath: string;
  readonly zkConfigPath: string;
  readonly circuitNames: readonly string[];

  private constructor(input: {
    compiledContract: AnyCompiledContract;
    artifactPath: string;
    zkConfigPath: string;
    circuitNames: readonly string[];
  }) {
    this.compiledContract = input.compiledContract;
    this.artifactPath = input.artifactPath;
    this.zkConfigPath = input.zkConfigPath;
    this.circuitNames = input.circuitNames;
  }

  /**
   * Verifier key bytes for every circuit this artifact declares.
   *
   * Read before fragment 0, so a bundle missing a key fails before any
   * transaction rather than mid-way through the inserts.
   */
  async verifierKeys(
    zkConfigProvider: ZKConfigProvider<string>,
  ): Promise<ArtifactKeys> {
    const pairs = await zkConfigProvider.getVerifierKeys([
      ...this.circuitNames,
    ]);
    const keys = new Map(pairs);
    const missing = this.circuitNames.filter((name) => !keys.has(name));
    if (missing.length > 0) {
      throw new ConfigError(
        `Artifact at ${this.artifactPath} has no verifier key for: ${missing.join(', ')}.`,
      );
    }
    return keys;
  }

  /** Resolve, validate, and import the bundle. Throws {@link ArtifactNotFoundError} on missing dir/entry/keys/zkir/manifest, {@link ConfigError} on a manifest that does not name the pinned compact-runtime and ledger. */
  static async load(opts: LoadArtifactOptions): Promise<Artifact> {
    const { rootDir, artifactsDir, artifact, contractName, witnesses } = opts;
    const ctx = new LoaderContext(rootDir);
    const artifactPath = resolveUnderRoot(rootDir, artifact, artifactsDir);

    if (!existsSync(artifactPath)) {
      throw new ArtifactNotFoundError(artifactPath);
    }

    const entry = findArtifactEntry(artifactPath);
    if (!entry) {
      throw new ArtifactNotFoundError(
        `${artifactPath} (no contract/index.{cjs,js} or index.{cjs,js} found)`,
      );
    }
    // Bind compiled assets to the directory the entry actually lives in:
    // `findArtifactEntry` may resolve a top-level `index.{cjs,js}` rather than the
    // `contract/` subdir, in which case the hardcoded path would be wrong.
    const contractDir = dirname(entry);

    const keysDir = resolve(artifactPath, 'keys');
    const zkirDir = resolve(artifactPath, 'zkir');
    const hasProofAssets = existsSync(keysDir) && existsSync(zkirDir);
    if (!hasProofAssets && !hasNoProvenCircuit(artifactPath)) {
      throw new ArtifactNotFoundError(
        `${artifactPath} (missing keys/ or zkir/ subdirectory)`,
      );
    }
    // midnight-js refuses every key read without the manifest, with a message
    // that names provider options this package does not expose. Catch it here
    // as the one thing it is: an artifact an older compiler produced.
    if (!existsSync(resolve(artifactPath, MANIFEST_PATH))) {
      throw new ArtifactNotFoundError(
        `${artifactPath} (missing ${MANIFEST_PATH}; compile with \`${COMPILE_COMMAND}\`, which writes it)`,
      );
    }
    checkArtifactRuntime(artifactPath);

    const circuitNames = hasProofAssets ? collectCircuitNames(zkirDir) : [];
    const Ctor = await importContractCtor(ctx, entry);
    const witnessImpls =
      opts.witnessImpls ??
      (witnesses ? await importWitnesses(ctx, witnesses) : undefined);

    const compiledContract = buildCompiledContract({
      contractName,
      Ctor,
      witnessImpls,
      contractDir,
    });

    return new Artifact({
      compiledContract,
      artifactPath,
      zkConfigPath: artifactPath,
      circuitNames,
    });
  }
}

async function importContractCtor(
  ctx: LoaderContext,
  entry: string,
): Promise<Types.Ctor<AnyContract>> {
  const { mod, path } = await ctx.importModule(entry, 'artifact');
  const m = mod as ArtifactModule;
  const Ctor = m.Contract ?? m.default?.Contract;
  if (!Ctor) {
    throw new ConfigError(
      `Artifact at ${path} does not export a \`Contract\` class (got keys: ${Object.keys(m).join(', ')})`,
    );
  }
  return Ctor;
}

async function importWitnesses(
  ctx: LoaderContext,
  ref: FileOrModuleRef,
): Promise<object> {
  if (isFileRef(ref)) {
    throw new ConfigError(
      'witnesses must be a { module, export } reference; JSON file refs are not supported (witnesses are functions)',
    );
  }
  if (!isModuleRef(ref)) {
    throw new ConfigError('witnesses must be { module, export }');
  }
  const { mod, path } = await ctx.importModule(ref.module, 'witnesses');
  const exported = mod[ref.export];
  const resolved =
    typeof exported === 'function'
      ? await (exported as () => unknown)()
      : exported;
  if (typeof resolved !== 'object' || resolved === null) {
    throw new ConfigError(
      `witnesses: module ${path} export "${ref.export}" must resolve to an object`,
    );
  }
  return resolved;
}

function buildCompiledContract(input: {
  contractName: string;
  Ctor: Types.Ctor<AnyContract>;
  witnessImpls: object | undefined;
  contractDir: string;
}): AnyCompiledContract {
  const base = CompiledContract.make(input.contractName, input.Ctor);
  // Only the caller knows the artifact's witness types, and an interface-typed
  // set has no index signature to satisfy the SDK's `Witnesses`.
  const withWit = input.witnessImpls
    ? CompiledContract.withWitnesses(base, input.witnessImpls as AnyWitnesses)
    : CompiledContract.withVacantWitnesses(base);
  return CompiledContract.withCompiledFileAssets(withWit, input.contractDir);
}

interface ArtifactModule {
  Contract?: Types.Ctor<AnyContract>;
  default?: { Contract?: Types.Ctor<AnyContract> };
}

/**
 * Refuse an artifact whose manifest does not name the pinned compact-runtime and
 * ledger. The generated code checks the runtime too, but against the package it
 * imports, which an older compiler names differently and the project may still
 * have installed.
 */
function checkArtifactRuntime(artifactPath: string): void {
  const manifestPath = resolve(artifactPath, MANIFEST_PATH);
  let manifest: Record<string, unknown> | null;
  try {
    manifest = JSON.parse(readFileSync(manifestPath, 'utf8'));
  } catch (e) {
    throw new ConfigError(
      `Cannot read ${manifestPath} (${(e as Error).message}). Recompile with \`${COMPILE_COMMAND}\`.`,
      { cause: e },
    );
  }
  const versionIn = (field: string): string => {
    const version = manifest?.[field];
    if (typeof version !== 'string') {
      throw new ConfigError(
        `${manifestPath} has no \`${field}\` string. Recompile with \`${COMPILE_COMMAND}\`.`,
      );
    }
    return version;
  };

  const runtime = versionIn('runtime-version');
  try {
    checkRuntimeVersion(runtime);
  } catch (e) {
    throw new ConfigError(
      `Artifact at ${artifactPath} is built for another compact-runtime (${(e as Error).message}). Recompile with \`${COMPILE_COMMAND}\`.`,
      { cause: e },
    );
  }
  // Both ledger modes of one compiler write the same `runtime-version`. An older
  // compiler writes no on-chain version, so the runtime mismatch has to come first.
  const onchain = versionIn('onchain-runtime-version');
  if (onchain.split('.', 2).join('.') !== ONCHAIN_RUNTIME_VERSION) {
    throw new ConfigError(
      `Artifact at ${artifactPath} is built for another ledger (on-chain runtime ${onchain}, the deployer runs ${ONCHAIN_RUNTIME_VERSION}). Recompile with \`${COMPILE_COMMAND}\`, without \`--feature-ledger-10\`.`,
    );
  }
}

/**
 * Whether `compiler/contract-info.json` lists no circuit marked `proof`. An
 * unreadable file counts as a proven circuit, so a broken artifact still fails.
 */
function hasNoProvenCircuit(artifactPath: string): boolean {
  let info: unknown;
  try {
    info = JSON.parse(
      readFileSync(resolve(artifactPath, CONTRACT_INFO_PATH), 'utf8'),
    );
  } catch {
    return false;
  }
  const circuits = (info as { circuits?: unknown } | null)?.circuits;
  return (
    Array.isArray(circuits) &&
    circuits.every((c) => (c as { proof?: unknown } | null)?.proof === false)
  );
}

function collectCircuitNames(zkirDir: string): string[] {
  return readdirSync(zkirDir)
    .filter((f) => f.endsWith('.bzkir'))
    .map((f) => f.slice(0, -'.bzkir'.length))
    .sort();
}
