# KBVEPostShader

Stylized post-process for a **Breath of the Wild / Studio Ghibli** look: a watercolor wash, cel banding and ink outlines, on meshes tagged in the custom stencil. Runs as chained RDG passes from a `FSceneViewExtension`, gated by CVars, off by default.

## Pipeline

After the tonemapper, on display-space scene color:

1. **Structure tensor** (`KBVEPostStructureTensor.usf`): RGB Sobel to a local flow direction and anisotropy, which orient the wash.
2. **Anisotropic Kuwahara** (`KBVEPostKuwahara.usf`): eight sectors over a flow-oriented ellipse, blended over the original by `WatercolorStrength`.
3. **Composite** (`KBVEPostComposite.usf`): the stencil mask, luma-Sobel ink outlines taken from the unwashed image, cel banding with hue preserved, then saturation and brightness.

Passes 1 and 2 are skipped when `Radius` or `WatercolorStrength` is 0. Scene captures, reflection captures and views below SM5 (mobile, web) are left alone.

## Tagging meshes

Set **Project Settings → Rendering → Custom Depth-Stencil Pass** to _Enabled with Stencil_, turn on **Render CustomDepth Pass** on the mesh, and give it a stencil value:

| Stencil | Result                        |
| ------- | ----------------------------- |
| `0`     | Untouched                     |
| `2`     | Ink outlines only, no banding |
| other   | The whole effect              |

## CVars

| CVar                            | Default | Purpose                                                   |
| ------------------------------- | ------- | --------------------------------------------------------- |
| `r.KBVEPost.Enable`             | `0`     | Master on/off.                                            |
| `r.KBVEPost.Mask`               | `1`     | `1` styles tagged meshes only, `0` the whole screen.      |
| `r.KBVEPost.Radius`             | `3`     | Kuwahara sample radius, 0–16. Cost grows with its square. |
| `r.KBVEPost.WatercolorStrength` | `0.3`   | Blend from the original to the wash, 0–1.                 |
| `r.KBVEPost.Bands`              | `4`     | Cel luminance bands.                                      |
| `r.KBVEPost.BandSoftness`       | `0.3`   | Softness of band transitions (0 is a hard toon step).     |
| `r.KBVEPost.DetailRecover`      | `6`     | Keeps high-gradient detail out of the bands.              |
| `r.KBVEPost.EdgeStrength`       | `3.0`   | Ink outline darkening.                                    |
| `r.KBVEPost.EdgeThreshold`      | `0.4`   | Sobel threshold; higher keeps silhouettes only.           |
| `r.KBVEPost.Saturation`         | `1.25`  | Output saturation.                                        |
| `r.KBVEPost.Brightness`         | `1.05`  | Output brightness lift.                                   |
| `r.KBVEPost.Debug`              | `0`     | Tint tagged pixels red, to check the mask.                |

All but `Debug` have a project default under **Project Settings → KBVE → KBVE Post Shader** (`UKBVEPostShaderSettings`), saved in `DefaultEngine.ini`. The console and the command line override it.

## License

[Sustainable Use License](https://kbve.com/legal/sul/) — see [LICENSE](LICENSE). Commercial use is under the [KBVE Enterprise License](https://kbve.com/legal/enterprise/).
