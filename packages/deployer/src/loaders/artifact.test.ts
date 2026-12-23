import { mkdirSync, mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { FileOrModuleRef } from '../config/schema.ts';
import { ArtifactNotFoundError, ConfigError } from '../errors.ts';

vi.mock('@midnightntwrk/compact-js', () => ({
  CompiledContract: {
    make: vi.fn((name: string, Ctor: unknown) => ({ name, Ctor })),
    withWitnesses: vi.fn((base: unknown, w: unknown) => ({
      ...(base as object),
      w,
    })),
    withVacantWitnesses: vi.fn((base: unknown) => ({
      ...(base as object),
      vacant: true,
    })),
    withCompiledFileAssets: vi.fn((c: unknown, dir: string) => ({
      ...(c as object),
      contractDir: dir,
    })),
  },
}));

const { Artifact } = await import('./artifact.ts');

function makeArtifactDir(
  root: string,
  name: string,
  opts: {
    contractEntry?: 'cjs' | 'js' | 'top-level-cjs' | 'top-level-js' | 'none';
    keys?: boolean;
    zkir?: boolean;
    manifest?: boolean;
    /** The manifest's `runtime-version`. */
    runtimeVersion?: string;
    /** The manifest's `onchain-runtime-version`. */
    onchainRuntimeVersion?: string;
    /** Written to `compiler/contract-manifest.json` as is, over the two versions. */
    manifestText?: string;
    circuits?: string[];
    contractExport?: 'named' | 'default' | 'none';
    /** Written to `compiler/contract-info.json` as is; omitted when absent. */
    contractInfo?: string;
  } = {},
): string {
  const {
    contractEntry = 'cjs',
    keys = true,
    zkir = true,
    manifest = true,
    runtimeVersion = '0.23.0',
    onchainRuntimeVersion = '4.0',
    manifestText = JSON.stringify({
      'runtime-version': runtimeVersion,
      'onchain-runtime-version': onchainRuntimeVersion,
    }),
    circuits = ['inc', 'dec'],
    contractExport = 'named',
    contractInfo,
  } = opts;

  const dir = join(root, name);
  mkdirSync(dir, { recursive: true });

  if (contractEntry !== 'none') {
    const isTopLevel = contractEntry.startsWith('top-level');
    const ext = contractEntry.endsWith('cjs') ? 'cjs' : 'js';
    const subDir = isTopLevel ? dir : join(dir, 'contract');
    mkdirSync(subDir, { recursive: true });

    let body = '';
    if (contractExport === 'named') {
      body = 'module.exports.Contract = function Counter() {};';
    } else if (contractExport === 'default') {
      body = 'module.exports.default = { Contract: function Counter() {} };';
    } else {
      body = 'module.exports.somethingElse = 1;';
    }
    writeFileSync(join(subDir, `index.${ext}`), body);
  }

  if (keys) mkdirSync(join(dir, 'keys'), { recursive: true });

  if (zkir) {
    mkdirSync(join(dir, 'zkir'), { recursive: true });
    for (const c of circuits) {
      writeFileSync(join(dir, 'zkir', `${c}.bzkir`), '');
    }
  }

  if (manifest) {
    mkdirSync(join(dir, 'compiler'), { recursive: true });
    writeFileSync(
      join(dir, 'compiler', 'contract-manifest.json'),
      manifestText,
    );
  }

  if (contractInfo !== undefined) {
    mkdirSync(join(dir, 'compiler'), { recursive: true });
    writeFileSync(join(dir, 'compiler', 'contract-info.json'), contractInfo);
  }

  return dir;
}

/** `compiler/contract-info.json` as compactc writes it, reduced to `circuits`. */
const infoWith = (...circuits: { name: string; proof: boolean }[]): string =>
  JSON.stringify({ circuits });

describe('Artifact.load — path resolution', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'artifact-test-'));
  });

  it('should resolve a relative artifact under rootDir directly', async () => {
    makeArtifactDir(root, 'Counter');
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'unused/',
      artifact: 'Counter',
      contractName: 'Counter',
    });
    expect(art.artifactPath).toBe(join(root, 'Counter'));
  });

  it('should fall back to artifactsDir when the direct path is missing', async () => {
    const artifactsRel = 'build/out';
    makeArtifactDir(join(root, artifactsRel), 'Counter');
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: artifactsRel,
      artifact: 'Counter',
      contractName: 'Counter',
    });
    expect(art.artifactPath).toBe(join(root, artifactsRel, 'Counter'));
  });

  it('should treat an absolute artifact path as-is', async () => {
    const abs = makeArtifactDir(root, 'AbsCounter');
    const art = await Artifact.load({
      rootDir: '/elsewhere',
      artifactsDir: 'unused/',
      artifact: abs,
      contractName: 'AbsCounter',
    });
    expect(art.artifactPath).toBe(abs);
  });
});

describe('Artifact.load — error paths', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'artifact-err-'));
  });

  it('should throw ArtifactNotFoundError when the directory is missing', async () => {
    await expect(
      Artifact.load({
        rootDir: root,
        artifactsDir: 'src/artifacts',
        artifact: 'NopeMissing',
        contractName: 'NopeMissing',
      }),
    ).rejects.toThrow(ArtifactNotFoundError);
  });

  it('should throw ArtifactNotFoundError when contract/index entry is missing', async () => {
    makeArtifactDir(root, 'NoEntry', { contractEntry: 'none' });
    await expect(
      Artifact.load({
        rootDir: root,
        artifactsDir: 'src/artifacts',
        artifact: 'NoEntry',
        contractName: 'NoEntry',
      }),
    ).rejects.toThrow(/no contract\/index/);
  });

  it('should throw ArtifactNotFoundError when keys/ is missing', async () => {
    makeArtifactDir(root, 'NoKeys', { keys: false });
    await expect(
      Artifact.load({
        rootDir: root,
        artifactsDir: 'src/artifacts',
        artifact: 'NoKeys',
        contractName: 'NoKeys',
      }),
    ).rejects.toThrow(/missing keys\/ or zkir\//);
  });

  it('should throw ArtifactNotFoundError when zkir/ is missing', async () => {
    makeArtifactDir(root, 'NoZkir', { zkir: false });
    await expect(
      Artifact.load({
        rootDir: root,
        artifactsDir: 'src/artifacts',
        artifact: 'NoZkir',
        contractName: 'NoZkir',
      }),
    ).rejects.toThrow(/missing keys\/ or zkir\//);
  });

  it('should throw ArtifactNotFoundError when compiler/contract-manifest.json is missing', async () => {
    makeArtifactDir(root, 'NoManifest', { manifest: false });
    const thrown = await Artifact.load({
      rootDir: root,
      artifactsDir: 'src/artifacts',
      artifact: 'NoManifest',
      contractName: 'NoManifest',
    }).catch((e: unknown) => e);

    expect(thrown).toBeInstanceOf(ArtifactNotFoundError);
    expect((thrown as Error).message).toContain(
      'missing compiler/contract-manifest.json',
    );
    expect((thrown as Error).message).toContain('compact compile +0.38.0');
  });

  it('should refuse an artifact built for another compact-runtime before importing it', async () => {
    makeArtifactDir(root, 'OldRuntime', {
      runtimeVersion: '0.21.0',
      contractExport: 'none',
    });
    const thrown = await Artifact.load({
      rootDir: root,
      artifactsDir: 'src/artifacts',
      artifact: 'OldRuntime',
      contractName: 'OldRuntime',
    }).catch((e: unknown) => e);

    expect(thrown).toBeInstanceOf(ConfigError);
    expect((thrown as Error).message).toBe(
      `Artifact at ${join(root, 'OldRuntime')} is built for another compact-runtime (Version mismatch: compiled code expects 0.21.0, runtime is 0.23.0). Recompile with \`compact compile +0.38.0\`.`,
    );
  });

  it('should refuse a ledger 10 artifact before importing it', async () => {
    makeArtifactDir(root, 'Ledger10', {
      onchainRuntimeVersion: '5.0',
      contractExport: 'none',
    });
    const thrown = await Artifact.load({
      rootDir: root,
      artifactsDir: 'src/artifacts',
      artifact: 'Ledger10',
      contractName: 'Ledger10',
    }).catch((e: unknown) => e);

    expect(thrown).toBeInstanceOf(ConfigError);
    expect((thrown as Error).message).toBe(
      `Artifact at ${join(root, 'Ledger10')} is built for another ledger (on-chain runtime 5.0, the deployer runs 4.0). Recompile with \`compact compile +0.38.0\`, without \`--feature-ledger-10\`.`,
    );
  });

  it('should throw ConfigError when index does not export a Contract class', async () => {
    makeArtifactDir(root, 'NoExport', { contractExport: 'none' });
    await expect(
      Artifact.load({
        rootDir: root,
        artifactsDir: 'src/artifacts',
        artifact: 'NoExport',
        contractName: 'NoExport',
      }),
    ).rejects.toThrow(ConfigError);
  });

  it('should throw ConfigError when witnesses ref is a file ref (functions only via module)', async () => {
    makeArtifactDir(root, 'WitnessFile');
    await expect(
      Artifact.load({
        rootDir: root,
        artifactsDir: 'src/artifacts',
        artifact: 'WitnessFile',
        contractName: 'WitnessFile',
        witnesses: { file: 'w.json' },
      }),
    ).rejects.toThrow(
      /witnesses.*module.*export.*JSON file refs are not supported/,
    );
  });

  it('should throw ConfigError when witnesses ref carries neither file nor module', async () => {
    makeArtifactDir(root, 'WitnessShapeless');
    await expect(
      Artifact.load({
        rootDir: root,
        artifactsDir: 'src/artifacts',
        artifact: 'WitnessShapeless',
        contractName: 'WitnessShapeless',
        // Programmatic callers bypass the TOML schema, so the shape is
        // re-checked here rather than trusted.
        witnesses: { export: 'witnesses' } as unknown as FileOrModuleRef,
      }),
    ).rejects.toThrow(/witnesses must be \{ module, export \}/);
  });

  it('should throw ConfigError when witnesses module export does not resolve to an object', async () => {
    makeArtifactDir(root, 'WitnessNonObject');
    writeFileSync(
      join(root, 'w.mjs'),
      'export const witnesses = "not-an-object";',
    );
    await expect(
      Artifact.load({
        rootDir: root,
        artifactsDir: 'src/artifacts',
        artifact: 'WitnessNonObject',
        contractName: 'WitnessNonObject',
        witnesses: { module: 'w.mjs', export: 'witnesses' },
      }),
    ).rejects.toThrow(/must resolve to an object/);
  });
});

describe('Artifact.load — broken manifest', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'artifact-manifest-'));
  });

  const load = (): Promise<unknown> =>
    Artifact.load({
      rootDir: root,
      artifactsDir: 'unused/',
      artifact: 'Broken',
      contractName: 'Broken',
    }).catch((e: unknown) => e);

  /** No proven circuit, so nothing reads the manifest after the load. */
  const loadWith = async (manifestText: string): Promise<unknown> => {
    makeArtifactDir(root, 'Broken', {
      keys: false,
      zkir: false,
      contractInfo: infoWith(),
      contractExport: 'none',
      manifestText,
    });
    return load();
  };

  const manifestPath = () =>
    join(root, 'Broken', 'compiler', 'contract-manifest.json');

  it('should refuse a manifest that is not JSON', async () => {
    const thrown = await loadWith('{');

    expect(thrown).toBeInstanceOf(ConfigError);
    expect((thrown as Error).cause).toBeInstanceOf(SyntaxError);
    expect((thrown as Error).message).toBe(
      `Cannot read ${manifestPath()} (${((thrown as Error).cause as Error).message}). Recompile with \`compact compile +0.38.0\`.`,
    );
  });

  it('should refuse a manifest it cannot read', async () => {
    mkdirSync(manifestPath(), { recursive: true });
    makeArtifactDir(root, 'Broken', {
      manifest: false,
      contractExport: 'none',
    });
    const thrown = await load();

    expect(thrown).toBeInstanceOf(ConfigError);
    expect((thrown as Error).message).toBe(
      `Cannot read ${manifestPath()} (EISDIR: illegal operation on a directory, read). Recompile with \`compact compile +0.38.0\`.`,
    );
  });

  it.each([
    ['is null', 'null', 'runtime-version'],
    ['is an array', '[]', 'runtime-version'],
    ['is a string', '"0.23.0"', 'runtime-version'],
    [
      'has no runtime-version',
      '{"onchain-runtime-version":"4.0"}',
      'runtime-version',
    ],
    [
      'has a runtime-version that is not a string',
      '{"runtime-version":23,"onchain-runtime-version":"4.0"}',
      'runtime-version',
    ],
    [
      'has no onchain-runtime-version',
      '{"runtime-version":"0.23.0"}',
      'onchain-runtime-version',
    ],
    [
      'has an onchain-runtime-version that is not a string',
      '{"runtime-version":"0.23.0","onchain-runtime-version":4}',
      'onchain-runtime-version',
    ],
  ])('should refuse a manifest that %s', async (_, manifestText, field) => {
    const thrown = await loadWith(manifestText);

    expect(thrown).toBeInstanceOf(ConfigError);
    expect((thrown as Error).message).toBe(
      `${manifestPath()} has no \`${field}\` string. Recompile with \`compact compile +0.38.0\`.`,
    );
  });

  // compactc 0.37.0 and older write no `onchain-runtime-version`.
  it('should name the runtime mismatch of an older manifest first', async () => {
    const thrown = await loadWith('{"runtime-version":"0.22.0"}');

    expect(thrown).toBeInstanceOf(ConfigError);
    expect((thrown as Error).message).toBe(
      `Artifact at ${join(root, 'Broken')} is built for another compact-runtime (Version mismatch: compiled code expects 0.22.0, runtime is 0.23.0). Recompile with \`compact compile +0.38.0\`.`,
    );
  });
});

describe('Artifact.load — witnesses module ref', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'artifact-wit-'));
  });

  it('should call a function-valued witnesses export and use its result', async () => {
    makeArtifactDir(root, 'WitnessFactory');
    writeFileSync(
      join(root, 'w.mjs'),
      'export const witnesses = () => ({ add: () => 1 });',
    );
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'src/artifacts',
      artifact: 'WitnessFactory',
      contractName: 'WitnessFactory',
      witnesses: { module: 'w.mjs', export: 'witnesses' },
    });
    // The factory's return value reaches the compiled contract; the
    // factory itself never does.
    expect(art.compiledContract).toMatchObject({
      w: { add: expect.any(Function) },
    });
  });

  it('should accept a { module, export } witnesses ref that resolves to an object', async () => {
    makeArtifactDir(root, 'WithWitnesses');
    writeFileSync(
      join(root, 'w.mjs'),
      'export const witnesses = { add: () => 1 };',
    );
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'src/artifacts',
      artifact: 'WithWitnesses',
      contractName: 'WithWitnesses',
      witnesses: { module: 'w.mjs', export: 'witnesses' },
    });
    expect(art.artifactPath).toBe(join(root, 'WithWitnesses'));
  });

  it('should use in-code witnesses without importing the witnesses ref', async () => {
    makeArtifactDir(root, 'InCodeWitnesses');
    const witnessImpls = { add: () => [undefined, 1] as [unknown, number] };
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'src/artifacts',
      artifact: 'InCodeWitnesses',
      contractName: 'InCodeWitnesses',
      witnesses: { module: 'missing.mjs', export: 'witnesses' },
      witnessImpls,
    });
    expect((art.compiledContract as unknown as { w: unknown }).w).toBe(
      witnessImpls,
    );
  });
});

describe('Artifact.load — entry-file fallbacks', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'artifact-entry-'));
  });

  it('should accept contract/index.js when contract/index.cjs is missing', async () => {
    makeArtifactDir(root, 'CounterJs', { contractEntry: 'js' });
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'unused/',
      artifact: 'CounterJs',
      contractName: 'CounterJs',
    });
    expect(art.artifactPath).toBe(join(root, 'CounterJs'));
  });

  it('should fall back to top-level index.cjs when contract/ has no entry', async () => {
    makeArtifactDir(root, 'TopLevel', { contractEntry: 'top-level-cjs' });
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'unused/',
      artifact: 'TopLevel',
      contractName: 'TopLevel',
    });
    expect(art.artifactPath).toBe(join(root, 'TopLevel'));
  });
});

describe('Artifact.load — circuit collection', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'artifact-circuits-'));
  });

  it('should collect and sort circuit names from .bzkir files', async () => {
    makeArtifactDir(root, 'C', { circuits: ['zeta', 'alpha', 'mu'] });
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'unused/',
      artifact: 'C',
      contractName: 'C',
    });
    expect(art.circuitNames).toEqual(['alpha', 'mu', 'zeta']);
  });

  it('should produce an empty circuit list when zkir/ has no .bzkir files', async () => {
    makeArtifactDir(root, 'Empty', { circuits: [] });
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'unused/',
      artifact: 'Empty',
      contractName: 'Empty',
    });
    expect(art.circuitNames).toEqual([]);
  });
});

describe('Artifact.load — contracts without proven circuits', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'artifact-unproven-'));
  });

  const load = (name: string) =>
    Artifact.load({
      rootDir: root,
      artifactsDir: 'unused/',
      artifact: name,
      contractName: name,
    });

  it('should load a contract with no circuits, which has no keys/ or zkir/', async () => {
    makeArtifactDir(root, 'NoCircuits', {
      keys: false,
      zkir: false,
      contractInfo: infoWith(),
    });

    expect((await load('NoCircuits')).circuitNames).toStrictEqual([]);
  });

  it('should load a contract whose circuits are all pure, which has no keys/ or zkir/', async () => {
    makeArtifactDir(root, 'PureOnly', {
      keys: false,
      zkir: false,
      contractInfo: infoWith({ name: 'double', proof: false }),
    });

    expect((await load('PureOnly')).circuitNames).toStrictEqual([]);
  });

  it('should still reject a missing keys/ when a circuit is proven', async () => {
    makeArtifactDir(root, 'ProvenNoKeys', {
      keys: false,
      contractInfo: infoWith(
        { name: 'double', proof: false },
        { name: 'inc', proof: true },
      ),
    });

    await expect(load('ProvenNoKeys')).rejects.toThrow(
      /missing keys\/ or zkir\//,
    );
  });

  it.each([
    ['is not JSON', 'not json'],
    ['is null', 'null'],
    ['has no circuits list', '{}'],
    ['lists a circuit without a proof flag', '{"circuits":[{"name":"inc"}]}'],
    ['lists a null circuit', '{"circuits":[null]}'],
  ])(
    'should still reject a missing keys/ when contract-info.json %s',
    async (_, info) => {
      makeArtifactDir(root, 'BadInfo', {
        keys: false,
        zkir: false,
        contractInfo: info,
      });

      await expect(load('BadInfo')).rejects.toThrow(/missing keys\/ or zkir\//);
    },
  );

  it('should still reject a missing keys/ when contract-info.json is absent', async () => {
    makeArtifactDir(root, 'NoInfo', { keys: false, zkir: false });

    await expect(load('NoInfo')).rejects.toThrow(/missing keys\/ or zkir\//);
  });

  it('should still require the manifest', async () => {
    makeArtifactDir(root, 'NoCircuitsNoManifest', {
      keys: false,
      zkir: false,
      manifest: false,
      contractInfo: infoWith(),
    });

    await expect(load('NoCircuitsNoManifest')).rejects.toThrow(
      /missing compiler\/contract-manifest\.json/,
    );
  });
});

describe('Artifact.load — default export Contract', () => {
  let root: string;
  beforeEach(() => {
    root = mkdtempSync(join(tmpdir(), 'artifact-default-'));
  });

  it('should pick Contract from module.default when not on the top namespace', async () => {
    makeArtifactDir(root, 'Default', { contractExport: 'default' });
    const art = await Artifact.load({
      rootDir: root,
      artifactsDir: 'unused/',
      artifact: 'Default',
      contractName: 'Default',
    });
    expect(art.artifactPath).toBe(join(root, 'Default'));
  });
});

describe('Artifact.verifierKeys', () => {
  function zkConfigProvider(keys: Record<string, number[]>) {
    return {
      getVerifierKeys: vi.fn(async (ids: string[]) =>
        ids
          .filter((id) => keys[id] !== undefined)
          .map((id) => [id, new Uint8Array(keys[id] as number[])] as const),
      ),
    } as never;
  }

  async function loaded(root: string) {
    makeArtifactDir(root, 'Counter', { circuits: ['dec', 'inc'] });
    return Artifact.load({
      rootDir: root,
      artifactsDir: '.',
      artifact: 'Counter',
      contractName: 'Counter',
    });
  }

  it('should return the bytes the zk-config provider serves, keyed by circuit', async () => {
    const root = mkdtempSync(join(tmpdir(), 'artifact-keys-'));
    const artifact = await loaded(root);

    const keys = await artifact.verifierKeys(
      zkConfigProvider({ inc: [1, 2], dec: [3, 4] }),
    );

    expect([...keys.keys()].sort()).toStrictEqual(['dec', 'inc']);
    expect(keys.get('inc')).toStrictEqual(new Uint8Array([1, 2]));
  });

  it('should reject a bundle with no key for a declared circuit', async () => {
    const root = mkdtempSync(join(tmpdir(), 'artifact-keys-'));
    const artifact = await loaded(root);

    await expect(
      artifact.verifierKeys(zkConfigProvider({ inc: [1, 2] })),
    ).rejects.toThrow(/no verifier key for: dec/);
  });
});
