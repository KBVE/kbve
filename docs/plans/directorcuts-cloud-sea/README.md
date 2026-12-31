---
audited: 2026-12-15
status: in-progress
issues: [49]
---

# DirectorCuts — Cloud Sea on the Horizon/Nubis Research

Tracked in #49. The game
and every file below live in the Azure DevOps repo `kbve/DirectorCuts`
(checked out at `~/azure/DirectorCuts`), not in this tree. Commit hashes are
from that repo. The issue was written on 2026-11-19. Most of its plan landed
there over the next two days, in some cases by a different route than the
issue proposed.

## What landed

| Issue item | State | Where |
| --- | --- | --- |
| Shimmer on fast turns / `VolumetricRenderTarget.Mode 1` A/B | Replaced by another fix. The volumetric deck shimmered at island silhouettes in every trace mode tried, so the deck became solid geometry: a Nanite mesh displaced from a baked height cache with the same shapes as `CloudSea.ush`. | `183d517` (`bMeshDeck`, `build_cloud_deck.py`, `clouds.Deck 0\|1`) |
| Edge flicker on what is still volumetric | Done. `UpsamplingMode 1`, a `StepFilter` that pre-averages density over the exact step, and `SampleMinCount 64`. Measured edge pixels changing per frame: 16 samples 0.58%, 64 samples 0.23%. | `b721c7e`, `2591473` |
| Two-lobe phase | Done as constants in both materials: `PhaseG2 -0.2`, `PhaseBlend 0.3`. Only `PhaseG` is a parameter on `ACloudSea`. | `build_cloud_material.py`, `build_cloud_deck.py` |
| `ConservativeDensity` | Done on the tower material (`DCCloud_TowersBound`: SDF bound plus coverage map, no noise lookups). | `CloudTower.ush`, `b721c7e` |
| Real volume instead of a heightfield | Done for the cumulus towers: a signed distance field baked from about 480 smooth-unioned spheres, with tileable 3D Voronoi billows. It has overhangs and side bulges. Soft broken patches form the low layer. Towers near the camera hand off to Local Fog Volumes. | `b721c7e`, `76fb2e9`, `8616fdf` |
| Cost | Horizon view 5.0 ms with the 64-sample minimum, against the issue's baseline of 4.7 ms. That is within the +2 ms budget. | `2591473` commit message |
| KBVEPerf `/exec` `+` decode | Merged in this repo. | !781 |

## What is left

1. **Beer-powder term** on the tower material only. The deck is now opaque and
   already has `DeckCavityDarken` and `DeckSubsurface`. Apply it as a
   density-dependent albedo scale, `1 - exp(-2·σ)`, behind a parameter on
   `ACloudSea`, so `clouds.Set` can A/B it.
2. **Expose `PhaseG2` / `PhaseBlend`** on `ACloudSea`, so the silver lining
   can be tuned live instead of by rebuilding the material.
3. **Curl-noise distortion** on the tower billow noise (`TowerNoiseBroad`,
   `TowerNoiseFine`) to get wispy edges. This is the Horizon erosion step.
   The `StepFilter` judges an octave by its undistorted wavelength, and a
   curl warp that stretches coordinates locally can push a kept octave below
   the step, so the warp can bring flicker back. Scale the filter's cutoff by
   the warp's stretch, or cap the warp amplitude, and re-measure edge flicker
   with `dc.Burst` against the 0.23% above.
4. **Stratocumulus top for the deck:** Kelvin–Helmholtz rolls and an
   open/closed cell pattern, baked into the height cache by
   `build_cloud_deck.py`. The deck is a baked mesh, so this costs nothing at
   runtime.
5. **Reference board.** The towers follow Jordan Walker's UE5 cumulus
   breakdown (cited in `b721c7e`). The unkai and stratocumulus-cell board
   the issue asks for has not been gathered.
6. **`ProfileGPU` at 1600x900** after items 1 and 3, compared against the
   5.0 ms above.

Each item needs the UE 5.9 editor (`Tools/ue.sh cloud-deck`,
`Tools/ue.sh cloud-shots`) and a GPU, so a session with the editor does them in
DirectorCuts, not here.

## Acceptance

- [x] Cost within +2 ms: 5.0 ms against the 4.7 ms baseline.
- [ ] No shimmer at island silhouettes on fast turns. The edge-flicker figure
  shows flicker went down, not that it is gone.
- [ ] Visually distinct 3D cloud forms.

The two open boxes need a visual check by the owner on the real game; no
measurement above settles them.
