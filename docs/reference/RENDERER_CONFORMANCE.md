# CUI renderer conformance

Every renderer used by a Colibry application must implement the same ordered `DrawList` semantics. A backend may batch compatible operations internally, but it must preserve painter order for overlapping commands.

## Draw-list validation

`DrawList::validate` checks finite geometry, non-negative rectangle dimensions, finite text positions/sizes and balanced clip scopes. Backends should reject invalid lists before allocating GPU resources. The WGPU backend performs this validation automatically and returns `GpuRendererError::InvalidDrawList` with the offending command index or clip-stack error.

## Clip stack

- The initial clip is the complete target surface.
- `ClipPush { rect }` pushes the intersection of `rect` and the current clip.
- `ClipPop` restores the previous clip. A defensive backend must never pop the root surface clip.
- Rectangles use logical coordinates in CUI. A platform adapter converts every clip rectangle to the same physical coordinate space as other draw commands before rendering.
- Shapes, glyph coverage, raster images, video surfaces, shadows and future effects must all obey the active clip.
- Empty intersections draw nothing until their matching pop.

CUI's layout engine emits balanced clip scopes around the content rectangle of each container. It also computes effective hit rectangles using the same ancestor intersections, so a clipped widget cannot be clicked outside its visible area.

## Alpha and ordering

Renderers must preserve command order, multiply source alpha by command opacity, and composite using the backend's documented alpha convention. The software renderer currently outputs opaque RGBA frames after compositing over its default dark background.

## Coordinate and lifecycle rules

- Geometry is expressed in logical pixels until the platform adapter performs a single scale conversion.
- A renderer must not query global display state; the host supplies target size and scale.
- GPU resources belong to the renderer/platform layer, not the CUI core.
- Surface loss, resize and device reset are platform lifecycle events. A backend should recreate transient resources without changing application state.

## Conformance tests

A backend should test at least: nested clips, empty clip intersections, text clipped at each edge, image cropping under clips, alpha composition, stable painter order, resize, and surface recreation. The CUI software renderer includes a baseline nested-clip test; GPU and compositor backends must add equivalent tests before being selected as production defaults.

## WGPU backend status (0.6)

`cui-render-wgpu` currently supports `RoundedRect` and nested `ClipPush` / `ClipPop` using a GPU pipeline and scissor rectangles. Rectangle vertices are uploaded in one transient frame buffer; consecutive commands sharing a scissor are submitted in one draw call. Rounded rectangle edges use analytic fragment coverage for antialiasing. It reports text, image and video commands in `RenderReport::unsupported_commands`; these commands are not rendered by this backend yet. Do not select this backend for an application that requires those command types until glyph-atlas and texture support land. The host owns the WGPU instance, target/surface lifecycle, frame acquisition and presentation.

## Material surfaces (1.0.1)

`MaterialRect` is part of the renderer-neutral draw contract. The software backend implements `Grain` and `FrostedGlass` with deterministic seeded noise, alpha tinting and a bounded backdrop blur. Blur radius is a hint and quality is backend-specific. The current WGPU backend counts `MaterialRect` in `unsupported_commands`; it must not be interpreted as GPU material support yet. A backend claiming full material conformance must implement both seeded grain and translucent tint, and should provide backdrop blur where its render graph supports intermediate textures.

### WGPU material support (1.1)

The WGPU backend renders `Material::Grain` and the tint/opacity/grain portion of
`Material::FrostedGlass` through a deterministic fragment-shader noise function.
The `blur_radius` hint is currently not applied by WGPU: backdrop blur requires
an intermediate scene texture and an explicit compositing pass. The software
renderer remains the reference implementation for actual backdrop blur.


## Material grain scale

`Material::Grain { scale, .. }` uses `scale` as the texture-cell size in logical pixels in both software and WGPU backends. Larger values produce broader, less frequent grain; smaller values produce finer grain. Values are clamped to a minimum of 0.25 to avoid unstable shader coordinates.


## Grain coordinate policy (1.1.3)

The WGPU material shader evaluates procedural grain in framebuffer coordinates. Neighboring material rectangles therefore share one continuous noise field rather than restarting an identical pattern at each rectangle origin. The software renderer uses its pixel-space raster coordinates for the same visual principle.


In the WGPU fragment stage, `@builtin(position)` is expressed in framebuffer-pixel coordinates. Grain must use that fragment-stage value rather than interpolated local rectangle coordinates or the vertex-stage clip-space value.
