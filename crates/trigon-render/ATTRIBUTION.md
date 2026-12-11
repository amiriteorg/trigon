# trigon-render: sources

Trigon's renderer was written for Trigon (first on its SolidCraft branch `trigon/pathtracer`, by the same authors, MIT OR Apache-2.0) and moved here. It is original code written from published descriptions of standard methods; no renderer's source was read or copied.

## Methods

`crates/trigon-render` (Rust and `pathtrace.wgsl`) is original code written from published
descriptions of standard methods; no renderer's source was read or copied (in particular no
GPL code). The methods and their sources:

- Binned SAH hierarchy build: I. Wald, "On fast Construction of SAH-based Bounding Volume
  Hierarchies", IEEE Symposium on Interactive Ray Tracing, 2007; cost model after
  J. D. MacDonald and K. S. Booth, "Heuristics for ray tracing using space subdivision", 1990.
- Ray/triangle test: T. Möller and B. Trumbore, "Fast, Minimum Storage Ray/Triangle
  Intersection", Journal of Graphics Tools 2(1), 1997. Conservative slab distance after
  M. Pharr, W. Jakob and G. Humphreys, *Physically Based Rendering*, 3rd edition, §3.9.2.
- Surface response: SolidCraft's own opaque BRDF (docs/render-surface.md), with the GGX
  distribution of B. Walter, S. Marschner, H. Li and K. Torrance, "Microfacet Models for
  Refraction through Rough Surfaces", EGSR 2007.
- Visible-normal sampling: E. Heitz, "Sampling the GGX Distribution of Visible Normals",
  JCGT 7(4), 2018.
- Multiple importance sampling (power heuristic): E. Veach and L. Guibas, "Optimally Combining
  Sampling Techniques for Monte Carlo Rendering", SIGGRAPH 1995. Russian roulette: J. Arvo and
  D. Kirk, "Particle Transport and Image Synthesis", SIGGRAPH 1990.
- Environment importance sampling (piecewise-constant 2D distribution): *Physically Based
  Rendering*, 3rd edition, §13.6.7 and §14.2.4.
- Orthonormal basis: T. Duff et al., "Building an Orthonormal Basis, Revisited", JCGT 6(1), 2017.
- Random numbers: M. Jarzynski and M. Olano, "Hash Functions for GPU Rendering", JCGT 9(3),
  2020; M. E. O'Neill, "PCG: A Family of Simple Fast Space-Efficient Statistically Good
  Algorithms for Random Number Generation", 2014.
- Tone curve: K. Narkowicz, "ACES Filmic Tone Mapping Curve" (2016), a rational fit of the
  ACES reference rendering transform; sRGB encoding per IEC 61966-2-1.
- Denoiser (`denoise.rs`): H. Dammertz, D. Sewtz, J. Hanika and H. P. A. Lensch,
  "Edge-Avoiding À-Trous Wavelet Transform for fast Global Illumination Filtering", HPG 2010
  (B3-spline à-trous passes with normal and colour edge stopping), filtering the lighting with
  the first-hit albedo divided out, a common practice since; the tolerances are SolidCraft's.
- Glass (`transmission`): a dielectric interface that reflects or refracts by the exact
  unpolarised Fresnel equations (e.g. *Physically Based Rendering*, 3rd edition, §8.2.1), about
  a GGX microfacet normal for rough glass after B. Walter, S. Marschner, H. Li and K. Torrance,
  "Microfacet Models for Refraction through Rough Surfaces", EGSR 2007 (sampled with Heitz's
  visible normals; the per-sample weight is simplified, which loses a few percent on rough
  glass, measured by the furnace test). Shadows through glass are tinted straight lines (no
  caustics).
- Clearcoat: a clear layer (index 1.5) whose Schlick-Fresnel reflection is added to the base,
  which is dimmed by what the layer reflects (a common energy-conserving simplification
  without inner reflections).
