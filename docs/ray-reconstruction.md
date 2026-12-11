# DLSS Ray Reconstruction: findings and plan

Status: phase 1 (analysis). Nothing of it ships yet.

## What Ray Reconstruction needs

DLSS Ray Reconstruction (NGX feature `nvngx_dlssd.dll`, "DLSS-D") replaces a game's ray tracing
denoisers and its upscaler at once: it takes the frame's lit colour with the ray-traced noise
still in it, and guide buffers (depth, motion vectors, normals, roughness, diffuse albedo,
specular albedo; optionally specular hit distance and specular motion vectors). It only runs on
GeForce RTX cards. Clancy already drives DLSS Super Resolution (`clancy-gpu/src/dlss.rs`) with
colour, depth and motion vectors; Ray Reconstruction is the same NGX path with a different feature
and more inputs.

## The game's ray tracing (from its shaders' names)

`clancy.exe shader-info H:\title-xbox --disasm`: 64 of the 26,762 programs trace rays (BVH
instructions). The title names every program, so each effect and its denoiser can be told apart:

| Effect | Tracing programs | Its denoiser |
| --- | --- | --- |
| Specular reflections | `sr_tracing:CS_RaytraceVBuffer_*`, `CS_RaytraceShadows_*` (8) | `sr_denoising` (27): `CS_TemporalResolve*`, `CS_SpatialFilter*`, `CS_BilateralBlur*`, `CS_VarianceFilter`, `CS_UpdateHistory`, `CS_Upscale*` (reflections are traced below full size and upscaled) |
| Diffuse GI (screen probes) | `indirect_diffuse_lighting:CS_ScreenProbes_TraceRays_*`, `CS_DeferredGather_*`, `CS_PPR_Raytrace` (13) | `CS_SVGF_Temporal`, `CS_SVGF_Atrous`, `CS_ScreenProbes_TemporalResolve*`, `CS_ScreenProbes_RadianceSpatialFilter` |
| Irradiance cache | `indirect_light_probes:*GatherVBuffer*`, `CS_IrradianceCache_ShadowTrace*` (8) | none per pixel (a probe cache) |
| Sun shadows | `rtdirectionalshadows:CS_RTShadowTrace*` (25) | `CS_DenoiseSpatial`, `CS_DenoiseSpatialSeparableX/Y` |
| Other lights' shadows | `shadowmask:CS_TraceShadowRays_*` (7) | `CS_DenoiseShadowMask*` |
| Also | `deferred_tiled:CS_LaserLightShadowRaytracing`, `GpuParticleCollision` | |

## Plan

1. **Reflections first.** They have their own denoiser group, and they are where Ray
   Reconstruction gains most. With it on: the `sr_denoising` passes are skipped (by program hash,
   as `clancy-shader`'s rules by hash already pick programs), the traced reflection goes to the
   reflection target the game composites (upscaled to it the plain way), and the composed frame
   reaches Ray Reconstruction in place of DLSS Super Resolution.
2. **Guide buffers.** Find, with the pass recorder (`CLANCY_RECORD`, `clancy-gpu/src/passrec.rs`),
   which of the G-buffer targets the lighting passes (`deferred_tiled`) read hold normals,
   roughness, base colour and metalness; specular albedo is made from them by a small compute
   pass of ours (the usual split-sum approximation). Depth and motion vectors are the ones DLSS
   already gets.
3. **GI and shadows later**, if reflections work: SVGF and the shadow denoisers are the same idea
   with more passes.
4. **Switch and testing.** Off by default; on only on RTX cards. This machine (AMD) can do phases
   1 and 2 and check that skipping the denoiser and routing the signal is right; Ray
   Reconstruction itself can only be seen on an RTX card: a test-channel build for players with one.

## Open questions

- Resolution of the traced reflections and of the `sr_denoising` outputs; where the reflection is
  composited (which pass reads `CS_Upscale*`'s output).
- The G-buffer layout (which target holds what, encodings).
- Whether the frame's colour before the game's temporal anti-aliasing / upscaler is reachable at
  the point DLSS SR takes it now (Ray Reconstruction wants it before any temporal filter).
