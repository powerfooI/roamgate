# Third-Party Notices

Roamgate includes or renders assets from third-party projects. Those assets
remain under their original licenses and are not relicensed by the project
MIT license.

## Roamgate artwork

The Roamgate bird, wordmark, icons, and social images were supplied by the
project owner. They are not Herdr's official logo. The small application marks
are resized exports of that artwork, displayed on a warm-white background.

## Nerd Fonts

`web/src/assets/herdr-nerd-symbols.woff2` is a glyph-only derivative of
[Nerd Fonts](https://github.com/ryanoasis/nerd-fonts). Nerd Fonts combines
glyph sources under several licenses; the bundled font remains subject to the
upstream licensing terms documented in
[`LICENSES/NERD-FONTS.txt`](./LICENSES/NERD-FONTS.txt) and the upstream
[license audit](https://github.com/ryanoasis/nerd-fonts/blob/master/license-audit.md).

## Lobe Icons

Agent brand icons imported from `@lobehub/icons-static-svg` are provided by
[Lobe Icons](https://github.com/lobehub/lobe-icons), Copyright (c) 2023
LobeHub, under the MIT License. See
[`LICENSES/LOBE-ICONS.txt`](./LICENSES/LOBE-ICONS.txt).

## Pi

The static Ranger model catalog in
`crates/roamgate-assistant/src/native/catalog.json` includes model metadata
from [pi-ai 1.5.2](https://github.com/earendil-works/pi/tree/v1.5.2/packages/ai)
under the [MIT License](./LICENSES/PI.txt). Model requests run in Rust.

`web/src/assets/pi-logo.svg` is adapted from the
[Pi press kit](https://pi.dev/press-kit), which publishes its assets under the
MIT License. See [`LICENSES/PI.txt`](./LICENSES/PI.txt).

The website's screenshots show these icons as the application draws them; the
deployed site includes their notices in `site/assets/agent-icons-LICENSE.txt`.

## clauth

Parts of `crates/roamgate-accounts` (how an account directory shares the
user's Claude Code configuration, and which `.claude.json` keys belong to
one account) are adapted from [clauth](https://github.com/uwuclxdy/clauth),
Copyright (c) 2026 cloudy, under the MIT License. See
[`LICENSES/CLAUTH.txt`](./LICENSES/CLAUTH.txt); the adapted source files
name their origin.

## Trademarks

Herdr, Pi, Codex, Claude, Gemini, Kimi, Grok, and other product names and logos
are trademarks of their respective owners. Their appearance identifies
compatible tools and does not imply endorsement of Roamgate.

JavaScript dependencies retain the licenses declared by their respective
packages.
