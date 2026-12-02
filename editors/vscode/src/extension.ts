// The Glass extension: a thin LSP client for `glass lsp` (PROMPT.md §5.2).
//
// All language intelligence (diagnostics, completion, hover, signature help,
// inlay hints, navigation, rename, formatting, code actions, code lenses and
// semantic tokens) comes from the server. This file starts the server, passes
// settings to it, filters inlay hints and code lenses by the user's settings,
// and implements the commands that run tests in a terminal task.

import * as os from "os";
import * as path from "path";
import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  RevealOutputChannelOn,
  ServerOptions,
  TransportKind,
} from "vscode-languageclient/node";

const SECTION = "glass";

let client: LanguageClient | undefined;
let watcher: vscode.FileSystemWatcher | undefined;
let outputChannel: vscode.LogOutputChannel | undefined;

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  outputChannel = vscode.window.createOutputChannel("Glass Language Server", { log: true });
  context.subscriptions.push(outputChannel);

  context.subscriptions.push(
    vscode.commands.registerCommand("glass.restartServer", async () => {
      await stopClient();
      await startClient();
    }),
    vscode.commands.registerCommand("glass.showOutput", () => outputChannel?.show(true)),
    vscode.commands.registerCommand("glass.runTest", runTest),
    vscode.commands.registerCommand("glass.runFileTests", runFileTests),
    vscode.workspace.onDidChangeConfiguration(async (event) => {
      if (
        event.affectsConfiguration("glass.serverPath") ||
        event.affectsConfiguration("glass.path") ||
        event.affectsConfiguration("glass.serverArgs")
      ) {
        await stopClient();
        await startClient();
      }
    }),
  );

  await startClient();
}

export async function deactivate(): Promise<void> {
  await stopClient();
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

function config(): vscode.WorkspaceConfiguration {
  return vscode.workspace.getConfiguration(SECTION);
}

/** The `glass` executable: `glass.serverPath`, else the deprecated `glass.path`. */
function glassExecutable(): string {
  const cfg = config();
  const inspected = cfg.inspect<string>("serverPath");
  const explicit =
    inspected?.workspaceFolderValue ?? inspected?.workspaceValue ?? inspected?.globalValue;
  const legacy = cfg.get<string>("path");
  let command = (explicit ?? (legacy || undefined) ?? cfg.get<string>("serverPath") ?? "glass").trim();
  if (command === "") {
    command = "glass";
  }
  if (command === "~" || command.startsWith("~/")) {
    command = path.join(os.homedir(), command.slice(1));
  }
  const folder = vscode.workspace.workspaceFolders?.[0];
  if (folder && !path.isAbsolute(command) && command.includes("/")) {
    command = path.join(folder.uri.fsPath, command);
  }
  return command;
}

/** Settings sent to the server at startup and on every change. */
function serverSettings(): Record<string, unknown> {
  const cfg = config();
  return {
    inlayHints: {
      types: cfg.get<boolean>("inlayHints.types", true),
      lambdaParameterTypes: cfg.get<boolean>("inlayHints.lambdaParameterTypes", true),
    },
    codeLens: {
      runTest: cfg.get<boolean>("codeLens.runTest", true),
    },
  };
}

// ---------------------------------------------------------------------------
// The language client
// ---------------------------------------------------------------------------

async function startClient(): Promise<void> {
  const command = glassExecutable();
  const args = ["lsp", ...config().get<string[]>("serverArgs", [])];
  const cwd = vscode.workspace.workspaceFolders?.[0]?.uri.fsPath;

  const serverOptions: ServerOptions = {
    run: { command, args, transport: TransportKind.stdio, options: { cwd } },
    debug: { command, args, transport: TransportKind.stdio, options: { cwd } },
  };

  watcher?.dispose();
  watcher = vscode.workspace.createFileSystemWatcher("**/{*.gls,glass.toml,glass.lock}");

  const clientOptions: LanguageClientOptions = {
    documentSelector: [
      { scheme: "file", language: "glass" },
      { scheme: "untitled", language: "glass" },
    ],
    synchronize: {
      configurationSection: SECTION,
      fileEvents: watcher,
    },
    initializationOptions: serverSettings(),
    outputChannel,
    revealOutputChannelOn: RevealOutputChannelOn.Never,
    middleware: {
      // The settings are also sent to the server; filtering here makes them
      // work even with a server that ignores them.
      provideInlayHints: async (document, range, token, next) => {
        const cfg = config();
        const bindings = cfg.get<boolean>("inlayHints.types", true);
        const lambdas = cfg.get<boolean>("inlayHints.lambdaParameterTypes", true);
        if (!bindings && !lambdas) {
          return [];
        }
        const hints = (await next(document, range, token)) ?? [];
        if (bindings && lambdas) {
          return hints;
        }
        return hints.filter((hint) => {
          if (hint.kind !== undefined && hint.kind !== vscode.InlayHintKind.Type) {
            return true;
          }
          return isLambdaParameterHint(document, hint.position) ? lambdas : bindings;
        });
      },
      provideCodeLenses: async (document, token, next) => {
        if (!config().get<boolean>("codeLens.runTest", true)) {
          return [];
        }
        return (await next(document, token)) ?? [];
      },
    },
  };

  client = new LanguageClient("glass", "Glass Language Server", serverOptions, clientOptions);
  try {
    await client.start();
  } catch (error) {
    client = undefined;
    // Don't await: the notification resolves only when the user dismisses it,
    // and activation (and highlighting) mustn't wait for that.
    void reportStartFailure(command, error);
  }
}

async function stopClient(): Promise<void> {
  const running = client;
  client = undefined;
  watcher?.dispose();
  watcher = undefined;
  if (running) {
    try {
      await running.stop();
    } catch {
      // The server may already have exited; nothing to clean up.
    }
  }
}

async function reportStartFailure(command: string, error: unknown): Promise<void> {
  const detail = error instanceof Error ? error.message : String(error);
  outputChannel?.error(`Could not start \`${command} lsp\`: ${detail}`);
  const notFound = /ENOENT|not found/i.test(detail);
  const message = notFound
    ? `Glass: couldn't find \`${command}\`. Install the glass toolchain or set "glass.serverPath". ` +
      "Syntax highlighting works without it."
    : `Glass: the language server failed to start (${detail}).`;
  const choice = await vscode.window.showWarningMessage(message, "Open Settings", "Show Output");
  if (choice === "Open Settings") {
    await vscode.commands.executeCommand("workbench.action.openSettings", "glass.serverPath");
  } else if (choice === "Show Output") {
    outputChannel?.show(true);
  }
}

/** A type hint inside an unclosed `fn(` on its line belongs to a lambda parameter. */
function isLambdaParameterHint(document: vscode.TextDocument, position: vscode.Position): boolean {
  const before = document.lineAt(position.line).text.slice(0, position.character);
  return /\bfn\s*\([^()]*$/.test(before);
}

// ---------------------------------------------------------------------------
// Running tests
// ---------------------------------------------------------------------------

/** The description of the `test "..."` block containing `line`, if any. */
function testNameAt(document: vscode.TextDocument, line: number): string | undefined {
  const header = /^\s*test\s+"((?:[^"\\]|\\.)*)"/;
  for (let i = line; i >= 0; i--) {
    const text = document.lineAt(i).text;
    const match = header.exec(text);
    if (match) {
      return match[1].replace(/\\(.)/g, "$1");
    }
    // Stop at the start of another top-level item.
    if (i < line && /^(pub\s+)?(fn|struct|enum|impl|const|use)\b/.test(text)) {
      return undefined;
    }
  }
  return undefined;
}

/**
 * `glass.runTest`. Called with no arguments from the command palette (the test
 * at the cursor), or by a server code lens with `(uri, name)` or
 * `{ uri, name }`.
 */
async function runTest(arg?: unknown, maybeName?: unknown): Promise<void> {
  let uri: vscode.Uri | undefined;
  let name: string | undefined;
  if (typeof arg === "string") {
    uri = vscode.Uri.parse(arg);
    name = typeof maybeName === "string" ? maybeName : undefined;
  } else if (arg instanceof vscode.Uri) {
    uri = arg;
    name = typeof maybeName === "string" ? maybeName : undefined;
  } else if (arg && typeof arg === "object") {
    const obj = arg as { uri?: string; file?: string; name?: string };
    const where = obj.uri ?? obj.file;
    uri = where ? (where.includes("://") ? vscode.Uri.parse(where) : vscode.Uri.file(where)) : undefined;
    name = obj.name;
  }

  const editor = vscode.window.activeTextEditor;
  if (!uri && editor?.document.languageId === "glass") {
    uri = editor.document.uri;
    name = testNameAt(editor.document, editor.selection.active.line);
    if (name === undefined) {
      void vscode.window.showInformationMessage("Glass: the cursor isn't inside a `test` block.");
      return;
    }
  }
  if (!uri) {
    return;
  }
  await runGlassTask("test", name === undefined ? [uri.fsPath] : [uri.fsPath, "--filter", name], uri);
}

async function runFileTests(): Promise<void> {
  const document = vscode.window.activeTextEditor?.document;
  if (document?.languageId === "glass") {
    await runGlassTask("test", [document.uri.fsPath], document.uri);
  }
}

async function runGlassTask(subcommand: string, args: string[], uri: vscode.Uri): Promise<void> {
  const folder = vscode.workspace.getWorkspaceFolder(uri);
  const definition = { type: "glass", command: subcommand, args };
  // ProcessExecution passes each argument as-is, so test names need no quoting.
  const execution = new vscode.ProcessExecution(glassExecutable(), [subcommand, ...args], {
    cwd: folder?.uri.fsPath ?? path.dirname(uri.fsPath),
  });
  const label = args.includes("--filter") ? `test "${args[args.length - 1]}"` : `test ${path.basename(uri.fsPath)}`;
  const task = new vscode.Task(
    definition,
    folder ?? vscode.TaskScope.Workspace,
    label,
    "glass",
    execution,
  );
  task.presentationOptions = { reveal: vscode.TaskRevealKind.Always, clear: true };
  await vscode.tasks.executeTask(task);
}
