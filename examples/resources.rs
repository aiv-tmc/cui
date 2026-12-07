//! Host-driven resource lifecycle example.
use cui::resource::{ColorScheme, Image, ResourceDescriptor, ResourceRegistry, ResourceVariant};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut registry = ResourceRegistry::new();
    let descriptor = ResourceDescriptor::new("asset://wallpapers/default")?
        .with_mime_type("image/webp")
        .with_variant(ResourceVariant::new(2.0, ColorScheme::Dark)?);

    let request = registry.request::<Image>(descriptor);
    let initial_generation = registry.generation(request.handle)?;
    if request.should_load {
        // The platform host queues decode/upload work here. CUI performs no I/O.
        // Capture this token in the task so a late callback from a superseded
        // attempt cannot overwrite a newer retry.
        println!("Host should load resource {}", request.handle.id());
    }

    // Simulate a retry before the first task has completed.
    let retry_generation = registry.begin_reload(request.handle)?;
    let stale_completion_applied = registry.mark_ready_for_generation(
        request.handle,
        initial_generation,
        1,
    )?;
    assert!(!stale_completion_applied);

    // Only the newest task is allowed to publish its decoded/uploaded result.
    registry.mark_ready_for_generation(request.handle, retry_generation, 2)?;
    println!("Resource state: {:?}", registry.state(request.handle)?);

    // A final release evicts registry metadata; host can reclaim its allocation.
    let evicted = registry.release(request.handle)?;
    println!("Evicted from registry: {evicted}");
    Ok(())
}
