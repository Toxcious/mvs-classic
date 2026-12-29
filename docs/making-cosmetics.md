# Making a cosmetic

[Modding guide](mods.md) · [Test your pak](#test-it) · [What can change](mods.md#what-a-cosmetic-mod-can-change)

For your first project, replace one portrait with a drawing you made. When you switch the mod
off, the original portrait should come back. Other players keep their own portraits.

**If you already have an Open Beta pak**, skip to [testing](#test-it). To make one from scratch you
need your copy of the Open Beta, an image editor, and tools that can cook and pack Unreal Engine 4.26
assets for Windows. The launcher installs finished paks. It cannot convert a drawing into a pak.

## Find the original portrait

1. Pick a fighter, skin and screen. Take a screenshot for comparison. The icon in a grid and the
   large portrait beside it can use different assets. A live 3D preview needs a different approach.
2. In your Open Beta asset viewer, find the texture and check the preview against your screenshot.
   Record the package path, asset name, dimensions, transparency and texture settings.
3. For an asset under `/Game/`, replace that prefix with `MultiVersus/Content/` to get its location
   inside the pak. If the viewer shows `Portrait.Portrait`, the part after the dot is the object name.
   The example below uses **made-up names**. Use the actual path you found.

| Where | Example |
| --- | --- |
| Viewer | `/Game/UI/Example/Portrait.Portrait` |
| Unreal project | `Content/UI/Example/Portrait.uasset` |
| Inside the pak, including its mount point | `MultiVersus/Content/UI/Example/Portrait.uasset` |

If you have the [source and developer setup](development.md), you can also search the local file
list from the repository root in PowerShell. Replace `Portrait` with part of the name. A matching
name is a clue. Check the picture before you commit to a path.

```powershell
cargo run --release -p mvs-import --bin mvs-import -- ls MultiVersus/Content/ | Select-String -SimpleMatch 'Portrait'
```

## Prepare the replacement

1. Make your drawing the same size as the original. Keep transparent areas transparent. For a first
   test, use a colour or shape you can recognise immediately.
2. In a separate UE 4.26 project, recreate the folders under `Content`. Import your image as a
   texture with the original asset name. Match its colour space, compression and mip settings.
3. **Cook for Windows.** Cooking converts editor assets into the files the game reads. Make sure
   the texture is included in the cook even if no map in your project uses it. Find its output in
   the project's `Saved/Cooked` folder. Check the timestamp after each change.
4. Use your Open Beta pak builder to map those cooked files to the original location. Include the
   replacement's `.uasset` and any matching `.uexp` and `.ubulk` the cook produced. Leave out the
   rest of the project. Build a single `.pak` and inspect its file list.

A common mistake is leaving your Unreal project name in the path. After combining the pak's mount
point and the file name, the path must match the original. A ZIP of PNGs or a renamed ZIP won't work.

## Test it

1. Exit the game. Open **Mods** in the launcher. Drop your pak onto the window. On the
   **Cosmetics** tab, turn on **Use cosmetic mods** and check your pak. Temporarily
   turn off other mods for that portrait.
2. Press **Play**. Look at the same fighter, skin and screen. Check the edges of the picture on
   both light and dark backgrounds.
3. Exit, turn off just your pak, then press **Play** again. Compare with your original screenshot.

| What happened | What to check |
| --- | --- |
| The launcher rejected the pak | Verify the Open Beta format and try listing the pak with your packer. The 2024 game's files use a different format. |
| No change | Check the asset, the full path and [load order](mods.md#the-order-of-cosmetic-mods). A lower mod wins a conflict. |
| White image or missing pieces | Check the [launcher warnings](mods.md#when-a-file-of-a-cosmetic-mod-does-not-work) and look for missing cooked files. |
| Solid box around the art | Check the alpha channel in the image and the cooked texture. |

## Share it

Distribute just your replacement pak, on its own or inside a ZIP. Give it a distinct file name.
Tell players which skin and screen to check and include a preview. Test the final download in the
launcher. Share only material you made or have permission to distribute. Leave the beta files out.
