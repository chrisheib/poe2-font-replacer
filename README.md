# poe2-font

Prepare a replacement Path of Exile 2 UI bundle using the game's bundled
Kanit typeface instead of Fontin. An experimental mode also replaces Kanit's
regular font asset with a user-supplied TrueType font. The Kanit UI patch and
a prototype font-asset replacement were visually tested on patch 0.5.2 on
NixOS with Proton; the integrated font-asset mode has not yet been tested
in-game. Neither modifies the executable, and this repository contains no
game assets.

<img width="2560" height="1440" alt="image" src="https://github.com/user-attachments/assets/28194b8f-aa9c-4dcc-9ac2-a0c895ddfd53" />


**Risk:** This modifies a game asset. Grinding Gear Games has
[stated that modifying game files breaches its terms](https://www.pathofexile.com/forum/view-thread/3450227);
using it may put your account at risk. Proceed at your own discretion.
The tool is unofficial and is not affiliated with Grinding Gear Games.

The tool reads your local `Bundles2/_.index.bin` and UI bundle. It replaces
63 Fontin definitions with Kanit, keeps the XML length unchanged, and checks
that the generated bundle decompresses correctly.
If the game changes its asset layout or font definitions, preparation may fail;
only the specific 0.5.2 bundle used for testing has been verified. Successful
decompression alone does not guarantee a later game version will load it.

## Build

Requires Rust 1.88 or newer. On NixOS:

```sh
nix-shell --run 'cargo build --release'
```

Or use `cargo build --release` in a working Rust environment. The executable
is `target/release/poe2-font`, unless your Cargo target directory is configured
elsewhere.

## Automatic installation

Close the game and ensure Steam is not updating it. **The tool does not check
either condition.** Run it without arguments:

```sh
./target/release/poe2-font
```

It searches the standard Linux and Flatpak Steam directories, `XDG_DATA_HOME`,
and the libraries listed in their `steamapps/libraryfolders.vdf` files. If
multiple installations are found, it stops rather than choosing one; use the
manual mode below. Unsupported or already-modified bundles may be rejected.
If the UI appears to already use Kanit but has no automatic backup, the tool
reports this without changing the game or claiming it verified the old patch.

The original bundle and a copy of the patched bundle are saved next to the
game's `ui.bundle.bin`, with suffixes `.poe2-font-original` and
`.poe2-font-patched`. The tool refuses to overwrite a different existing backup
and rechecks the input before replacing it. Re-running it on its own patch is a
no-op. A Steam update may replace the patch; move the old backup pair to a safe
place before applying the tool to a new version.

### Roll back an automatic installation

Close the game and ensure Steam is not updating it. Set `BUNDLE` to the UI
bundle path printed by the tool's bundles directory, then run:

```sh
BUNDLE="/path/to/Path of Exile 2/Bundles2/Folders/metadata/ui.bundle.bin"
if cmp -s -- "$BUNDLE.poe2-font-patched" "$BUNDLE"; then
  cp -- "$BUNDLE.poe2-font-original" "$BUNDLE"
else
  echo "Bundle has changed; refusing to restore an outdated backup." >&2
fi
```

Never restore an old backup over an updated game. If the files no longer
match, use Steam's file verification to restore the current official files;
verification can also replace other modified game files.

## Manual preparation and installation

Close the game and ensure Steam is not updating it. Use a fresh work directory
for every game version so that the original backup and prepared bundle belong
to the same installation. Replace the example path below with your own:

```sh
BUNDLES="$HOME/.local/share/Steam/steamapps/common/Path of Exile 2/Bundles2"
WORK="$HOME/poe2-font-work"
BUNDLE="$BUNDLES/Folders/metadata/ui.bundle.bin"
BACKUP="$WORK/ui.original.bundle.bin"
PATCHED="$WORK/ui.kanit.bundle.bin"
mkdir -p "$WORK"
```

First, back up the original bundle without overwriting an existing backup.
If the comparison fails, stop and choose a new work directory.

```sh
cp --no-clobber -- "$BUNDLE" "$BACKUP"
cmp -- "$BACKUP" "$BUNDLE"
```

Run this from the project directory. Preparation only writes `PATCHED`, not
your game installation:

```sh
./target/release/poe2-font "$BUNDLES" "$PATCHED"
```

The experimental `--font FAMILY` option changes only the UI font name. A font
installed in Proton is not necessarily available to the game: in our test,
`--font "Courier New"` fell back to another font and rendered spaces incorrectly.
Use the bundled-font mode below to reproduce the successful replacement test.

If preparation fails, do not install an existing output; investigate the
error and use a new output path. On success, check that the original bundle
has not changed since the backup, then install the newly prepared file:

```sh
if cmp -s -- "$BACKUP" "$BUNDLE"; then
  cp -- "$PATCHED" "$BUNDLE"
else
  echo "Bundle changed since backup; not installing." >&2
fi
```

Keep both work files for rollback. Steam updates or file verification can
replace the patched bundle.

### Roll back a manual installation

Close the game. With the variables above still set, restore the backup only if
the current bundle still matches the prepared bundle:

```sh
if cmp -s -- "$PATCHED" "$BUNDLE"; then
  cp -- "$BACKUP" "$BUNDLE"
else
  echo "Bundle has changed; refusing to restore an outdated backup." >&2
fi
```

Never restore an old backup over an updated game. If the files no longer
match, use Steam's file verification to restore the current official files;
verification can also replace other modified game files.

## Experimental bundled-font replacement

This mode prepares a replacement for `Kanit-Regular.ttf` in the game's font
bundle; it does not install it or change the UI bundle. First install the Kanit
UI patch above. Only regular text is replaced; bold and italic continue to use
the bundled Kanit styles. Other game text using Kanit regular may also change.

Use a regular single-face TrueType `.ttf` file that you are allowed to modify
for this purpose. The tool renames its internal family to Kanit and preserves
other font tables. It rejects signed fonts, collections, missing space glyphs,
and fonts too large for the existing asset slot. Font size, glyph coverage,
licensing and game compatibility vary; a successfully prepared bundle is not
proof that a font will work in-game. The tested Courier New file was Proton's
Wine-provided font, not Microsoft's font.

Close the game and ensure Steam is not updating it. Use the `BUNDLES` and
`WORK` variables from manual preparation above and select your font:

```sh
FONT="/path/to/regular-font.ttf"
FONT_BUNDLE="$BUNDLES/Folders/art/2dart/installer.bundle.bin"
FONT_BACKUP="$WORK/installer.before-font.bundle.bin"
FONT_PATCHED="$WORK/installer.custom-font.bundle.bin"
cp --no-clobber -- "$FONT_BUNDLE" "$FONT_BACKUP"
cmp -- "$FONT_BACKUP" "$FONT_BUNDLE"
./target/release/poe2-font --font-file "$FONT" "$BUNDLES" "$FONT_PATCHED"
```

The backup captures whatever is currently installed, which might already be
modified. If either comparison or preparation fails, stop and do not install
an existing output. After a successful preparation:

```sh
if cmp -s -- "$FONT_BACKUP" "$FONT_BUNDLE"; then
  cp -- "$FONT_PATCHED" "$FONT_BUNDLE"
else
  echo "Font bundle changed since backup; not installing." >&2
fi
```

To undo the font replacement, close the game and check that Steam is not
updating it. Restore the backup only if the installed bundle still matches the
prepared file:

```sh
if cmp -s -- "$FONT_PATCHED" "$FONT_BUNDLE"; then
  cp -- "$FONT_BACKUP" "$FONT_BUNDLE"
else
  echo "Font bundle changed; refusing to restore an outdated backup." >&2
fi
```

This rollback does not change the separate UI bundle. Never restore an old
backup over an updated game; use Steam file verification instead.

## License and attribution

AGPL-3.0-only; see [LICENSE](LICENSE). The bundle, index and hash readers
in `src/bundle.rs`, `src/index.rs`, and `src/hash.rs` are from
[openPOE2](https://github.com/LakoMoor/openPOE2), revision
`b0a31a34dac7a207ca997f0d972fd90047a41b9a`, also AGPL-3.0-only. This
project uses the `oozextract` crate for Oodle decompression.
