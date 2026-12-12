using System.Text;
using CUE4Parse.FileProvider;
using CUE4Parse.UE4.Assets.Exports;
using CUE4Parse.UE4.Assets.Exports.Animation;
using CUE4Parse.UE4.Assets.Exports.SkeletalMesh;
using CUE4Parse.UE4.Assets.Exports.StaticMesh;
using CUE4Parse.UE4.Assets.Exports.Texture;
using CUE4Parse.UE4.Objects.Core.Math;
using CUE4Parse_Conversion;
using CUE4Parse_Conversion.Animations;
using CUE4Parse_Conversion.Options;
using Newtonsoft.Json;

// Converters for the browser runtime. Output only goes to the given directory.
static class Export
{
    static IEnumerable<UObject> Objects(IFileProvider provider, IEnumerable<string> paths)
    {
        foreach (var path in paths.Where(p => p.EndsWith(".uasset") || p.EndsWith(".umap")))
        {
            IEnumerable<UObject> exports;
            try { exports = provider.LoadPackage(path).GetExports().ToList(); }
            catch (Exception e) { Console.Error.WriteLine($"FAIL {path}: {e.Message}"); continue; }
            foreach (var o in exports) yield return o;
        }
    }

    // Meshes -> .glb, textures -> .png, using CUE4Parse-Conversion.
    public static int Session(IFileProvider provider, IEnumerable<string> paths, string outDir, bool meshes)
    {
        if (!meshes)
        {
            // PF_BC7 (and the other formats CUE4Parse hands to Detex) need its native library: the copy that is a
            // resource of CUE4Parse-Conversion.dll, written beside the executable once. Nothing is downloaded.
            var detex = Path.Combine(AppContext.BaseDirectory, CUE4Parse_Conversion.Textures.BC.DetexHelper.DLL_NAME);
            if (CUE4Parse_Conversion.Textures.BC.DetexHelper.LoadDll(detex)) CUE4Parse_Conversion.Textures.BC.DetexHelper.Initialize(detex);
            else Console.Error.WriteLine("Detex.dll not available: PF_BC7 textures will fail");
        }
        var session = new ExportSession();
        int n = 0;
        foreach (var o in Objects(provider, paths))
        {
            if (meshes ? o is USkeletalMesh or UStaticMesh : o is UTexture) { session.Add(o); n++; }
        }
        var opts = new ExportOptions(meshFormat: EMeshFormat.Gltf2, exportMaterials: false, textureFormat: ETextureFormat.Png);
        var results = session.RunAsync(outDir, opts).GetAwaiter().GetResult();
        int ok = 0;
        foreach (var r in results)
        {
            if (r.Success) ok++;
            else Console.Error.WriteLine($"FAIL {r.ObjectPath}: {r.Error?.Message}");
        }
        Console.Error.WriteLine($"queued {n}, exported {ok}, failed {results.Count - ok}");
        return 0;
    }

    // 2D textures as cooked -> .mvt: the block-compressed (or G8) mips the game uploads, byte for byte (the runtime uploads
    // them through the S3TC / RGTC extensions; the .png of `tex` stays the fallback), and the uncompressed B8G8R8A8 ones
    // (the lightmaps and shadow maps of Scooby's Mansion and Trophy's E.D.G.E.) with each pixel's B and R swapped, as
    // R8G8B8A8 (code 9: the runtime uploads them as RGBA8, the game's own mips). Other pixel formats are skipped.
    // Layout (little endian): "MVT1", u32 format (1 DXT1, 3 DXT3, 5 DXT5, 4 BC4, 6 BC5, 8 G8, 9 RGBA8), u32 mip count,
    // then per mip u32 width, u32 height, u32 byte length, and after the table the mips' bytes in order. A mip's width
    // and height are the texture's own (1 at the smallest), its bytes whole 4 x 4 blocks (G8: one byte a pixel, RGBA8:
    // four, rows packed).
    public static int TexRaw(IFileProvider provider, IEnumerable<string> paths, string outDir)
    {
        int ok = 0, skip = 0;
        var skipped = new SortedDictionary<string, int>();
        foreach (var o in Objects(provider, paths))
        {
            if (o is not UTexture2D tex) continue;
            int code = tex.Format.ToString() switch { "PF_DXT1" => 1, "PF_DXT3" => 3, "PF_DXT5" => 5, "PF_BC4" => 4, "PF_BC5" => 6, "PF_G8" => 8, "PF_B8G8R8A8" => 9, _ => 0 };
            var mips = tex.PlatformData.Mips;
            if (code == 0 || mips.Length == 0 || mips.Any(m => m.BulkData?.Data == null))
            {
                skip++;
                skipped[tex.Format.ToString()] = skipped.GetValueOrDefault(tex.Format.ToString()) + 1;
                continue;
            }
            int bpb = code is 1 or 4 ? 8 : 16;
            int w0 = tex.PlatformData.SizeX, h0 = tex.PlatformData.SizeY;
            var rel = tex.GetPathName();
            // A sub-object texture (a landscape's heightmaps and weightmaps, "<pkg>.<world>:PersistentLevel.<actor>.<name>")
            // goes in "<pkg>/PersistentLevel/<actor>/<name>", where `tex` writes its .png.
            int colon = rel.IndexOf(':');
            if (colon >= 0) rel = rel[..rel.LastIndexOf('.', colon)] + "/" + rel[(colon + 1)..].Replace('.', '/') + ".";
            rel = rel[..rel.LastIndexOf('.')];
            // A texture that is not its package's own asset (a map's lightmaps in its _BuiltData package) goes in a
            // folder named after the package, where `tex` writes its .png.
            // (Names compare without case, as the engine's do: ATK-Sniper-V0's texture is named ATK-Sniper-v0.)
            if (!string.Equals(tex.Name, rel[(rel.LastIndexOf('/') + 1)..], StringComparison.OrdinalIgnoreCase)) rel += "/" + tex.Name;
            var dst = Path.Combine(outDir, rel.Replace('/', Path.DirectorySeparatorChar) + ".mvt");
            Directory.CreateDirectory(Path.GetDirectoryName(dst)!);
            using var w = new BinaryWriter(File.Create(dst));
            w.Write(Encoding.ASCII.GetBytes("MVT1"));
            w.Write(code);
            w.Write(mips.Length);
            var sizes = new int[mips.Length];
            for (int i = 0; i < mips.Length; i++)
            {
                int mw = Math.Max(1, w0 >> i), mh = Math.Max(1, h0 >> i);
                sizes[i] = code == 8 ? mw * mh : code == 9 ? mw * mh * 4 : ((mw + 3) / 4) * ((mh + 3) / 4) * bpb;
                if (mips[i].BulkData!.Data!.Length < sizes[i]) throw new Exception($"{rel}: mip {i} has {mips[i].BulkData!.Data!.Length} bytes, {sizes[i]} expected");
                w.Write(mw); w.Write(mh); w.Write(sizes[i]);
            }
            for (int i = 0; i < mips.Length; i++)
            {
                var data = mips[i].BulkData!.Data!;
                if (code == 9)
                {
                    // B, G, R, A -> R, G, B, A (a copy: the bulk data stays as loaded)
                    data = data[..sizes[i]];
                    for (int k = 0; k < data.Length; k += 4) (data[k], data[k + 2]) = (data[k + 2], data[k]);
                }
                w.Write(data, 0, sizes[i]);
            }
            ok++;
        }
        Console.Error.WriteLine($"textures {ok}, skipped {skip} ({string.Join(", ", skipped.Select(k => k.Key + " " + k.Value))})");
        return 0;
    }

    // Static mesh LOD 0 render buffers as cooked (UE space, cm): positions, the packed TangentX / TangentZ words as
    // stored (signed bytes x, y, z, w; CUE4Parse XORs them with 0x80808080 on load for UE 4.20+, undone here), the UV
    // channels, the index buffer and the sections. The glTF writer drops TangentZ.W (it always writes 1).
    public static int StaticMeshBuffers(IFileProvider provider, IEnumerable<string> paths, string outDir)
    {
        int ok = 0;
        foreach (var o in Objects(provider, paths))
        {
            if (o is not UStaticMesh sm || sm.RenderData?.LODs is not { Length: > 0 } lods) continue;
            var lod = lods[0];
            var vb = lod.VertexBuffer!;
            if (vb.UseHighPrecisionTangentBasis) throw new Exception(sm.GetPathName() + ": high precision tangents");
            var pos = lod.PositionVertexBuffer!.Verts;
            var ib = lod.IndexBuffer!;
            var index = ib.Buffer.Select(i => (uint)i).ToArray();
            var meta = new
            {
                path = sm.GetPathName(),
                count = pos.Length,
                numTexCoords = vb.NumTexCoords,
                fullPrecisionUVs = vb.UseFullPrecisionUVs,
                pos = pos.SelectMany(p => new[] { p.X, p.Y, p.Z }).ToArray(),
                tx = vb.UV.Select(u => u.Normal[0].Data ^ 0x80808080u).ToArray(),
                tz = vb.UV.Select(u => u.Normal[2].Data ^ 0x80808080u).ToArray(),
                uv = Enumerable.Range(0, vb.NumTexCoords).Select(c => vb.UV.SelectMany(u => new[] { u.UV[c].U, u.UV[c].V }).ToArray()).ToArray(),
                // R, G, B, A bytes per vertex; empty for a mesh without a colour buffer
                color = (lod.ColorVertexBuffer?.Data ?? []).SelectMany(c => new int[] { c.R, c.G, c.B, c.A }).ToArray(),
                index,
                sections = lod.Sections.Select(x => new { x.MaterialIndex, x.FirstIndex, x.NumTriangles, x.MinVertexIndex, x.MaxVertexIndex }).ToArray(),
            };
            var rel = sm.GetPathName();
            rel = rel[..rel.LastIndexOf('.')];
            var dst = Path.Combine(outDir, rel.Replace('/', Path.DirectorySeparatorChar) + ".json");
            Directory.CreateDirectory(Path.GetDirectoryName(dst)!);
            File.WriteAllText(dst, JsonConvert.SerializeObject(meta), new UTF8Encoding(false));
            ok++;
        }
        Console.Error.WriteLine($"static meshes {ok}");
        return 0;
    }

    // Animation sequences -> .mva (glTF space: Y up, metres, same conversion as the glTF writer).
    // Layout: "MVA1", u32 json length, json (utf8, padded to 4), float32 key data.
    public static int Anims(IFileProvider provider, IEnumerable<string> paths, string outDir)
    {
        int ok = 0, fail = 0;
        foreach (var o in Objects(provider, paths))
        {
            if (o is not UAnimSequence seq) continue;
            try
            {
                Write(seq, outDir);
                ok++;
            }
            catch (Exception e)
            {
                fail++;
                Console.Error.WriteLine($"FAIL {seq.GetPathName()}: {e.GetType().Name}: {e.Message}");
            }
        }
        Console.Error.WriteLine($"anims ok={ok} fail={fail}");
        return 0;
    }

    // Animation sequences' cooked bone key streams as the build holds them -> .mvk beside the .mva.
    // Layout: "MVK1", u32 json length, json (utf8, padded to 4), FUECompressedAnimData.CompressedByteStream.
    // json: numFrames (CompressedNumberOfFrames), length, interpolation, keyFormat and the three sequence-wide
    // formats, tracks (the bone name of each compressed track), offsets (CompressedTrackOffsets) and scaleOffsets
    // (CompressedScaleOffsets, with its strip size). Read by content/tests/anim_oracle.ts.
    public static int AnimKeys(IFileProvider provider, IEnumerable<string> paths, string outDir)
    {
        int ok = 0, skip = 0;
        foreach (var o in Objects(provider, paths))
        {
            if (o is not UAnimSequence seq) continue;
            if (seq.CompressedDataStructure is not FUECompressedAnimData cd || seq.Skeleton == null || !seq.Skeleton.TryLoad<USkeleton>(out var skeleton))
            {
                skip++;
                Console.Error.WriteLine($"SKIP {seq.GetPathName()}: {seq.CompressedDataStructure?.GetType().Name ?? "no compressed data"}");
                continue;
            }
            var info = skeleton.ReferenceSkeleton.FinalRefBoneInfo;
            var meta = new
            {
                name = seq.Name,
                numFrames = cd.CompressedNumberOfFrames,
                length = seq.SequenceLength,
                interpolation = seq.Interpolation.ToString(),
                keyFormat = cd.KeyEncodingFormat.ToString(),
                rFormat = cd.RotationCompressionFormat.ToString(),
                tFormat = cd.TranslationCompressionFormat.ToString(),
                sFormat = cd.ScaleCompressionFormat.ToString(),
                tracks = seq.CompressedTrackToSkeletonMapTable.Select(m => m.BoneTreeIndex >= 0 && m.BoneTreeIndex < info.Length ? info[m.BoneTreeIndex].Name.Text : "#" + m.BoneTreeIndex).ToArray(),
                offsets = cd.CompressedTrackOffsets,
                scaleOffsets = cd.CompressedScaleOffsets.OffsetData,
                scaleStrip = cd.CompressedScaleOffsets.StripSize,
            };
            var json = Encoding.UTF8.GetBytes(JsonConvert.SerializeObject(meta));
            var pad = (4 - json.Length % 4) % 4;
            var rel = seq.GetPathName();
            rel = rel[..rel.LastIndexOf('.')];
            var dst = Path.Combine(outDir, rel.Replace('/', Path.DirectorySeparatorChar) + ".mvk");
            Directory.CreateDirectory(Path.GetDirectoryName(dst)!);
            using var w = new BinaryWriter(File.Create(dst));
            w.Write(Encoding.ASCII.GetBytes("MVK1"));
            w.Write(json.Length + pad);
            w.Write(json);
            for (int i = 0; i < pad; i++) w.Write((byte)' ');
            w.Write(cd.CompressedByteStream);
            ok++;
        }
        Console.Error.WriteLine($"animkeys ok={ok} skip={skip}");
        return 0;
    }

    static FVector G(FVector v) => new(v.X, v.Z, v.Y);
    static FQuat G(FQuat q) => new(q.X, q.Z, q.Y, -q.W);

    static T? TryOr<T>(Func<T> f, Func<Exception, bool> when) where T : class
    {
        try { return f(); }
        catch (Exception e) when (when(e)) { return null; }
    }

    static void Write(UAnimSequence seq, string outDir)
    {
        if (seq.Skeleton == null || !seq.Skeleton.TryLoad<USkeleton>(out var skeleton))
            throw new Exception("no skeleton");
        // An additive sequence is exported as base + delta (CUE4Parse's ConvertAdditive: the base is RefPoseSeq at
        // RefFrameIndex). Where that throws (Speaker_Hit_Anim_DamageState1 / 2 of M009: IndexOutOfRange, the base frame
        // past a track's keys or past the base's frames) or CUE4_OWN_ADDITIVE is set, the delta is converted as a plain
        // sequence and the base composed here the same way (delta x base, base + delta, base x (1 + delta)), the base
        // frame clamped to the base's last; a delta component with no keys is the additive identity.
        var additive = seq.AdditiveAnimType != EAdditiveAnimationType.AAT_None;
        var own = additive && Environment.GetEnvironmentVariable("CUE4_OWN_ADDITIVE") != null;
        var set = own ? null : TryOr(() => skeleton.ConvertAnims(seq), e => additive && e is IndexOutOfRangeException);
        var baseSeq = set?.Sequences[0]; // (only its type: the converted sequence's)
        baseSeq = null;
        int baseNf = 1, baseFrame = 0;
        if (set == null)
        {
            if (seq.AdditiveAnimType != EAdditiveAnimationType.AAT_LocalSpaceBase || seq.RefPoseType != EAdditiveBasePoseType.ABPT_AnimFrame || seq.RefPoseSeq == null || !seq.RefPoseSeq.TryLoad<UAnimSequence>(out var refSeq))
                throw new Exception("additive base " + seq.AdditiveAnimType + " " + seq.RefPoseType);
            var type = seq.AdditiveAnimType;
            seq.AdditiveAnimType = EAdditiveAnimationType.AAT_None;
            try { set = skeleton.ConvertAnims(seq); }
            finally { seq.AdditiveAnimType = type; }
            baseSeq = skeleton.ConvertAnims(refSeq).Sequences[0];
            baseSeq.RetargetTracks(skeleton);
            baseNf = Math.Max(1, baseSeq.NumFrames);
            baseFrame = Math.Clamp(seq.RefFrameIndex, 0, baseNf - 1);
            Console.Error.WriteLine($"NOTE {seq.Name}: additive base composed here ({refSeq.Name} frame {baseFrame} of {baseNf}, RefFrameIndex {seq.RefFrameIndex})");
        }
        var cs = set.Sequences[0];
        cs.RetargetTracks(skeleton);
        var refSkel = skeleton.ReferenceSkeleton;
        var nf = Math.Max(1, cs.NumFrames);
        var data = new List<float>();
        var bones = new List<object>();

        for (int b = 0; b < cs.Tracks.Count; b++)
        {
            var track = cs.Tracks[b];
            var refPose = refSkel.FinalRefBonePose[b];
            var rots = new FQuat[nf]; var poss = new FVector[nf]; var scls = new FVector[nf];
            FQuat bq = refPose.Rotation; FVector bp = refPose.Translation; FVector bs = refPose.Scale3D;
            if (baseSeq != null && baseSeq.Tracks[b].HasKeys()) baseSeq.Tracks[b].GetBoneTransform(baseFrame, baseNf, ref bq, ref bp, ref bs);
            for (int f = 0; f < nf; f++)
            {
                FQuat q = refPose.Rotation; FVector p = refPose.Translation; FVector s = refPose.Scale3D;
                if (baseSeq != null)
                {
                    FQuat dq = FQuat.Identity; FVector dp = FVector.ZeroVector; FVector ds = FVector.ZeroVector;
                    if (track.HasKeys()) track.GetBoneTransform(f, nf, ref dq, ref dp, ref ds);
                    if (track.KeyQuat.Length == 0) dq = FQuat.Identity;
                    if (track.KeyPos.Length == 0) dp = FVector.ZeroVector;
                    if (track.KeyScale.Length == 0) ds = FVector.ZeroVector;
                    q = dq * bq; p = bp + dp; s = new FVector(bs.X * (1 + ds.X), bs.Y * (1 + ds.Y), bs.Z * (1 + ds.Z));
                }
                else if (track.HasKeys()) track.GetBoneTransform(f, nf, ref q, ref p, ref s);
                // exact: FQuat.Normalize uses a one-step fast inverse square root (length 0.998307)
                var ql = MathF.Sqrt(q.X * q.X + q.Y * q.Y + q.Z * q.Z + q.W * q.W);
                if (ql > 1e-8f) q = new FQuat(q.X / ql, q.Y / ql, q.Z / ql, q.W / ql);
                rots[f] = G(q); poss[f] = G(p) * 0.01f; scls[f] = G(s);
            }
            int r = Put(data, rots.Select(q => new[] { q.X, q.Y, q.Z, q.W }).ToArray());
            int t = Put(data, poss.Select(v => new[] { v.X, v.Y, v.Z }).ToArray());
            int sc = Put(data, scls.Select(v => new[] { v.X, v.Y, v.Z }).ToArray());
            bones.Add(new { name = refSkel.FinalRefBoneInfo[b].Name.Text, hasTrack = seq.FindTrackForBoneIndex(b) >= 0, r, t, s = sc });
        }

        var meta = new
        {
            name = seq.Name,
            path = seq.GetPathName(),
            skeleton = skeleton.GetPathName(),
            numFrames = nf,
            length = seq.SequenceLength,
            rateScale = seq.RateScale,
            additive = seq.AdditiveAnimType.ToString(),
            rootMotion = seq.GetOrDefault<bool>("bEnableRootMotion"),
            rootMotionLock = seq.GetOrDefault<ERootMotionRootLock>("RootMotionRootLock").ToString(),
            curves = seq.CompressedCurveData?.FloatCurves?.Select(c => new
            {
                name = c.CurveName.Text,
                keys = c.FloatCurve.Keys.Select(k => new[] { k.Time, k.Value }).ToArray()
            }).ToArray(),
            bones,
        };
        var json = Encoding.UTF8.GetBytes(JsonConvert.SerializeObject(meta));
        var pad = (4 - json.Length % 4) % 4;

        var rel = seq.GetPathName();
        rel = rel[..rel.LastIndexOf('.')];
        var dst = Path.Combine(outDir, rel.Replace('/', Path.DirectorySeparatorChar) + ".mva");
        Directory.CreateDirectory(Path.GetDirectoryName(dst)!);
        using var w = new BinaryWriter(File.Create(dst));
        w.Write(Encoding.ASCII.GetBytes("MVA1"));
        w.Write(json.Length + pad);
        w.Write(json);
        for (int i = 0; i < pad; i++) w.Write((byte)' ');
        foreach (var f in data) w.Write(f);
    }

    // Stores keys; a track whose keys are all identical is stored once. Returns "offset" in floats,
    // encoded as offset*2 + (constant ? 1 : 0) so the runtime knows the stride.
    static int Put(List<float> data, float[][] keys)
    {
        bool constant = keys.All(k => k.Zip(keys[0]).All(p => Math.Abs(p.First - p.Second) < 1e-6f));
        int off = data.Count;
        if (constant) data.AddRange(keys[0]);
        else foreach (var k in keys) data.AddRange(k);
        return off * 2 + (constant ? 1 : 0);
    }
}
