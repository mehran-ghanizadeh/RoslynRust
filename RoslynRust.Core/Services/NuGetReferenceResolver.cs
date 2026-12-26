using System;
using System.Collections.Generic;
using System.IO;
using System.Linq;
using System.Net.Http;
using System.Text.RegularExpressions;
using System.Threading;
using System.Threading.Tasks;
using System.Xml.Linq;
using Basic.Reference.Assemblies;
using Microsoft.CodeAnalysis;
using NuGet.Common;
using NuGet.Configuration;
using NuGet.Frameworks;
using NuGet.Packaging;
using NuGet.Packaging.Core;
using NuGet.Protocol;
using NuGet.Protocol.Core.Types;
using NuGet.Resolver;
using NuGet.Versioning;

namespace RoslynRust.Services;

/// <summary>A package requested via a <c>#r "nuget: Id[, Version]"</c> directive.</summary>
public sealed record NuGetRef(string Id, string? Version)
{
    public override string ToString() => Version is null ? Id : $"{Id} {Version}";
}

/// <summary>Outcome of an on-device restore: Roslyn references for compilation, the same DLLs as
/// on-disk paths for runtime <see cref="System.Runtime.Loader.AssemblyLoadContext"/> resolution,
/// and human-readable messages (one line per package, plus any warnings/errors).</summary>
public sealed record NuGetRestoreResult(
    bool Success,
    IReadOnlyList<MetadataReference> References,
    IReadOnlyList<string> RuntimeDllPaths,
    IReadOnlyList<string> Messages);

/// <summary>One row in the package-browser search results.</summary>
public sealed record NuGetSearchItem(string Id, string LatestVersion, string Description, string Authors, long? Downloads, string[] Tags)
    : System.ComponentModel.INotifyPropertyChanged
{
    /// <summary>Friendly supported-framework names (e.g. ".NET 6.0", ".NET Standard 2.0"), fetched from
    /// the package's dependency groups. Empty until/unless resolved.</summary>
    public string[] Frameworks { get; init; } = Array.Empty<string>();

    /// <summary>True when the package owner has a reserved ID prefix (nuget.org's blue "verified" check).</summary>
    public bool PrefixReserved { get; init; }

    /// <summary>The package icon URL (from the registration); the bitmap is loaded into <see cref="Icon"/>
    /// asynchronously after results are shown, so a slow icon host never delays the list.</summary>
    public Uri? IconUrl { get; init; }

    private object? _icon;
    /// <summary>The decoded icon, filled in after the row appears (raises PropertyChanged for the binding).</summary>
    public object? Icon
    {
        get => _icon;
        set { _icon = value; PropertyChanged?.Invoke(this, new System.ComponentModel.PropertyChangedEventArgs(nameof(Icon))); }
    }

    public event System.ComponentModel.PropertyChangedEventHandler? PropertyChanged;

    /// <summary>Guards <see cref="NuGetReferenceResolver.EnsureIcon"/> so each row's icon is downloaded at
    /// most once, even though its list container can be realized/recycled many times while scrolling.</summary>
    public int IconRequested;

    public string Subtitle =>
        (string.IsNullOrWhiteSpace(Authors) ? "" : Authors)
        + (Downloads is { } d ? $"  ·  {d:N0} downloads" : "");

    public bool HasTags => Tags.Length > 0;
    public bool HasFrameworks => Frameworks.Length > 0;
}

/// <summary>
/// Resolves and restores NuGet packages referenced by LINQPad/dotnet-script-style
/// <c>#r "nuget: Newtonsoft.Json, 13.0.3"</c> directives, entirely on-device.
/// Pure-managed packages only — anything with native assets won't load at runtime on Android.
/// </summary>
public sealed partial class NuGetReferenceResolver
{
    // Compile/run against the app's runtime framework. Package lib assets are picked nearest to this.
    private static readonly NuGetFramework TargetFramework = NuGetFramework.Parse("net10.0");
    private const string NuGetOrgV3 = "https://api.nuget.org/v3/index.json";

    // …/RoslynRust/nuget-cache/packages — v3 layout, reused across runs (no re-download).
    private static string PackagesFolder => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "RoslynRust", "nuget-cache", "packages");

    // The whole on-device NuGet cache (packages + http), under …/RoslynRust/nuget-cache.
    private static string CacheRoot => Path.Combine(
        Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData),
        "RoslynRust", "nuget-cache");

    /// <summary>Total bytes and file count currently held in the local package cache.</summary>
    public static (long Bytes, int Files) CacheStats()
    {
        if (!Directory.Exists(CacheRoot)) return (0, 0);
        long bytes = 0; var files = 0;
        foreach (var f in Directory.EnumerateFiles(CacheRoot, "*", SearchOption.AllDirectories))
        {
            try { bytes += new FileInfo(f).Length; files++; } catch { /* skip unreadable */ }
        }
        return (bytes, files);
    }

    /// <summary>Delete the entire local package cache. Returns the bytes reclaimed.</summary>
    public static long ClearCache()
    {
        var (bytes, _) = CacheStats();
        if (Directory.Exists(CacheRoot))
            try { Directory.Delete(CacheRoot, recursive: true); } catch { /* best-effort */ }
        return bytes;
    }

    // Assemblies already provided by the net10.0 shared framework (the Net100 reference set we
    // compile against). A package DLL whose simple name collides with one of these is dropped from
    // the *reference* list (avoids duplicate-reference diagnostics); it's still kept for runtime,
    // where the default load context serves the inbox copy and our duplicate is simply never asked for.
    private static readonly HashSet<string> FrameworkAssemblyNames = Net100.References.All
        .Select(r => Path.GetFileNameWithoutExtension(r.Display ?? string.Empty))
        .Where(n => !string.IsNullOrEmpty(n))
        .ToHashSet(StringComparer.OrdinalIgnoreCase);

    // NOTE the trailing "\r?" before $: on Windows the editor uses CRLF line endings, so a '\r' sits before
    // the '\n' that Multiline '$' anchors to. Without allowing it, manually-typed/inserted directives never
    // matched on desktop (they matched on Android, which uses '\n'). That was why #r "nuget:" did nothing.
    [GeneratedRegex("""^[ \t]*#r[ \t]+"nuget:[ \t]*(?<id>[^,"]+?)[ \t]*(,[ \t]*(?<ver>[^"]+?)[ \t]*)?"[ \t]*\r?$""",
        RegexOptions.IgnoreCase | RegexOptions.Multiline)]
    private static partial Regex DirectiveRegex();

    /// <summary>
    /// Pulls every <c>#r "nuget: …"</c> directive out of <paramref name="code"/>, returning the
    /// parsed list. <paramref name="stripped"/> is the code with those lines blanked (the newline is
    /// kept, so compiler line numbers still line up with the editor).
    /// </summary>
    public static IReadOnlyList<NuGetRef> Parse(string code, out string stripped)
    {
        var refs = new List<NuGetRef>();
        stripped = DirectiveRegex().Replace(code, m =>
        {
            var id = m.Groups["id"].Value.Trim();
            var ver = m.Groups["ver"].Success ? m.Groups["ver"].Value.Trim() : null;
            if (id.Length > 0)
                refs.Add(new NuGetRef(id, string.IsNullOrWhiteSpace(ver) ? null : ver));
            return string.Empty; // blank the directive line, keep its line slot
        });
        return refs;
    }

    private static SourceRepository CreateRepo() =>
        new(new PackageSource(NuGetOrgV3), Repository.Provider.GetCoreV3());

    private static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(30) };

    // OData v2 namespaces (the legacy www.nuget.org/api/v2 search feed).
    private static readonly XNamespace Atom = "http://www.w3.org/2005/Atom";
    private static readonly XNamespace DataSvc = "http://schemas.microsoft.com/ado/2007/08/dataservices";
    private static readonly XNamespace DataMeta = "http://schemas.microsoft.com/ado/2007/08/dataservices/metadata";

    /// <summary>
    /// Search nuget.org by name for the package browser. Uses the v2 OData search on
    /// <c>www.nuget.org</c> rather than the v3 <c>azuresearch-*.nuget.org</c> service, because the
    /// latter is unreachable on some networks (e.g. the dev emulator) while www.nuget.org is not —
    /// and restore/version-listing already work over the (reachable) flat-container host.
    /// </summary>
    public async Task<IReadOnlyList<NuGetSearchItem>> SearchAsync(string query, int take, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(query))
            return Array.Empty<NuGetSearchItem>();

        var url = "https://www.nuget.org/api/v2/Search()" +
                  $"?searchTerm='{Uri.EscapeDataString(query)}'&includePrerelease=false&$top={take}";

        await using var stream = await Http.GetStreamAsync(url, ct);
        var doc = await XDocument.LoadAsync(stream, LoadOptions.None, ct);

        var items = new List<NuGetSearchItem>();
        foreach (var entry in doc.Descendants(Atom + "entry"))
        {
            var props = entry.Element(DataMeta + "properties");
            var id = entry.Element(Atom + "title")?.Value
                     ?? props?.Element(DataSvc + "Id")?.Value;
            if (string.IsNullOrWhiteSpace(id)) continue;

            var version = props?.Element(DataSvc + "Version")?.Value ?? string.Empty;
            var desc = (props?.Element(DataSvc + "Description")?.Value ?? string.Empty)
                .Replace('\n', ' ').Replace('\r', ' ').Trim();
            var authors = props?.Element(DataSvc + "Authors")?.Value ?? string.Empty;
            long? downloads = long.TryParse(props?.Element(DataSvc + "DownloadCount")?.Value, out var dl) ? dl : null;

            // Package keyword tags (space/comma-separated in the OData feed) → a capped, de-duped list
            // rendered as pills in the results.
            var tags = (props?.Element(DataSvc + "Tags")?.Value ?? "")
                .Split(new[] { ' ', ',', ';', '\t', '\n', '\r' }, StringSplitOptions.RemoveEmptyEntries)
                .Distinct(StringComparer.OrdinalIgnoreCase)
                .Take(6)
                .ToArray();

            items.Add(new NuGetSearchItem(id, version, desc, authors, downloads, tags));
        }

        // Verified/prefix-reserved IDs come from the v3 search index (azuresearch-*) — kicked off here and
        // awaited AFTER enrichment so it overlaps it and adds no latency on networks where that host is
        // unreachable (it just times out in the background → no badges).
        var verifiedTask = GetVerifiedIdsAsync(query, take, ct);

        // Enrich each result from its registration metadata (supported frameworks + icon). One metadata
        // call per package, in parallel + throttled, best-effort.
        try
        {
            var meta = await CreateRepo().GetResourceAsync<PackageMetadataResource>(ct);
            using var cache = new SourceCacheContext();
            using var gate = new SemaphoreSlim(6);
            var enriched = await Task.WhenAll(items.Select(async it =>
            {
                await gate.WaitAsync(ct);
                try { return await EnrichAsync(meta, cache, it, ct); }
                finally { gate.Release(); }
            }));
            var verified = await verifiedTask;   // already running; done by now (or timed out)
            var result = verified.Count == 0 ? enriched
                : enriched.Select(it => verified.Contains(it.Id) ? it with { PrefixReserved = true } : it).ToArray();

            // Icons are NOT downloaded here — the view calls EnsureIcon as each row scrolls into view, so
            // only the handful of visible rows fetch up front and a slow icon host never blocks the list.
            return result;
        }
        catch { return items; }   // enrichment is optional; return the base list on any failure
    }

    /// <summary>Download a package icon as raw bytes (null if missing / unreachable).</summary>
    public static async Task<byte[]?> DownloadIconBytesAsync(Uri? url, CancellationToken ct = default)
    {
        if (url is null || (url.Scheme != Uri.UriSchemeHttp && url.Scheme != Uri.UriSchemeHttps)) return null;
        try
        {
            using var cts = CancellationTokenSource.CreateLinkedTokenSource(ct);
            cts.CancelAfter(TimeSpan.FromSeconds(6));
            await using var s = await Http.GetStreamAsync(url, cts.Token);
            using var ms = new MemoryStream();
            await s.CopyToAsync(ms, cts.Token);
            return ms.Length == 0 ? null : ms.ToArray();
        }
        catch { return null; }
    }

    private async Task<NuGetSearchItem> EnrichAsync(PackageMetadataResource meta, SourceCacheContext cache,
        NuGetSearchItem item, CancellationToken ct)
    {
        try
        {
            if (!NuGetVersion.TryParse(item.LatestVersion, out var v)) return item;
            var md = await meta.GetMetadataAsync(new PackageIdentity(item.Id, v), cache, NullLogger.Instance, ct);
            if (md is null) return item;

            // Collapse to one representative per framework FAMILY at its lowest version (a net20 asset
            // also runs on net35/40/45, etc.) — matches nuget.org's "Supported frameworks" badges.
            var frameworks = md.DependencySets
                .Select(g => g.TargetFramework)
                .Where(f => f is not null && !f.IsUnsupported && !f.IsAny && !f.IsAgnostic)
                .GroupBy(f => f.Framework)
                .Select(grp => grp.OrderBy(f => f.Version).First())
                .OrderBy(f => f.Framework, StringComparer.OrdinalIgnoreCase)
                .Select(FriendlyFramework)
                .Where(s => s.Length > 0)
                .Distinct()
                .Take(6)
                .ToArray();

            // md.PrefixReserved is false from the registration; the real flag is folded in later from the
            // v3 search results. The icon URL is kept here and the bitmap loaded in the background.
            return item with { Frameworks = frameworks, IconUrl = md.IconUrl };
        }
        catch { return item; }
    }

    // Best-effort set of prefix-reserved (verified) package IDs from the v3 search index, bounded by a
    // short timeout so an unreachable host (it retries) never stalls the caller. Empty on failure.
    private async Task<HashSet<string>> GetVerifiedIdsAsync(string query, int take, CancellationToken ct)
    {
        var set = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        try
        {
            using var cts = CancellationTokenSource.CreateLinkedTokenSource(ct);
            cts.CancelAfter(TimeSpan.FromSeconds(5));
            var search = await CreateRepo().GetResourceAsync<PackageSearchResource>(cts.Token);
            var hits = await search.SearchAsync(query, new SearchFilter(includePrerelease: false), 0, take, NullLogger.Instance, cts.Token);
            foreach (var h in hits) if (h.PrefixReserved) set.Add(h.Identity.Id);
        }
        catch { /* v3 search host unreachable/timed out */ }
        return set;
    }

    // ".NETStandard2.0" → ".NET Standard 2.0", "net6.0" → ".NET 6.0", "net48" → ".NET Framework 4.8", etc.
    private static string FriendlyFramework(NuGetFramework f)
    {
        var v = f.Version;
        var fw = $"{v.Major}.{v.Minor}";
        var full = v.Build > 0 ? $"{v.Major}.{v.Minor}.{v.Build}" : fw;
        return f.Framework switch
        {
            ".NETStandard"  => $".NET Standard {fw}",
            ".NETCoreApp"   => v.Major >= 5 ? $".NET {fw}" : $".NET Core {fw}",
            ".NETFramework" => $".NET Framework {full}",
            _               => f.GetShortFolderName(),
        };
    }

    /// <summary>All published versions of a package, newest first (stable + prerelease).</summary>
    public async Task<IReadOnlyList<string>> GetVersionsAsync(string id, CancellationToken ct)
    {
        var find = await CreateRepo().GetResourceAsync<FindPackageByIdResource>(ct);
        using var cache = new SourceCacheContext();
        var versions = await find.GetAllVersionsAsync(id, cache, NullLogger.Instance, ct);
        return versions.OrderByDescending(v => v).Select(v => v.ToString()).ToList();
    }

    /// <summary>The package's embedded README markdown for the given version, or null if the package
    /// ships none. Downloads the .nupkg (a zip), reads the &lt;readme&gt; entry from the nuspec, and
    /// returns that file's text. The nupkg is cached by NuGet, so a later install won't re-download.</summary>
    public async Task<string?> GetReadmeAsync(string id, string version, CancellationToken ct)
    {
        if (!NuGetVersion.TryParse(version, out var ver)) return null;
        try
        {
            var find = await CreateRepo().GetResourceAsync<FindPackageByIdResource>(ct);
            using var cache = new SourceCacheContext();
            using var ms = new MemoryStream();
            if (!await find.CopyNupkgToStreamAsync(id, ver, ms, cache, NullLogger.Instance, ct))
                return null;
            ms.Position = 0;
            using var reader = new PackageArchiveReader(ms);
            var readmePath = reader.NuspecReader.GetReadme();
            if (string.IsNullOrWhiteSpace(readmePath)) return null;
            await using var entry = reader.GetStream(readmePath);
            using var sr = new StreamReader(entry);
            return await sr.ReadToEndAsync(ct);
        }
        catch { return null; }
    }

    public async Task<NuGetRestoreResult> RestoreAsync(
        IReadOnlyList<NuGetRef> refs, IProgress<string>? progress, CancellationToken ct)
    {
        var messages = new List<string>();
        if (refs.Count == 0)
            return new NuGetRestoreResult(true, Array.Empty<MetadataReference>(), Array.Empty<string>(), messages);

        try
        {
            Directory.CreateDirectory(PackagesFolder);
            var logger = NullLogger.Instance;
            var repo = new SourceRepository(new PackageSource(NuGetOrgV3), Repository.Provider.GetCoreV3());
            using var cache = new SourceCacheContext();

            var depInfoResource = await repo.GetResourceAsync<DependencyInfoResource>(ct);
            var findResource = await repo.GetResourceAsync<FindPackageByIdResource>(ct);

            // 1. Pin each requested id to a concrete version (explicit, else latest stable).
            var roots = new List<PackageIdentity>();
            foreach (var r in refs)
            {
                ct.ThrowIfCancellationRequested();
                NuGetVersion? version;
                if (r.Version is not null && NuGetVersion.TryParse(r.Version, out var pinned))
                {
                    version = pinned;
                }
                else
                {
                    var all = (await findResource.GetAllVersionsAsync(r.Id, cache, logger, ct)).ToList();
                    version = all.Where(v => !v.IsPrerelease).DefaultIfEmpty().Max() ?? all.DefaultIfEmpty().Max();
                }
                if (version is null)
                {
                    messages.Add($"✗ {r.Id}: package not found on nuget.org");
                    return new NuGetRestoreResult(false, Array.Empty<MetadataReference>(), Array.Empty<string>(), messages);
                }
                roots.Add(new PackageIdentity(r.Id, version));
            }

            // 2. Walk the dependency graph (lowest-of-range per the NuGet install recipe).
            var available = new HashSet<SourcePackageDependencyInfo>(PackageIdentityComparer.Default);
            foreach (var root in roots)
                await GatherDependencies(root, depInfoResource, cache, logger, available, ct);

            // 3. Resolve a single consistent version per id.
            var resolverContext = new PackageResolverContext(
                DependencyBehavior.Lowest,
                targetIds: roots.Select(p => p.Id),
                requiredPackageIds: roots.Select(p => p.Id),
                packagesConfig: Enumerable.Empty<NuGet.Packaging.PackageReference>(),
                preferredVersions: roots,
                availablePackages: available,
                packageSources: new[] { repo.PackageSource },
                log: logger);

            var resolved = new PackageResolver().Resolve(resolverContext, ct)
                .Select(p => available.Single(a => PackageIdentityComparer.Default.Equals(a, p)))
                .Where(p => !p.Id.Equals("NETStandard.Library", StringComparison.OrdinalIgnoreCase))
                .ToList();

            // 4. Download + extract each package (cached) and pick the nearest lib group.
            var pathResolver = new VersionFolderPathResolver(PackagesFolder);
            var downloadResource = await repo.GetResourceAsync<DownloadResource>(ct);
            var reducer = new FrameworkReducer();

            var references = new List<MetadataReference>();
            var runtimeDlls = new List<string>();
            var seen = new HashSet<string>(FrameworkAssemblyNames, StringComparer.OrdinalIgnoreCase);

            foreach (var pkg in resolved.OrderBy(p => p.Id, StringComparer.OrdinalIgnoreCase))
            {
                ct.ThrowIfCancellationRequested();
                var installPath = pathResolver.GetInstallPath(pkg.Id, pkg.Version);
                var manifest = pathResolver.GetManifestFilePath(pkg.Id, pkg.Version);

                if (!File.Exists(manifest))
                {
                    progress?.Report($"Downloading {pkg.Id} {pkg.Version}…");
                    using var dl = await downloadResource.GetDownloadResourceResultAsync(
                        pkg, new PackageDownloadContext(cache), PackagesFolder, logger, ct);
                    if (dl.Status != DownloadResourceResultStatus.Available)
                    {
                        messages.Add($"✗ {pkg.Id} {pkg.Version}: download failed ({dl.Status})");
                        continue;
                    }
                    installPath = pathResolver.GetInstallPath(pkg.Id, pkg.Version);
                }

                using var reader = new PackageFolderReader(installPath);

                // Warn (don't fail) on native assets — our runtime loader can't wire .so files.
                var hasNative = reader.GetItems("runtimes")
                    .Any(g => g.Items.Any(i => i.Contains("/native/", StringComparison.OrdinalIgnoreCase)));

                var libGroups = reader.GetLibItems().ToList();
                var nearest = reducer.GetNearest(TargetFramework, libGroups.Select(g => g.TargetFramework));
                if (nearest is null)
                {
                    messages.Add(hasNative
                        ? $"⚠ {pkg.Id} {pkg.Version}: native-only / no managed lib for net10.0 — not supported on Android"
                        : $"⚠ {pkg.Id} {pkg.Version}: no lib compatible with net10.0");
                    continue;
                }

                var dllRelPaths = libGroups
                    .Where(g => g.TargetFramework.Equals(nearest))
                    .SelectMany(g => g.Items)
                    .Where(i => i.EndsWith(".dll", StringComparison.OrdinalIgnoreCase))
                    .ToList();

                var added = 0;
                foreach (var rel in dllRelPaths)
                {
                    var full = Path.Combine(installPath, rel.Replace('/', Path.DirectorySeparatorChar));
                    if (!File.Exists(full)) continue;
                    runtimeDlls.Add(full); // always loadable at runtime; default ALC wins for inbox names
                    var simpleName = Path.GetFileNameWithoutExtension(full);
                    if (seen.Add(simpleName))
                    {
                        references.Add(MetadataReference.CreateFromFile(full));
                        added++;
                    }
                }

                var tail = added == 0 ? " (framework-provided)" : hasNative ? " ⚠ ignored native assets" : "";
                messages.Add($"✓ {pkg.Id} {pkg.Version} [{nearest.GetShortFolderName()}]{tail}");
            }

            return new NuGetRestoreResult(true, references, runtimeDlls, messages);
        }
        catch (OperationCanceledException)
        {
            throw;
        }
        catch (Exception ex)
        {
            messages.Add($"✗ restore failed: {ex.GetType().Name}: {ex.Message}");
            return new NuGetRestoreResult(false, Array.Empty<MetadataReference>(), Array.Empty<string>(), messages);
        }
    }

    // Recursively collect dependency info for a package and its transitive deps. Mirrors the
    // official NuGet "install a package" sample: recurse on each range's min version.
    private static async Task GatherDependencies(
        PackageIdentity package, DependencyInfoResource resource, SourceCacheContext cache,
        ILogger logger, ISet<SourcePackageDependencyInfo> available, CancellationToken ct)
    {
        if (available.Any(p => PackageIdentityComparer.Default.Equals(p, package)))
            return;

        var info = await resource.ResolvePackage(package, TargetFramework, cache, logger, ct);
        if (info is null)
            return;

        available.Add(info);
        foreach (var dep in info.Dependencies)
        {
            var min = dep.VersionRange.MinVersion;
            if (min is not null)
                await GatherDependencies(new PackageIdentity(dep.Id, min), resource, cache, logger, available, ct);
        }
    }
}
