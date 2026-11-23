import { trackSshProcess } from "../bridge/ssh-metrics";
import { runSshCommand } from "../bridge/ssh-sessions";

export async function runProcess(
  argv: string[],
  input?: string,
  options: { timeoutMs?: number } = {},
): Promise<{ stdout: string; stderr: string }> {
  const { code, stdout, stderr } =
    options.timeoutMs !== undefined && input === undefined
      ? await runProcessWithCodeTimeout(argv, options.timeoutMs)
      : await runProcessWithCode(argv, input);
  if (code !== 0) {
    throw new Error(
      `${argv[0]} exited ${code}: ${stderr.trim() || stdout.trim()}`,
    );
  }
  return { stdout, stderr };
}

export async function runProcessWithCode(
  argv: string[],
  input?: string,
): Promise<{ code: number; stdout: string; stderr: string }> {
  return runSshCommand(
    argv,
    (argv) => spawnWithCode(argv, input),
    {},
    input === undefined ? {} : { input },
  );
}

async function spawnWithCode(
  argv: string[],
  input?: string,
): Promise<{ code: number; stdout: string; stderr: string }> {
  const proc = Bun.spawn(argv, {
    stdin: input === undefined ? "ignore" : Buffer.from(input),
    stdout: "pipe",
    stderr: "pipe",
  });
  const stderrText = new Response(proc.stderr).text();
  trackSshProcess(argv, proc.exited, stderrText);
  const [code, stdout, stderr] = await Promise.all([
    proc.exited,
    new Response(proc.stdout).text(),
    stderrText,
  ]);
  return { code, stdout, stderr };
}

type ProcessTimeoutOptions = {
  cwd?: string;
  env?: NodeJS.ProcessEnv;
  timeoutSignal?: NodeJS.Signals;
};

export async function runProcessWithCodeTimeout(
  argv: string[],
  timeoutMs: number,
  options: ProcessTimeoutOptions = {},
): Promise<{ code: number; stdout: string; stderr: string }> {
  return runSshCommand(
    argv,
    (argv, remainingMs) =>
      spawnWithCodeTimeout(argv, remainingMs ?? timeoutMs, options),
    { timeoutMs },
  );
}

async function spawnWithCodeTimeout(
  argv: string[],
  timeoutMs: number,
  { timeoutSignal, ...options }: ProcessTimeoutOptions,
): Promise<{ code: number; stdout: string; stderr: string }> {
  const proc = Bun.spawn(argv, {
    ...options,
    stdin: "ignore",
    stdout: "pipe",
    stderr: "pipe",
  });
  const stderrText = new Response(proc.stderr).text();
  trackSshProcess(argv, proc.exited, stderrText);
  let timer: ReturnType<typeof setTimeout> | null = null;
  const output = Promise.all([
    proc.exited,
    new Response(proc.stdout).text(),
    stderrText,
  ]).then(([code, stdout, stderr]) => {
    if (timer) clearTimeout(timer);
    return { code, stdout, stderr };
  });
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(() => {
      try {
        proc.kill(timeoutSignal);
      } catch {}
      reject(new Error(`${argv[0]} timed out after ${timeoutMs}ms`));
    }, timeoutMs);
  });
  return Promise.race([output, timeout]);
}

export function shQuote(s: string): string {
  return `'${s.replace(/'/g, `'\\''`)}'`;
}
