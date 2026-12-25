# Assets, caches, and disk use

This page explains how `r-object` resolves and downloads Roblox assets, caches GPU textures, shares files across checkouts, and prevents disk usage from growing unbounded. For how local files on disk are stamped and invalidated across memory, disk, and shared caches, see [local-files.md](local-files.md).

Relevant code lives in `crates/r-object-assets` (content URIs, HTTP downloads, disk cache, content store, Roblox install detection, Open Cloud API keys, cookies and broker auth), `crates/r-object-image`, and `crates/r-object/src/render/texels.rs` (GPU texture preparation).

Throughout this page, `<state dir>` refers to the active [state directory](building.md#standalone-commands-and-state) (`<checkout>/.cache` for source builds).

## Downloads and built-in content

Assets are downloaded from Roblox on first use and cached under `<state dir>/assets`. Before rendering a still or video, `r-object` prefetches missing scene assets concurrently via Roblox's `assetdelivery` batch endpoint (for example, fetching 615 assets for a 19.7k-part map in ~4 s instead of ~40 s sequentially).

Built-in textures, skies, and avatar meshes are read at run time from your own Roblox installation (Studio first, falling back to Player), and `r-object` ships no copy of any. Pass `--offline` to disable network access and use cached files only.

- **No Roblox install:** `r-object` draws art of its own for studs and the other surface types, pre-2022 Plastic's grain, the pre-2022 tile maps' index, the Organic pattern's noise, the classic head, R6 limbs and their clothing, the legacy effects' particles and an `ImageHandleAdornment`'s default image (`render::own_art`). Other `rbxasset://` files cannot be read, and each one says so (`no Roblox Studio or Player install found to read it from`); `R_OBJECT_ROBLOX_CONTENT` can name a Roblox `content` folder instead.
- **Old avatar meshes:** places still carry `rbxasset://fonts/head.mesh`, `fonts/torso.mesh` and the four limbs, which Roblox no longer installs. A Roblox client (0.747) draws a part with one of them exactly as with the file Roblox now installs (`avatar/heads/head.mesh`, `avatar/meshes/torso.mesh`, ...), so `r-object` reads that file. Other built-in files Roblox has removed (old gear meshes and textures) are not found, and the render lists them as missing.

### Using a Windows install from WSL

For the Linux build in WSL, pass your Windows local app data path into the session. In PowerShell, add `LOCALAPPDATA/up` to [WSLENV](https://learn.microsoft.com/en-us/windows/wsl/filesystems#share-environment-variables-between-windows-and-wsl-with-wslenv) before starting WSL. This keeps the setting in the current shell and asks WSL to translate the path on the way in.

```powershell
$env:WSLENV = (@($env:WSLENV, 'LOCALAPPDATA/up') | Where-Object { $_ }) -join ':'
wsl.exe
```

In a session with `WSL_DISTRO_NAME` or `WSL_INTEROP`, r-object uses `LOCALAPPDATA` or, if unset or empty, `USERPROFILE` plus `AppData/Local`. It accepts a standard profile such as `C:\Users\<name>` or `/mnt/c/Users/<name>` on a default drive mount. It checks only that profile's `AppData/Local/Roblox/Versions`, choosing the newest Studio with content, then the newest Player. It never searches for other profiles. Automatic lookup skips symbolic links.

For a custom mount, a redirected profile or a session without these variables, set `R_OBJECT_ROBLOX_CONTENT` in Linux to the absolute path of your Roblox `content` folder. The library's `AssetConfig::studio_content` takes priority over that variable. If either override is selected but points to a missing folder, discovery stops. With no usable install, the usual missing-content behavior above applies.

### Refused assets

When Roblox refuses an asset, `r-object` records it as missing with the reason returned by `assetdelivery`:

- **Permanent refusals** (`HTTP 403, rejected by Roblox moderation`, `archived by its creator`, `not yet reviewed by Roblox moderation`): refused for all accounts and places. Studio draws nothing for these assets, and `r-object` matches that behavior.
- **Authorization failures** (`not authorized for this account`, `authentication required`): require an [Open Cloud API key](#open-cloud-api-key), or an [account](#using-an-account) that has access.

### Which credential is tried

`r-object` asks for every asset without a credential first. Only when Roblox refuses it (401, 403 or 409, the permanent refusals above included) does it try a credential, in this order, until one gets the asset:

1. An [Open Cloud API key](#open-cloud-api-key), when one is set: it is the narrower credential.
2. Only with `ROBLOX_ASSET_DELIVERY_USE_COOKIE=1`, [an account](#using-an-account): an [account broker](#account-broker)'s token when broker credentials are found, else the `.ROBLOSECURITY` cookie.

A refusal is remembered for a day once a credential was tried too; `--refresh` asks again.

### What that means in practice

Roblox no longer gives many public assets to a request without a credential: as of December 2026, most meshes and every union in Creator Store models, classic clothing images, the default dynamic head and avatar body meshes answer `HTTP 401, authentication required`.

- **Nothing set up (the default):** `r-object` asks as nobody. Public assets that Roblox still serves to everyone draw; the rest are listed as missing, and one line says how many need a credential and what to set.
- **An Open Cloud API key set:** it is tried for each asset Roblox refused.
- **A cookie or broker set, the switch off:** it is not used, and the line says so.
- **An asset the key or account may not have** (`HTTP 403, not authorized for this account`): Roblox gives it only to the accounts its creator allows. Models taken from the Creator Store since 2026 often carry meshes only the account that took them can download.

The render's `summary.json` holds that line as `stats.account` (and the command line prints it after the missing assets); it names the source used (`env ROBLOSECURITY`), never a value.

### Using an account

`ROBLOX_ASSET_DELIVERY_USE_COOKIE=1` lets `r-object` use a Roblox account: the `.ROBLOSECURITY` cookie from `ROBLOX_ASSET_DELIVERY_COOKIE`, `ROBLOSECURITY` or the env files, or an [account broker](#account-broker). It is off by default, only the exact value `1` turns it on, and it is read from the environment alone, so a cookie left in a `.env` file does not turn itself on. r-interface reads the same variable, so one setting covers both tools.

A cookie gives full access to its account. `r-object` says once that it is using one. An [Open Cloud API key](#open-cloud-api-key) is the better choice wherever it is enough: it can only read assets, and you can revoke it.

`r-object` does not read the account signed in to Roblox Studio or to a browser. Earlier versions could, with `R_OBJECT_STUDIO_COOKIE=1`; that setting does nothing now, and a line says so when it is still set.

### Open Cloud API key

With an [Open Cloud API key](https://create.roblox.com/docs/cloud/auth/api-keys) that has the `legacy-asset:manage` scope, `r-object` downloads the assets the key's owner can access, without a cookie. Lookup order:

1. The `ROBLOX_ASSET_DELIVERY_API_KEY` environment variable.
2. A `ROBLOX_ASSET_DELIVERY_API_KEY=<key>` line in the env files the cookie is read from: the file named by `R_OBJECT_COOKIE_ENV`, then a source checkout's `.env`.

A Rust program that embeds `r-object-assets` can hand over a key it holds instead: `Assets::with_api_key(config, ApiKey::new(value))`. The key then need not be in the environment, where every child process would inherit it, and neither source above is looked in.

A value that is not a usable header value (whitespace, `;`, `,`, `"`) is skipped. `r-object` reports where the key came from or why a source was skipped, never the key itself.

How the key is used:
- It is sent only as the `x-api-key` header, only over HTTPS to `https://apis.roblox.com/asset-delivery-api/v1/assetId/{id}` (or `.../version/{n}` for a versioned asset), and only after the request without a credential was refused.
- Redirects are followed without the header. The asset bytes come from the returned CDN URL without it.
- That route has no batch endpoint, so the prefetch uses the key one asset at a time: a batch without a credential first, then the key for each asset that batch refused, then a batch with the account's credential (if any) for what the key could not get.
- Roblox documents a limit of 1000 requests a minute per key owner. `r-object` paces its requests by the `x-ratelimit-remaining` and `x-ratelimit-reset` response headers, and on `HTTP 429` holds back every request with the key until `Retry-After` (or the window's reset) before retrying, never longer than a minute at a time.
- Child processes `r-object` starts (ffmpeg, Studio, r-interface, r-engine) do not inherit `ROBLOX_ASSET_DELIVERY_API_KEY`. `r-object`'s own render service does, since it downloads for its callers. r-interface and r-engine are still given the env files' paths, as for the cookie.

### Account broker

When a team shares a single Roblox account for private assets, an account broker lets you keep the `.ROBLOSECURITY` cookie off developer machines. The broker holds the Roblox session and proxies asset requests using per-user bearer tokens.

With `ROBLOX_ASSET_DELIVERY_USE_COOKIE=1`, `r-object` uses broker credentials when it finds them, and then ignores any local cookie. Lookup order:

1. `ROBLOX_BROKER_TOKEN` and `ROBLOX_BROKER_URL` environment variables.
2. JSON file at `ROBLOX_BROKER_CREDENTIALS`, defaulting to `~/.config/roblox-broker/credentials.json` (`%USERPROFILE%\.config\roblox-broker\credentials.json` on Windows):
   ```json
   { "url": "https://...", "token": "..." }
   ```
   (Extra keys are ignored.)

The broker URL must use `https://`, or `http://` targeting `127.0.0.1` or `localhost` (e.g., an SSH tunnel). `r-object` rejects any other URL as unusable and does not fall back to a cookie.

**Broker protocol:**
- `r-object` only sends requests to the broker after an unauthenticated Roblox request fails.
- Requests targeting `https://assetdelivery.roblox.com/<path>?<query>` are sent to `<url>/rbx/assetdelivery.roblox.com/<path>?<query>` with `Authorization: Bearer <token>`, preserving the HTTP method, body, and `Content-Type`, and omitting cookies and CSRF tokens (the broker handles Roblox CSRF challenges).
- `r-object` proxies `GET /v1/assetId/{id}[/version/{n}]` (with query parameters) and `POST /v1/assets/batch`. The actual asset bytes are downloaded directly from the returned CDN URL without sending the bearer token.
- The broker must forward Roblox's HTTP status and response body as-is. If the broker itself rejects a request, it must include an `X-Broker-Error: <code>` header and a JSON body `{ "error", "message" }`. `r-object` surfaces that message (e.g., `account broker: the shared account is signed out (HTTP 503)`) without caching it as a Roblox refusal. `HTTP 429` responses with `Retry-After` are retried after waiting.

## Texture caches and streaming

- **Images and meshes:** Every image and mesh is drawn from the file that was uploaded, as `assetdelivery` sends it: an image at most 1024 x 1024, a mesh with the levels of detail its file holds. `r-object` makes the smaller levels of an image itself (color by a box filter in linear light, a material's colour map by a 1-3-3-1 average, as Roblox's pictures show it) and compresses it for the GPU.
- **Mipmaps of image files:** A local color image (Roblox content or `file://`) gets the mip chain a Roblox client builds for an image file it loads: averaged on the stored values, the colour under transparent texels included as it is, pairs rounded half up, and a side of odd length halved by a two-tap filter (`r_object_image::generate_mips_client`). Minified, such textures stay as bright as the client draws them: thin lines on transparent texels are within a few percent of the client's brightness at 1 to 16 texels a pixel.
- **Prepared GPU textures:** Decoded GPU-ready textures are cached in `<state dir>/textures/<code>` (4 GB LRU budget by default; override with `R_OBJECT_TEXTURE_FILES_MB`) so uploads require a single read and copy per mip level. `<code>` is a hash of the texture-decoding code and locked dependencies (`render/texels.rs`, `r-object-image`), so builds whose texture code differs never share cache files, and a rebuild that leaves that code alone keeps the cache.
- **Mip residency:** Material maps stream only from the finest mip level that the current camera views sample, and the visual output is unchanged. Viewing a large place from a distance, for example, reads ~100 MB instead of 1.46 GB. Set `R_OBJECT_RESIDENCY=off` to load full mip chains. For static-camera videos, feedback is gathered once for visible parts and remaining parts load in full.

## Disk use and shared storage

Renders, Studio captures, and downloaded assets can accumulate tens of gigabytes. The sections below cover what `r-object` does to keep disk use down.

### Shared content store

By default, checkouts, builds, and state directories on the same machine share downloads (`assets/`), prepared textures (`textures/<code>/`), GUI images (`guis/<r-interface build>-<code>/`), refusal records, Vulkan pipeline caches, and GPU selection through a user-level content store (see [building.md](building.md) for default path; set `R_OBJECT_STORE=<dir>` to relocate or `R_OBJECT_STORE=0` to disable).

- When a state directory needs a file, it hard-links it from the store (validating asset metadata/size or texture/GUI headers) or from another state directory registered in `state-dirs.txt`. New downloads and prepared files are published back to the store via atomic rename.
- Eviction is LRU with a default limit of 4096 MB (`R_OBJECT_STORE_MB`), checked at most once per hour.
- Sharing cuts cold startup: a fresh clone's first 4K map clip, for example, drops from 49–89 s to 4.4–4.8 s.
- To link downloads from another tool's cache directory without moving them into the store, set `R_OBJECT_SHARED_STATE_DIRS=<dir>;<dir>`.

### Output and capture deduplication

- **Calibration images:** Calibration runs only write `studio.png` and `r-object.png` by default. `diff.png` and `side-by-side.png` are generated only when `R_OBJECT_DIFF_IMAGES=1` (always enabled for `r-object compare`), or on demand with `python tools/analysis/side_by_side.py <experiment or dir>`.
- **Keeping snapshots:** `python tools/keep.py <tag> [filter]` saves `r-object.png` and `background.png` as hard links named `<tag>.png` / `<tag>-background.png`, which take zero extra disk space until overwritten.
- **Unchanged writes:** Rewriting a file with identical bytes updates its timestamp without rewriting disk blocks, so its hard links stay intact. Fast PNG outputs use adaptive row filtering (23–37% smaller than the Up filter for ~1 ms extra per image).
- **Cleanup (`r-object clean`):** Deduplicates identical files within each category (`out/` PNGs, downloaded assets including shared state dirs, Studio captures, and decoded material packs; never linking captures against `out/`). Files written in the last 10 minutes are left alone, and so is a file that changes while the command runs: copies are compared byte for byte as they are linked. Flags:
  - `--dry-run`: report savings without changing files.
  - `--older-than <days>`: delete `diff.png` and `side-by-side.png` under `out/` older than `<days>`.
  - `--out <dir>`: target a different output directory.

> [!WARNING]
> Files under `out/` and `<state dir>` may be hard-linked under multiple paths. `r-object` always replaces files atomically via rename so other links stay untouched. If you overwrite files manually, remove the target first (e.g., `cp --remove-destination`) rather than writing in place, or you will mutate every hard link.
