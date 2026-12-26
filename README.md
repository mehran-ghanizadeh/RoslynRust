# RoslynRust

**A fast, native C# scripting IDE inspired by [LINQPad](https://www.linqpad.net/)** — a desktop scratchpad for writing and running C# scripts (`.csx`) with zero ceremony, rich `.Dump()` output, LINQ queries, NuGet packages and an integrated debugger.

RoslynRust combines a **Rust + [GPUI](https://www.gpui.rs/) 0.3** desktop frontend (Windows and Linux) and a **native .NET 10 for Android** mobile app on top of a shared **.NET 10 / Roslyn** scripting core (`RoslynRust.Core`). The desktop releases ship as **single, self-contained executables** (no .NET install required): **`RoslynRust.exe`** (Windows x64), **`RoslynRust-win-x86.exe`** (Windows x86 / 32-bit) and **`RoslynRust-linux-x64`** (Linux x64, e.g. Ubuntu 22.04+). The Android release ships as **`RoslynRust.apk`** (Android 6.0+, 64-bit `arm64-v8a` / `x86_64`) and **`RoslynRust-android-32bit.apk`** (32-bit `armeabi-v7a` / `x86`).


---

## Table of contents

- [Why RoslynRust? (LINQPad inspiration)](#why-roslynrust-linqpad-inspiration)
- [Download & quick start](#download--quick-start)
- [Features](#features)
  - [C# scripting and the .NET 10 Roslyn engine](#c-scripting-and-the-net-10-roslyn-engine)
  - [Rich .Dump() output](#rich-dump-output)
  - [Interactive input: Util.Input, MessageBox and stdin](#interactive-input-utilinput-messagebox-and-stdin)
  - [Code editor and language intelligence](#code-editor-and-language-intelligence)
  - [Find, Replace and Go to Line](#find-replace-and-go-to-line)
  - [Integrated debugger](#integrated-debugger)
  - [Output pane, Markdown and export](#output-pane-markdown-and-export)
  - [NuGet packages, imports and references](#nuget-packages-imports-and-references)
  - [Workspace, tabs and files](#workspace-tabs-and-files)
  - [Themes and customization](#themes-and-customization)
  - [Samples](#samples)
  - [Single-file self-contained distribution](#single-file-self-contained-distribution)
  - [Android app (RoslynRust.Android)](#android-app-roslynrustandroid)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Menus](#menus)
- [Architecture](#architecture)
- [Repository layout](#repository-layout)
- [Building from source](#building-from-source)
- [License](#license)

---

## Why RoslynRust? (LINQPad inspiration)

[LINQPad](https://www.linqpad.net/) popularized the idea of a **C# scratchpad**: instead of creating a project, a solution and a `Main` method, you type a few lines of C#, press run, and immediately see the results. Its signature feature, **`.Dump()`**, renders any object — a scalar, a list, a table of rows, nested objects — as formatted, explorable output.

RoslynRust brings that same workflow to a lightweight native desktop app:

| LINQPad idea | How RoslynRust does it |
| --- | --- |
| Write a snippet, press run, see results | Open the IDE, type C# statements, press **F5**. No project or `Main` needed — scripts are compiled by **Roslyn scripting**. |
| `.Dump()` rich output | `.Dump()` / `.Dump("label")` is an extension method available on every value; results appear in the Output pane as structured text, lists, tables and nested objects. |
| Query data with LINQ | LINQ-to-Objects works out of the box (`System.Linq` is a default import). The **Northwind LINQ sample** runs LINQ-to-SQL queries against a bundled SQLite database through EF Core. |
| Reference NuGet packages | `#r "nuget: PackageId, Version"` directives restore packages on demand; the **NuGet Package Browser** lets you search nuget.org and insert references. |
| Inspect results visually | Tables, Markdown, HTML, images and live-updating graphics (see the **Analog Clock** sample) render directly in the Output pane; tables can be exported to CSV or Excel. |

RoslynRust is an independent project and is not affiliated with LINQPad or its author.

---

## Download & quick start

1. Download the file for your platform from the [GitHub Releases](https://github.com/mehran-ghanizadeh/RoslynRust/releases) page:

   | Platform | File |
   | --- | --- |
   | Windows x64 | [`RoslynRust.exe`](https://github.com/mehran-ghanizadeh/RoslynRust/releases/download/v1.0.0/RoslynRust.exe) |
   | Windows x86 (32-bit) | [`RoslynRust-win-x86.exe`](https://github.com/mehran-ghanizadeh/RoslynRust/releases/download/v1.0.0/RoslynRust-win-x86.exe) |
   | Linux x64 (Ubuntu 22.04 or newer) | [`RoslynRust-linux-x64`](https://github.com/mehran-ghanizadeh/RoslynRust/releases/download/v1.0.0/RoslynRust-linux-x64) |
   | Android 6.0+, 64-bit (`arm64-v8a` / `x86_64`) | [`RoslynRust.apk`](https://github.com/mehran-ghanizadeh/RoslynRust/releases/download/v1.0.0/RoslynRust.apk) |
   | Android 6.0+, 32-bit (`armeabi-v7a` / `x86`) | [`RoslynRust-android-32bit.apk`](https://github.com/mehran-ghanizadeh/RoslynRust/releases/download/v1.0.0/RoslynRust-android-32bit.apk) |
2. Put it anywhere and double-click it. No installer and no .NET runtime are required.
3. On the very first start the embedded .NET host is extracted once (see [Single-file self-contained distribution](#single-file-self-contained-distribution)); later starts reuse it.
4. Type some C#, for example:

   ```csharp
   var squares = Enumerable.Range(1, 10).Select(n => n * n);
   Console.WriteLine("Sum = " + squares.Sum());
   squares.Dump("Squares");
   ```

5. Press **F5** to run. Console output and dumps appear in the Output pane.

You can also open `.csx` / `.cs` files by passing them on the command line or dropping them onto the window (on Android, open `.csx` files directly from any file manager or via **File → Open…**).

For **Linux**, make the download executable and start it from a terminal or file manager: `chmod +x RoslynRust-linux-x64 && ./RoslynRust-linux-x64`. It needs a graphical X11 or Wayland session and the usual desktop libraries (`libxcb1`, `libxkbcommon0`, `libxkbcommon-x11-0`); on Ubuntu install any missing ones with `sudo apt install libxcb1 libxkbcommon0 libxkbcommon-x11-0`. Settings are stored in `$XDG_CONFIG_HOME/RoslynRust/` (default `~/.config/RoslynRust/`).

For **Android**, sideload `RoslynRust.apk` (64-bit devices) or `RoslynRust-android-32bit.apk` (32-bit devices), or install via `adb install -r <file>.apk` — the .NET 10 runtime, Roslyn compiler, SQLite native libraries, and Northwind sample database are all bundled inside the APK.

---

## Features

### C# scripting and the .NET 10 Roslyn engine

- **C# scripts without ceremony** — top-level statements, classes, methods, `async`/`await` and LINQ all work in a script file.
- **Roslyn compilation** — scripts are compiled and executed by the .NET 10 host (`RoslynRust.Core`).
- **Self-contained reference assemblies** — compile-time references come from `Basic.Reference.Assemblies.Net100`, so no .NET SDK or reference packs need to be installed.
- **Default imports**: `System`, `System.Collections.Generic`, `System.Linq`, `System.Text`, `System.Threading.Tasks`, `System.IO`, `Microsoft.EntityFrameworkCore`, `Microsoft.Data.Sqlite`. Additional namespaces can be added in **Tools → Imports & References…**.
- **NuGet directives** — `#r "nuget: PackageId"` or `#r "nuget: PackageId, Version"` restores packages from nuget.org (cached under the user's `RoslynRust/nuget-cache`).
- **Local assemblies** — `#r "path/to/Library.dll"` references a local DLL at compile time and loads it at run time.
- **Includes** — `#load "other.csx"` includes another script (resolved recursively).
- **Run / cancel** — **F5** runs the current script; **Shift+F5** cancels a running script (or stops debugging when paused).
- **Script errors** — compile and runtime errors are reported in the output with line information.

### Rich .Dump() output

`.Dump()` is an extension method on every value, with an optional label:

```csharp
new[] { new { Id = 1, Name = "Alice" }, new { Id = 2, Name = "Bob" } }.Dump("Users");
```

The host serializes dumped values into structured nodes that the IDE renders natively:

- primitive values and strings,
- lists and collections,
- **tables** for sequences of objects (one column per property),
- nested objects and collections.

Additional output helpers in `Util`:

- `Util.Markdown(text)` — renders Markdown in the output.
- `Util.RawHtml(html)` — renders raw HTML fragments.
- `Util.HorizontalRun(...)` — lays several dumped values out side by side.
- `Util.Button(...)` and `Util.Link(...)` — clickable elements in the output.
- `Util.OnDemand(...)` — lazily evaluated output.
- **Live output** — scripts can emit HTML/PNG frames through the `RoslynRust.Dump` hook and update an existing output slot in place through `RoslynRust.ReplaceOutput`, which is how the Analog Clock sample animates without flicker.

### Interactive input: Util.Input, MessageBox and stdin

- `Util.Input<T>(prompt, title, defaultValue)` / `Util.Input(...)` — asks the user for a value in a modal dialog while the script waits.
- `Util.InputText(...)` — multi-line text input.
- `Util.MessageBox(prompt, title, buttons)` — modal message with OK, Yes/No or Yes/No/Cancel buttons.
- **Standard input** — the **Input** tab of the side pane provides text that `Console.ReadLine()` / `Util.ReadLine()` reads. It has icon-only **Load from file**, **Paste** and **Clear** buttons.
- `Util.Northwind()` — returns an EF Core `NorthwindContext` over the bundled Northwind SQLite database; `Util.NorthwindConnectionString` exposes the connection string.

### Code editor and language intelligence

- **Syntax highlighting** for C#.
- **Live diagnostics** — the script is re-analyzed by Roslyn as you type; errors and warnings are listed in the **Problems** tab with counts in the status bar.
- **IntelliSense** — completion popup with kind icons (methods, properties, classes, …) and descriptions; open it with **Ctrl+Space**. Navigate with Up/Down and accept with Enter or Tab.
- **Quick Info (hover)** — hover information for the symbol at the caret (**Ctrl+I**).
- **Format Document** — Roslyn formatting (**Shift+Alt+F**).
- **Line numbers** gutter (toggle in **View → Show Line Numbers**) with **breakpoint markers**.
- **Word wrap** (**Alt+Z**).
- **Smart Home** — Home toggles between the first non-whitespace character and column 0.
- **Mouse selection** — click to place the caret, drag to select, double-click to select a word, triple-click to select a line; right-click opens the editor context menu.
- **Zoom** — **Ctrl+=**, **Ctrl+-**, **Ctrl+0**, and **Ctrl + mouse wheel**.
- **Scrollbars** — visible vertical and horizontal scrollbars; vertical scrolling is clamped so the last line never scrolls above the bottom of the viewport.
- **Editing commands** — undo/redo, duplicate line (**Ctrl+D**), toggle comment (**Ctrl+/**), auto-indent on Enter, Tab/Shift+Tab indent.
- **Paste JSON as C#** / **Paste XML as C#** (Edit menu) — generates C# classes from JSON or XML on the clipboard.

### Find, Replace and Go to Line

- **Find** (**Ctrl+F**) and **Replace** (**Ctrl+H**) open a floating, draggable popup.
- Options: **match case**, **whole word**, **regular expressions**; next/previous match, replace current, replace all, match counter.
- **Go to Line…** (**Ctrl+G**).

### Integrated debugger

- **Breakpoints** — click the gutter or press **F9** (**Build → Toggle Breakpoint**) to toggle a breakpoint on the caret line (1-based line numbers).
- **Instrumentation-based debugging** — for debug runs the host rewrites the script so a callback fires before each statement, capturing the in-scope locals.
- **Paused state** — the paused line is highlighted and the **Locals** tab shows local variables, with nested objects and collections expandable.
- **Continue** resumes to the next breakpoint; **Stop** ends the debug session. **Shift+F5** stops a paused debug session.
- Cancelling while paused finishes the run cleanly.

### Output pane, Markdown and export

- **Output tabs**: **Output**, **Problems**, **Locals**, **Input**.
- **Markdown rendering** — headings, lists, tables (including GFM tables with alignment), code blocks, links, inline images and badges, including remote images downloaded and cached.
- **Live image frames** — base64 PNG frames are rendered without flicker, and replaced frames are released from the GPU atlas.
- **Export**:
  - **Tools → Export Output Tables (CSV)…**
  - **Tools → Export Output to Excel (.xlsx)…** — native `.xlsx` workbook with **one sheet per dumped table**, frozen header row, typed cell values and auto-fitted columns.
- **Icon-only Output buttons**: Save output to file, Copy all output, Clear output.

### NuGet packages, imports and references

- **NuGet Package Browser** (**Ctrl+Shift+N**) — search nuget.org, view package versions and the package README (rendered as Markdown), and insert a `#r "nuget: …"` directive.
- **Build → Clean NuGet Cache** clears downloaded packages.
- **Imports & References…** — manage the namespaces imported into scripts, with a live filter; shows namespaces from referenced packages after a run.

### Workspace, tabs and files

- **Multi-tab editor** — New (**Ctrl+N**), Open (**Ctrl+O**), Save (**Ctrl+S**), Save As (**Ctrl+Shift+S**), Save All (**Ctrl+Shift+A**), Close Tab (**Ctrl+W**), Recent Files list.
- **Tab bar modes** — **View → Tabs**: Hidden, Scrollable or Wrapped.
- **Middle-click** closes a tab; unsaved tabs show a dirty marker.
- **Unsaved changes confirmation** when closing tabs or exiting.
- **Window menu** — Duplicate Tab, Close Tab, Close All Tabs, Undo Close Tab, and the list of open documents.
- **Drag and drop** files onto the window, or pass file paths on the command line.
- **Docked Input/Output pane** on the **right** or **bottom** (**Tools → Input/Output Position**), **resizable by dragging the splitter** (size is remembered), and toggleable with **Ctrl+J**.
- **Full Screen** (**Alt+Enter**).
- Settings are saved to `roslynrust-ide.settings.json` next to the executable.

### Themes and customization

- **10 built-in themes**: VS Dark+, Monokai, One Dark Pro, Dracula, Blazer, QB64 Super Dark Blue, Nord, Ubuntu, VS Blue, VS Light (Tools → Themes).
- **Options dialog** (**Tools → Options…**) with a category sidebar:
  - **Appearance** — theme
  - **Fonts** — editor font and size, menu/UI font and size
  - **Editor** — word wrap, tab size
  - **Layout** — Input/Output position, menu in title bar
  - **NuGet** — cache options
- Optional **menu in title bar**.
- Splash screen on startup, About dialog (**F1**) with the app logo.

### Samples

Available from the **Help** menu:

- **Starting Sample** — LINQ `Enumerable.Range`, `Console.WriteLine`, and a commented `#r "nuget: …"` example.
- **Northwind LINQ Sample** — LINQ-to-SQL over the bundled Northwind SQLite database via `Util.Northwind()`: filtering/projection with navigation properties, grouping and aggregation, and revenue per category.
- **Analog Clock Sample** — draws an anti-aliased analog clock as PNG frames and updates it in place every second using the live output hooks.

### Single-file self-contained distribution

- `RoslynRust.exe`, `RoslynRust-win-x86.exe` and `RoslynRust-linux-x64` each embed a compressed archive containing a **self-contained publish of `RoslynRust.Core.Host`** for that platform (`win-x64`, `win-x86` or `linux-x64`, including the .NET 10 runtime and native SQLite) and `northwind.db`.
- On first launch the archive is extracted to **`%LOCALAPPDATA%\RoslynRust\bundled-host\<hash>\`** on Windows, or **`$XDG_CACHE_HOME/RoslynRust/bundled-host/<hash>/`** (default `~/.cache/RoslynRust/bundled-host/<hash>/`) on Linux. On Linux the extracted `RoslynRust.Core.Host` is marked executable. Extraction happens in a temporary folder and is marked complete with a `.ready` file before being moved into place, so interrupted or concurrent launches never leave a broken cache.
- Later launches reuse the extracted host immediately.
- A `host\RoslynRust.Core.Host.exe` (or `RoslynRust.Core.Host.exe`) placed next to the IDE executable takes priority, which is how the portable folder layout works.
- **No .NET 10 installation is required** to run the release executable.

### Android app (RoslynRust.Android)

`RoslynRust.Android` brings the full C# scripting workflow to Android phones and tablets (`net10.0-android`, API 23+ / Android 6.0+, `arm64-v8a` & `x86_64`) with a **100% native Android / AndroidX UI**:

- **In-process Roslyn & .NET 10 runtime:** Runs `RoslynRust.Core` directly in-process with deferred background workspace initialization so the UI opens immediately, full `.csx` compilation/execution, `#r "nuget: ..."` on-device package restore, bundled `libe_sqlite3.so`, and the embedded Northwind SQLite database (`Util.Northwind()`).
- **Native code editor & Cascadia Code:** Real Android `EditText` (native IME, touch selection handles, magnifier, clipboard) with bundled `CascadiaCode-Regular.ttf`, IME-safe debounced C# syntax highlighting, pixel-exact `EditText.Layout`-synchronized line-number & breakpoint gutter, Roslyn diagnostic underlines, Undo/Redo, Find & Replace, Go to Line, Word Wrap, Zoom, IntelliSense autocomplete popup, QuickInfo hover, Format Document, and Paste As JSON/XML to C#.
- **10 themes & custom themed chrome:** All 10 themes from the desktop IDE (`VS Dark+`, `Monokai`, `One Dark Pro`, `Dracula`, `Blazer`, `QB64 Super Dark Blue`, `Nord`, `Ubuntu`, `VS Blue`, `VS Light`) applied across custom themed dropdown menus, custom themed dialogs (Options, NuGet Browser, Imports & References, About, Create GUID, `Util.Input` / `MessageBox`), toolbar icons, and status/navigation bars.
- **Mobile ergonomics & sensor-aware layout:** Toggleable scrollable **Virtual Programming Keyboard Bar** (`Tab`, IntelliSense `⚡`, brackets, operators, `=>`, cursor arrows, `Home`/`End`), multi-tab bar (`Scrollable` / `Wrapped` / `Hidden`), draggable splitter with grip handle, **Input/Output Position** (`According to Sensor` — bottom in portrait, right side in landscape — or fixed `Bottom` / `Right side`), and full **Android 15/16 edge-to-edge & IME `WindowInsetsCompat`** support.
- **Rich output, debugger & Storage Access Framework:** 4-tab Input/Output pane (`Output`, `Problems`, `Locals`, `Stdin`) with structured `.Dump()` tables and expandable object/list trees, flicker-free live base64 PNG replacement (`Analog Clock.csx`), breakpoint debugging (`Debug`, `Continue`, `Stop`, `Locals`), Storage Access Framework Open/Save, and native CSV & multi-sheet Excel (`.xlsx`) export.

---

## Keyboard shortcuts

| Shortcut | Action |
| --- | --- |
| `Ctrl+N` | New tab |
| `Ctrl+O` | Open file |
| `Ctrl+S` | Save |
| `Ctrl+Shift+S` | Save As |
| `Ctrl+Shift+A` | Save All |
| `Ctrl+W` | Close tab |
| `Alt+F4` | Exit |
| `Ctrl+Z` / `Ctrl+Y` | Undo / Redo |
| `Ctrl+X` / `Ctrl+C` / `Ctrl+V` | Cut / Copy / Paste |
| `Ctrl+A` | Select all |
| `Ctrl+D` | Duplicate line |
| `Ctrl+/` | Toggle comment |
| `Ctrl+F` | Find |
| `Ctrl+H` | Replace |
| `Ctrl+G` | Go to Line |
| `Alt+Z` | Toggle word wrap |
| `Ctrl+Space` or `Alt+/` | Show IntelliSense |
| `Ctrl+I` | Quick Info (hover) |
| `Shift+Alt+F` | Format document |
| `F5` | Run (or Debug Continue when paused) |
| `Shift+F5` | Cancel run / stop debugging |
| `F9` | Toggle breakpoint |
| `Ctrl+Shift+N` | NuGet Package Browser |
| `Ctrl+J` | Show/hide Input/Output pane |
| `Ctrl+=` / `Ctrl+-` / `Ctrl+0` | Zoom in / out / reset |
| `Alt+Enter` | Full screen |
| `F1` | About |
| `Home` | Smart Home (first non-whitespace ↔ column 0) |
| `PageUp` / `PageDown` | Move caret by 20 lines |

---

## Menus

- **File** — New, Open…, Save, Save As…, Save All, Recent Files, Close Tab, Exit
- **Edit** — Undo, Redo, Cut, Copy, Paste, Paste JSON as C#, Paste XML as C#, Find…, Replace…, Go to Line…, Duplicate Line, Toggle Comment, Select All, Delete, Word Wrap, Show IntelliSense, Format Document
- **View** — Show Line Numbers, Show Input/Output Pane, Full Screen, Go to Line…, Zoom In, Zoom Out, Reset Zoom, Tabs (Hidden / Scrollable / Wrapped)
- **Build** — Run, Cancel Build / Run, Debug Continue, Debug Stop, Toggle Breakpoint, Clean NuGet Cache
- **Tools** — NuGet Package Browser…, Imports & References…, Create GUID, Export Output Tables (CSV)…, Export Output to Excel (.xlsx)…, Input/Output Position (Bottom / Right side), Themes, Options…
- **Window** — Duplicate Tab, Close Tab, Close All Tabs, Undo Close Tab, open document list
- **Help** — About, Starting Sample, Northwind LINQ Sample, Analog Clock Sample

---

## Architecture

```
+------------------------------+      JSON-RPC 2.0 over stdio       +--------------------------------+
|  RoslynRust.Ide             |  --------------------------------> |  RoslynRust.Core.Host         |
|  Rust + GPUI 0.3             |   initialize, document/update,     |  .NET 10 console host          |
|  editor, tabs, menus,        |   document/complete, document/hover|  JSON-RPC dispatcher           |
|  dialogs, output rendering,  |   document/format, script/run,     |                                |
|  debugger UI, export         |   script/cancel, debug/continue,   |  +--------------------------+  |
|                              |  <-------------------------------- |  |  RoslynRust.Core        |  |
|                              |   results + notifications:         |  |  Roslyn workspace,       |  |
+------------------------------+   diagnostics, completions,        |  |  ScratchRunner, Dump     |  |
                                   output/text, output/dump,        |  |  serializer, debugger    |  |
                                   debug/paused, run/finished, ...  |  |  instrumenter, NuGet     |  |
                                                                    |  +--------------------------+  |
                                                                    +--------------------------------+
```

- **`RoslynRust.Ide`** (Rust, GPUI) owns all UI: the editor, syntax highlighting, tabs, menus, dialogs, scrollbars, rendering of structured dumps, Markdown and images, and CSV/XLSX export. It starts the host as a child process without a console window and talks to it over stdin/stdout using newline-delimited JSON-RPC 2.0.
- **`RoslynRust.Core.Host`** (.NET 10) is a small console process that dispatches JSON-RPC requests to the core library and forwards script output, dumps, input requests and debug events back to the IDE.
- **`RoslynRust.Android`** (.NET 10 for Android) hosts a native Android/AndroidX UI directly on top of **`RoslynRust.Core`** in-process (no IPC bridge), bundling SQLite (`libe_sqlite3.so`), `northwind.db`, and `CascadiaCode-Regular.ttf` inside `RoslynRust.apk`.
- **`RoslynRust.Core`** (.NET) contains the Roslyn workspace services (diagnostics, completion, hover, formatting), the script runner, the `.Dump()` serializer, the debug instrumenter, the NuGet resolver and the Northwind EF Core model.
- Host lookup order: a host next to the IDE executable → the embedded host (single-file release) → development build outputs → `dotnet run` as a last resort.

---

## Repository layout

| Path | Description |
| --- | --- |
| `RoslynRust.Ide/` | Rust + GPUI desktop IDE (released as `RoslynRust.exe`) |
| `RoslynRust.Android/` | Native `.NET 10 for Android` mobile IDE (released as `RoslynRust.apk`) |
| `RoslynRust.Core/` | .NET Roslyn scripting core (compiler, runner, dumps, debugger, NuGet) |
| `RoslynRust.Core.Host/` | .NET 10 JSON-RPC host process used by the IDE |
| `RoslynRust.Core.Host/Assets/northwind.db` | Northwind sample database |
| `publish-portable.ps1` | Builds the portable folder + zip (`dist\RoslynRust-win-x64`) |
| `publish-release.ps1` | Builds the single-file `D:\Release\RoslynRust.exe` |
| `publish-linux.sh` | Builds the single-file Linux x64 `dist/RoslynRust-linux-x64` |
| `.github/workflows/release-builds.yml` | GitHub Actions workflow that builds and publishes the Linux x64, Windows x86 and Android 32-bit releases |

---

## Building from source

### Prerequisites

- Windows x64
- [Rust](https://rustup.rs/) toolchain (edition 2024)
- [.NET 10 SDK](https://dotnet.microsoft.com/) (only needed to build the host; not needed to run the released exe)
- Windows SDK (`rc.exe`) to embed the application icon

### Development build

```powershell
cd RoslynRust.Ide
cargo build
cargo test
.\target\debug\roslynrust-ide.exe
```

In development the IDE finds the host in `RoslynRust.Core.Host\bin\...` or falls back to `dotnet run`. Build the host once with:

```powershell
dotnet build RoslynRust.Core.Host\RoslynRust.Core.Host.csproj -c Release
```

### Portable folder

```powershell
powershell -ExecutionPolicy Bypass -File .\publish-portable.ps1
```

Creates `dist\RoslynRust-win-x64\` (IDE exe + self-contained `host\` folder + Northwind database) and `dist\RoslynRust-win-x64.zip`.

### Single-file release

```powershell
powershell -ExecutionPolicy Bypass -File .\publish-release.ps1
```

Publishes the self-contained host, packs it into an archive, builds the IDE in Release mode with `--features embedded-host`, and copies the result to `D:\Release\RoslynRust.exe`.

### Android APK build

Requires the `.NET 10` `android` workload, Android SDK (API 35/36), and JDK 17:

```powershell
dotnet build RoslynRust.Android\RoslynRust.Android.csproj -c Release -p:AndroidSdkDirectory="<path-to-android-sdk>"
```

Outputs `RoslynRust.Android\bin\Release\net10.0-android\com.MehranGhanizadeh.RoslynRust-Signed.apk`.

For the 32-bit APK (`armeabi-v7a` + `x86`), add `-p:RoslynRustAndroid32Bit=true`:

```powershell
dotnet publish RoslynRust.Android\RoslynRust.Android.csproj -c Release -f net10.0-android -p:RoslynRustAndroid32Bit=true -p:AndroidPackageFormat=apk
```

### Linux release

On Ubuntu 22.04 or newer (install the [GPUI Linux build dependencies](https://www.gpui.rs/) such as `libxcb1-dev`, `libxkbcommon-dev`, `libxkbcommon-x11-dev`, `libwayland-dev`, `libfontconfig1-dev`, plus the .NET 10 SDK, Rust and `zip`):

```bash
bash publish-linux.sh
```

Publishes the self-contained `linux-x64` host, packs it into an archive that preserves Unix permissions, builds the IDE in Release mode with `--features embedded-host`, writes `dist/RoslynRust-linux-x64`, and smoke-tests `--extract-host-only` / `--print-host-path`.

### Windows x86 (32-bit) release

```powershell
dotnet publish RoslynRust.Core.Host\RoslynRust.Core.Host.csproj -c Release -r win-x86 --self-contained true -o dist\embedded-host-win-x86\host
# zip dist\embedded-host-win-x86 (host\ + Assets\northwind.db) to dist\embedded-host-win-x86.zip
rustup target add i686-pc-windows-msvc
cd RoslynRust.Ide
$env:ROSLYNRUST_EMBEDDED_HOST_ZIP = "..\dist\embedded-host-win-x86.zip"
cargo build --release --target i686-pc-windows-msvc --features embedded-host
```

Produces `RoslynRust.Ide\target\i686-pc-windows-msvc\release\roslynrust-ide.exe` (rename to `RoslynRust-win-x86.exe`).

### GitHub Actions release builds

The **Release builds (Linux x64, Windows x86, Android 32-bit)** workflow (`.github/workflows/release-builds.yml`) can be started manually from the Actions tab. It builds `RoslynRust-linux-x64` on `ubuntu-22.04`, `RoslynRust-win-x86.exe` on `windows-latest`, and `RoslynRust-android-32bit.apk` on `ubuntu-latest`, and uploads them to the release tag given by the `release_tag` input (default `v1.0.0`).

### Headless host check

```powershell
.\RoslynRust.exe --print-host-path=host-path.txt
```

Extracts (if needed) and writes the path of the host executable without opening a window.

---

## License

No license file is included in this repository.
