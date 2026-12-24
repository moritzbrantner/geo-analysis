import { useEffect, useMemo, useState } from "react";

interface Surface {
  library: string;
  version: string;
  operations: Array<{ id: string; name: string; description?: string }>;
}

/** The part of a `@moenarch/*-wasm` package the workbench uses. geo-viz-wasm answers synchronously. */
interface SurfaceModule {
  packageSurface(): Surface | Promise<Surface>;
  runOperation(request: { operation: string; input: unknown }): unknown;
}

export interface SurfaceWorkbenchProps {
  title: string;
  /** Crate name shown until the WASM package reports its own. */
  library: string;
  wasm: SurfaceModule;
  /** Example input per operation id, in display order. */
  operations: Record<string, unknown>;
  /** Defaults to the first operation. */
  initialOperation?: string;
}

function formatJson(value: unknown) {
  return JSON.stringify(value, null, 2);
}

function errorMessage(cause: unknown) {
  return cause instanceof Error ? cause.message : String(cause);
}

export function SurfaceWorkbench({ title, library, wasm, operations, initialOperation }: SurfaceWorkbenchProps) {
  const operationOrder = Object.keys(operations);
  const [operation, setOperation] = useState(initialOperation ?? operationOrder[0]);
  const [input, setInput] = useState(formatJson(operations[operation]));
  const [result, setResult] = useState("");
  const [error, setError] = useState("");
  const [surface, setSurface] = useState<Surface | null>(null);

  useEffect(() => {
    Promise.resolve(wasm.packageSurface())
      .then(setSurface)
      .catch((cause: unknown) => setError(errorMessage(cause)));
  }, [wasm]);

  const operationDetails = useMemo(() => {
    return surface?.operations.find((candidate) => candidate.id === operation);
  }, [operation, surface]);

  async function runSelectedOperation() {
    setError("");
    try {
      const response = await wasm.runOperation({
        operation,
        input: JSON.parse(input),
      });
      setResult(formatJson(response));
    } catch (cause) {
      setResult("");
      setError(errorMessage(cause));
    }
  }

  function selectOperation(nextOperation: string) {
    setOperation(nextOperation);
    setInput(formatJson(operations[nextOperation]));
    setResult("");
    setError("");
  }

  return (
    <main className="min-h-screen bg-slate-50 text-slate-950">
      <div className="mx-auto grid max-w-6xl gap-6 px-4 py-6 md:grid-cols-[18rem_1fr]">
        <aside className="space-y-4 border-b border-slate-200 pb-4 md:border-b-0 md:border-r md:pr-6">
          <div>
            <h1 className="text-2xl font-semibold">{title}</h1>
            <p className="mt-1 text-sm text-slate-600">{surface?.library ?? library}</p>
          </div>
          <div className="grid gap-2">
            {operationOrder.map((id) => (
              <button
                key={id}
                className={id === operation ? "mode-button mode-button-active" : "mode-button"}
                type="button"
                onClick={() => selectOperation(id)}
              >
                {id}
              </button>
            ))}
          </div>
          <dl className="detail-list">
            <div>
              <dt>Version</dt>
              <dd>{surface?.version ?? "loading"}</dd>
            </div>
            <div>
              <dt>Operations</dt>
              <dd>{surface?.operations.length ?? 0}</dd>
            </div>
          </dl>
        </aside>

        <section className="grid gap-5">
          <div>
            <h2 className="section-title">{operationDetails?.name ?? operation}</h2>
            <p className="section-copy">{operationDetails?.description ?? "Run a package-surface operation."}</p>
          </div>

          <label className="grid gap-2">
            <span className="text-sm font-medium text-slate-700">Input</span>
            <textarea
              className="code-input"
              spellCheck={false}
              value={input}
              onChange={(event) => setInput(event.target.value)}
            />
          </label>

          <div>
            <button className="button-primary" type="button" onClick={runSelectedOperation}>
              Run
            </button>
          </div>

          {error ? <pre className="error-text">{error}</pre> : null}
          {result ? <pre className="result-block">{result}</pre> : null}
        </section>
      </div>
    </main>
  );
}
