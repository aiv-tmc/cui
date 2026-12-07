# CUI resource system

## Design boundary

The resource module is a metadata and lifecycle layer, not an asset loader.
CUI core must remain independent from filesystem APIs, HTTP clients, image/font
decoders, Wayland and GPU APIs. A platform host owns those operations and
communicates completion back to the registry.

## Request lifecycle

1. The app asks `ResourceRegistry::request::<Image/Font/Icon/Texture/Vector>`
   for a `ResourceDescriptor`.
2. The returned `ResourceRequest` includes a typed handle and `should_load`.
   Only the first request for a kind + descriptor key sets `should_load`.
   Capture the current token with `registry.generation(handle)` before scheduling
   the task; retries return a new token from `begin_reload(handle)`.
3. The host schedules asynchronous loading, decoding and (if applicable) GPU
   upload. The app can render a placeholder while the state is `Pending`. Before
   expensive stages, a worker can call `is_generation_current(handle, token)`;
   it returns `false` when a retry superseded the task, the resource is no longer
   pending, or the handle was released.
4. The host records the attempt generation returned by `begin_reload(handle)`
   (the initial request starts at generation 1), then calls
   `mark_ready_for_generation` or `mark_failed_for_generation` with that token.
   A completion from an older generation returns `false` and cannot overwrite
   the current state. The simpler `mark_ready` / `mark_failed` methods remain
   available for hosts that serialize all attempts themselves.
5. Each owner releases its lease. When the final reference is released, the
   registry removes the entry and returns `true`; the host may reclaim its
   decoded or GPU-side allocation.

## Cache identity

A cache key consists of resource kind and the complete descriptor:

- `source`: opaque host-resolvable URI or path;
- `mime_type`: optional format hint;
- `variant.scale_milli`: density in thousandths (1000 = 1x);
- `variant.color_scheme`: Any, Light, Dark or HighContrast.

This keeps 1x and 2x images, light/dark icon assets, and different resource
categories separate. The host may apply additional internal cache keys for
color profile, GPU device, decode options or target format without changing
CUI's public identity contract.

## Ownership rules

A successful `request` creates one lease. A deduplicated request creates an
additional lease on the existing entry. Every owner must call `release` once.
`release` returns `false` while other leases remain and `true` when the entry
was evicted. Resource IDs are allocated with wraparound while skipping IDs that are still live, so the counter boundary cannot overwrite an existing entry. Each allocation also receives a private incarnation token. Handles include this token in equality and hashing, and every registry operation validates it; therefore, a copied handle from an evicted resource cannot accidentally address a later resource that reuses the same numeric ID. The existing `id()` accessor remains available for diagnostics, but applications should retain and pass the complete handle rather than reconstructing one from its numeric ID. Handles are identifiers, not owning smart pointers; they do not
automatically release themselves on drop. This explicit rule makes lifecycle
behavior deterministic across app runtimes and renderer threads.

## Error handling

Invalid or empty sources and invalid density scales are rejected when building
descriptors. Unknown handles and kind mismatches are reported rather than
silently creating entries. Host load failures are represented as `Failed`. A retry should call `begin_reload`, retain its returned generation token in the asynchronous task, and use the token-aware completion methods. If a task is cancelled or superseded, its eventual callback is harmless: stale generations are ignored. Generation values wrap while reserving zero.

## Current limitations

The registry does not store resource bytes, decoded pixels, font faces or GPU
objects. Generation tokens prevent stale completion races but do not forcibly cancel I/O; workers can poll `is_generation_current` between stages and the host remains responsible for cancelling underlying I/O and scheduling. It is not internally synchronized; the host should serialize access
or wrap it in its chosen synchronization strategy. The host can use `ResourceTaskQueue<T>` to order typed load tickets by Critical, High, Normal or Low priority. The queue is bounded, preserves FIFO ordering within each priority, supports cancellation and reprioritization before dispatch, and exposes `peek`/`contains` for inspection. It does not execute work or forcibly cancel a task after `pop`; the host must validate its ticket before expensive stages and before committing results. Memory budgets, decoded-resource eviction and GPU fences remain host responsibilities.


## Diagnostics

`ResourceRegistry::stats()` returns a `ResourceStats` snapshot with total resources, pending/ready/failed counts, per-kind counts, and aggregate reference count. It reports CUI metadata only; decoded pixels, font faces and GPU allocations remain owned by the host renderer.


### Typed load tickets (1.5.0)

For worker handoff, use `load_token(handle)` to capture the current attempt as a single `ResourceLoadToken<T>`. Workers can poll `is_load_token_current(ticket)` between expensive stages. Completion uses `complete_load(ticket, revision)` or `fail_load(ticket, message)`; stale tickets return `false` without changing the registry. A retry through `begin_reload` invalidates all tickets from the previous generation. The registry remains host-serialized and does not create threads or perform I/O itself.


### Host-side task scheduling (1.6.0)

`resource_queue::ResourceTaskQueue<T>` provides a bounded priority queue for typed `ResourceLoadToken<T>` values. It orders Critical, High, Normal, then Low work, preserving FIFO order inside each priority. `enqueue` returns a queue-local task ID; `cancel` removes work only while it is still queued, and `pop` transfers execution responsibility to the host.

The queue is intentionally not an executor: it creates no threads, performs no I/O, and owns no decoded or GPU memory. Before decoding and again before committing a result, hosts should validate the ticket with `ResourceRegistry::is_load_token_current`; this is how superseded retries and released handles are rejected.

```rust
use cui_core::resource_queue::{ResourcePriority, ResourceTaskQueue};

let mut queue = ResourceTaskQueue::new(128);
let ticket = registry.load_token(image_handle)?;
let task_id = queue.enqueue(ticket, ResourcePriority::High)?;
// A host worker takes the next task with queue.pop().
// If it has not started yet, queue.cancel(task_id) removes it.
```


### Host-side task scheduling (1.6.0–1.7.0)

Create `ResourceTaskQueue<T>` with an explicit capacity and enqueue tickets returned by `ResourceRegistry::load_token`. Use `reprioritize` when visible UI demand changes (for example, a newly visible image can be promoted to High). `peek` and `contains` inspect queued work; `pop` transfers responsibility to the host executor. Cancellation after dispatch is cooperative and must be implemented by the host.


## Batch dispatch (1.8)

Hosts with worker pools can call `pop_batch(limit)` to obtain up to `limit` queued tickets in priority/FIFO order. A zero limit returns an empty vector. The method only transfers scheduling metadata; execution, cancellation after dispatch, and resource commits remain host responsibilities.
