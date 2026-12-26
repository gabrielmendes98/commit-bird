# Commit Bird brand guide

[Open the guide](index.html) to compare the two desktop palettes, download artwork or view a full-size sample of the Rust workspace. The guide runs offline. All lettering is outlined in the SVGs.

![Commit Bird mark](lockup.svg)

## Choosing artwork

- For the site header, use [the full-color logo](lockup-light.svg) on dark surfaces and [the plum logo](lockup.svg) on light surfaces. Keep the logo at least 144 px wide. Leave the height of a lowercase “e” clear on each side.
- For the name alone, use [plum](wordmark.svg) or [cream](wordmark-light.svg) lettering. The wordmark is a custom drawing. Use Segoe UI for interface text and Consolas for code on Windows.
- For the symbol alone, use [the bird](bird.svg) on plum or charcoal. The one-color versions in [plum](bird-mono.svg) and [cream](bird-mono-light.svg) use the wider wing gaps of the small drawing.
- At 16–24 logical pixels, use the small drawing even on high-density displays. The wider gaps and thicker tail preserve the silhouette. For larger sizes use the standard tile. Keep the bird facing right.

## Color

| Theme | Tile | Wings | Body | Workspace | Primary control |
| --- | --- | --- | --- | --- | --- |
| Light · [White](commit-bird-white.svg) | #FFFFFF | #D46B00 | #3F0248 | #FFFFFF | #560E61 |
| Dark · [Original](commit-bird.svg) | #3F0248 | #FFAD00 | #FFF2DC | #201B22 | #FFAD00 |

Original uses plum, amber and cream. Pair amber with dark lettering. On white, use plum for controls and deepen the wing color to maintain contrast.

## Exports

The three editable masters are [commit-bird.svg](commit-bird.svg), [commit-bird-small.svg](commit-bird-small.svg) and [wordmark.svg](wordmark.svg). The generator builds the other SVGs, PNGs from 16 to 1024 px and Windows icons with nine resolutions. The square `tile-*` exports are for controls that apply their own corner mask. The desktop app embeds the images at compile time. The generator also copies the logo and tiles to `site/public` when that directory exists.

Keep the rounded background in both tile masters. The standalone `bird.svg` is derived from the full tile. It is shared by the desktop overlay and the web demonstration.

From the repository root, with Node.js and sharp available, compare the generated files with the tracked exports without writing them.

```sh
node brand/commit-bird/export.cjs --check
```

To refresh the exports after a master changes, run `node brand/commit-bird/export.cjs` and repeat the check. Inspect any changes to the site preview and installer icons. Use the same sharp version when comparing raster output.

For a standalone rebuild, install sharp locally with `npm install --prefix brand/commit-bird --no-save --package-lock=false sharp@0.35.6`. The site and Rust builds use the checked-in exports and do not need sharp.

Use `--shot P02 --out <filename.png>` with `COMMIT_BIRD_SHOT_THEME` set to `white` for [Light](screens/white.png) or `dark` for [Dark](screens/original.png). Use `--shot SET:appearance` for the [theme selector](screens/theme-settings.png). Auto follows the system. The older `icons/dark/` exports and `screens/dark.png` preserve the retired Graphite design. The [identity preview](identity.png) shows the wordmark, palette and icon sizes at 1160 px.
