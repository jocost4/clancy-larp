# Shader cache and updates

Why a first start after an update can translate every shader again, which releases did it, and
how the key is meant to work from now on.

## What is cached

- **Translations** (`clancy-gpu/src/shader_cache.rs`): each console shader container translated
  to DXIL, keyed by the container's own hash and by the translator's key, `build()`.
- **Pipelines** (`clancy-gpu/src/pipeline/blobs.rs`): each host pipeline's compiled blob, keyed by
  everything its description holds, the translated code included. A translation that comes out
  byte for byte the same finds its pipeline again; the driver refuses blobs of another driver
  version (a driver update compiles them again whatever Clancy does).

## The problem: the key is the translator's source text

`build()` hashes the full text of every translator source (`clancy_shader::sources()`, over 30
files) and of `shader_cache.rs` itself, plus the host's settings and switches. Any edit to any of
those files, even one that changes no translation (a comment, a new `pub mod` line, code behind a
switch that is off), gives every one of the game's ~6,000 shaders a new key: every player
translates them all again at the first start after the update. Files in `SCOPED_*`
(`clancy-shader/src/lib.rs`) only key the programs that use them, and `aux_sources()` none.

Pipelines already compiled are usually reused afterwards (same translated code, same blob), so
the cost is mostly processor time; it still reads to players as "everything loads again".

| Release | Translator key changed | Why |
| --- | --- | --- |
| 1.7.2 | no | |
| 1.7.3 | yes, needed | the makeup fix changed `lower.rs` |
| 1.7.4 | no | |
| 1.7.5 | yes, not needed | opacity micromaps added lines to `emit/mod.rs` and `shader_cache.rs` that change no translation with them off; the launcher's first-start notice (`play::SHADERS`) was not raised, so players were not told |

## The plan (1.7.6)

1. **A translator version instead of the source text.** The key takes `emit::key::EPOCH` and the
   `REVISIONS` of the code paths the host takes (`clancy-shader/src/emit/key.rs`, which came from
   larp-amd but was never wired up), raised by hand only when what the translator makes changes.
2. **A release check that makes the version safe.** A tool translates a corpus of the game's
   shader containers (collected from our runs' caches) with the previous release and with the
   new build, per host profile (AMD wave32/wave64, NVIDIA, the switches that change output), and
   compares the output. If any program's translation changed and neither `EPOCH` nor a revision
   in effect there was raised, it refuses: the release cannot ship a stale key. It writes the
   manifest the key checks (`translation-manifest.txt`); a build whose manifest is not for its own
   sources keys on the source text as today, so an unchecked change never serves an old
   translation.
3. **`shader_cache.rs` out of the key.** Its entries' encoding gets a `FORMAT` constant raised when
   the encoding changes.
4. **The first-start notice follows the key.** The launcher shows it when the translator version it
   ships differs from the one of the last start, instead of a constant raised by hand.

With this, an update that does not change any translation (1.7.4, 1.7.5) keeps the whole cache,
and one that does (1.7.3) translates again only on the hosts and paths it changed.

## Release checklist until then

- Before a release, `git diff --name-only <last tag> -- crates/clancy-shader/src crates/clancy-gpu/src/shader_cache.rs`:
  anything outside tests means every player translates again. Avoid it in a release that does not
  need it; when it is needed, raise `play::SHADERS` so the launcher says so, and say it in the notes.
