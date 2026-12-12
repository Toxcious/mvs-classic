using System.Text;
using System.Text.RegularExpressions;
using CUE4Parse.Encryption.Aes;
using CUE4Parse.FileProvider;
using CUE4Parse.UE4.Objects.Core.Misc;
using CUE4Parse.UE4.Versions;
using Newtonsoft.Json;

// Read-only dumper for the 2023 MultiVersus open-beta paks, over CUE4Parse. Run it through `cargo dev dump`, which
// gives it your paks folder and their key (read from your own exe; the key is never printed or stored).
// Usage:
//   cue4dump list  <regex>                  list matching virtual paths
//   cue4dump json  <regex> <outdir> [max]   serialize matching packages (all exports) to JSON
//   cue4dump raw   <regex> <outdir> [max]   copy matching raw files (uasset/uexp/ubulk) out
//   cue4dump size  <regex>                  print uncompressed size and path of matching files
//   cue4dump mesh  <regex> <outdir>         skeletal/static meshes -> .glb
//   cue4dump tex   <regex> <outdir>         textures -> .png
//   cue4dump texraw <regex> <outdir>        block-compressed (G8, B8G8R8A8) 2D textures as cooked, with their mips -> .mvt
// <regex> may be @<file>: the exact virtual paths, one a line.
//   cue4dump anim  <regex> <outdir>         anim sequences -> .mva (see Export.cs)
//   cue4dump animkeys <regex> <outdir>      anim sequences' cooked key streams as they are -> .mvk (see Export.cs)
//   cue4dump smbuf <regex> <outdir>         static mesh LOD 0 render buffers as cooked -> .json
// The game directory is only ever read.

// The paks folder and the key come from the environment (MVS_PAKS, MVS_PAK_KEY: `cargo dev dump` sets both), else
// from the ignored content/local.json ("paks", "key"), found by walking up from the working directory.
string PaksDir = Environment.GetEnvironmentVariable("MVS_PAKS") ?? Local("paks");
string AesKey = Environment.GetEnvironmentVariable("MVS_PAK_KEY") ?? Local("key");

if (args.Length < 2) { Console.Error.WriteLine("usage: list|size|json|raw|mesh|tex|anim <regex> [outdir] [max]"); return 2; }
var cmd = args[0];
var rx = new Regex(args[1].StartsWith('@') ? "^$" : args[1], RegexOptions.IgnoreCase);
var outDir = args.Length > 2 ? args[2] : null;
var max = args.Length > 3 ? int.Parse(args[3]) : int.MaxValue;

var provider = new DefaultFileProvider(PaksDir, SearchOption.TopDirectoryOnly, new VersionContainer(EGame.GAME_UE4_26));
if (Environment.GetEnvironmentVariable("CUE4_SCRIPT") == "1") provider.ReadScriptData = true;
if (Environment.GetEnvironmentVariable("CUE4_SHADERMAPS") == "1") provider.ReadShaderMaps = true;
provider.Initialize();
provider.SubmitKey(new FGuid(), new FAesKey(AesKey));
provider.PostMount();
Console.Error.WriteLine($"mounted files: {provider.Files.Count}");

var matches = args[1].StartsWith('@')
    ? File.ReadAllLines(args[1][1..]).Select(l => l.Trim()).Where(l => l.Length > 0 && provider.Files.ContainsKey(l)).OrderBy(k => k).ToList()
    : provider.Files.Keys.Where(k => rx.IsMatch(k)).OrderBy(k => k).ToList();
Console.Error.WriteLine($"matches: {matches.Count}");

switch (cmd)
{
    case "list":
        foreach (var m in matches) Console.WriteLine(m);
        break;

    case "size":
        foreach (var m in matches) Console.WriteLine($"{provider.Files[m].Size}	{m}");
        break;

    case "raw":
    {
        int n = 0;
        foreach (var path in matches)
        {
            if (n++ >= max) break;
            var data = provider.SaveAsset(path);
            var dst = Path.Combine(outDir!, path.Replace('/', Path.DirectorySeparatorChar));
            Directory.CreateDirectory(Path.GetDirectoryName(dst)!);
            File.WriteAllBytes(dst, data);
        }
        Console.Error.WriteLine($"wrote {Math.Min(n, max)} raw files");
        break;
    }

    case "json":
    {
        var pkgs = matches.Where(p => p.EndsWith(".uasset") || p.EndsWith(".umap")).ToList();
        int n = 0, ok = 0, fail = 0;
        var settings = new JsonSerializerSettings { Formatting = Formatting.Indented, ReferenceLoopHandling = ReferenceLoopHandling.Ignore };
        foreach (var path in pkgs)
        {
            if (n++ >= max) break;
            try
            {
                var exports = provider.LoadPackage(path).GetExports().ToList();
                var json = JsonConvert.SerializeObject(exports, settings);
                var dst = Path.Combine(outDir!, Path.ChangeExtension(path, ".json").Replace('/', Path.DirectorySeparatorChar));
                Directory.CreateDirectory(Path.GetDirectoryName(dst)!);
                File.WriteAllText(dst, json, new UTF8Encoding(false));
                ok++;
            }
            catch (Exception e)
            {
                fail++;
                Console.Error.WriteLine($"FAIL {path}: {e.GetType().Name}: {e.Message}");
            }
        }
        Console.Error.WriteLine($"json ok={ok} fail={fail}");
        break;
    }
    case "smbuf": return Export.StaticMeshBuffers(provider, matches, outDir!);
    case "mesh": return Export.Session(provider, matches, outDir!, meshes: true);
    case "tex": return Export.Session(provider, matches, outDir!, meshes: false);
    case "texraw": return Export.TexRaw(provider, matches, outDir!);
    case "anim": return Export.Anims(provider, matches, outDir!);
    case "animkeys": return Export.AnimKeys(provider, matches, outDir!);
    default:
        Console.Error.WriteLine("unknown command"); return 2;
}
return 0;

static string Local(string field)
{
    for (var d = new DirectoryInfo(Directory.GetCurrentDirectory()); d != null; d = d.Parent)
    {
        var f = Path.Combine(d.FullName, "content", "local.json");
        if (File.Exists(f) && Newtonsoft.Json.Linq.JObject.Parse(File.ReadAllText(f))[field] is { } v) return (string)v!;
    }
    throw new Exception($"no {field}: run this through `cargo dev dump` (or put \"{field}\" in content/local.json)");
}
