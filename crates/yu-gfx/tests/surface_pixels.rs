use yu_gfx::HoldKind;
use yu_gfx::Pixels;
use yu_gfx::WeakPixels;
use yu_gfx::pixel_bytes_in;
use yu_gfx::pixel_holders_of;
use yu_gfx::pixel_registry;
use yu_gfx::surface::Texture;

fn rgba(fill: u8) -> Texture {
    Texture {
        width: 2,
        height: 2,
        rgba: [fill, fill, fill, 255].repeat(4),
    }
}

#[track_caller]
fn share_through(pixels: &Pixels) -> Pixels {
    pixels.share()
}

#[test]
fn every_share_is_attributed_to_its_call_site() {
    let next = line!() + 1;
    let pixels = Pixels::new(rgba(7));
    assert_eq!(pixels.strong_count(), 1);
    let shared_line = line!() + 1;
    let shared = pixels.share();
    assert_eq!(pixels.strong_count(), 2);
    let registry = pixel_registry();
    assert_eq!((registry.textures, registry.bytes), (1, 16));
    let sites: Vec<_> = registry.holders.iter().map(|h| (h.line, h.textures)).collect();
    assert_eq!(sites, vec![(next, 1), (shared_line, 1)]);
    drop(shared);
    assert_eq!(pixel_registry().holders.len(), 1, "a dropped share leaves its site");
    drop(pixels);
    let registry = pixel_registry();
    assert_eq!((registry.textures, registry.bytes, registry.holders.len()), (0, 0, 0));
}

#[test]
fn a_reused_address_never_inherits_the_previous_holders() {
    let first_line = line!() + 1;
    let first = Pixels::new(rgba(1));
    let address = first.as_ptr() as usize;
    drop(first);
    assert_eq!(pixel_registry().textures, 0, "the last drop removes the live entry");
    let second_line = line!() + 1;
    let second = Pixels::new(rgba(2));
    let holders: Vec<_> = pixel_holders_of(&second).iter().map(|h| h.line).collect();
    assert_eq!(holders, vec![second_line]);
    assert_ne!(second_line, first_line);
    if second.as_ptr() as usize == address {
        assert_eq!(pixel_registry().textures, 1, "a recycled address starts a fresh entry");
    }
}

#[test]
fn helpers_attribute_shares_to_their_caller() {
    let pixels = Pixels::new(rgba(3));
    let caller_line = line!() + 1;
    let shared = share_through(&pixels);
    let holders: Vec<_> = pixel_holders_of(&pixels).iter().map(|h| h.line).collect();
    assert_eq!(holders, vec![caller_line - 2, caller_line]);
    assert_eq!(shared.get().rgba, pixels.get().rgba);
}

#[test]
fn weak_handles_do_not_count_until_they_upgrade() {
    let pixels = Pixels::new(rgba(4));
    let weak: WeakPixels = pixels.weak();
    assert_eq!(pixel_registry().textures, 1);
    drop(pixels);
    assert_eq!(
        pixel_registry().textures,
        0,
        "a weak handle alone keeps nothing registered"
    );
    assert!(weak.upgrade().is_none());
    let pixels = Pixels::new(rgba(5));
    let weak = pixels.weak();
    let upgraded = weak.upgrade().expect("alive");
    assert_eq!(pixel_holders_of(&pixels).len(), 2, "the upgrade registers as a holder");
    drop(upgraded);
    assert_eq!(pixel_holders_of(&pixels).len(), 1);
}

#[test]
fn make_mut_copies_only_when_someone_else_shares_the_pixels() {
    let mut pixels = Pixels::new(rgba(6));
    pixels.make_mut().rgba[0] = 99;
    assert_eq!(pixels.get().rgba[0], 99, "an exclusive handle edits in place");
    let shared = pixels.share();
    pixels.make_mut().rgba[0] = 42;
    assert_eq!(shared.get().rgba[0], 99, "the other holder keeps the old pixels");
    assert_eq!(pixels.get().rgba[0], 42);
    assert_eq!(pixel_registry().textures, 2);
    assert!(!pixels.ptr_eq(&shared));
}

#[test]
fn pixel_bytes_in_selects_textures_held_from_one_crate() {
    let pixels = Pixels::new(rgba(8));
    let bytes = pixel_bytes_in("/yu-gfx/tests/");
    assert_eq!(bytes, 16);
    drop(pixels);
    assert_eq!(pixel_bytes_in("/yu-gfx/tests/"), 0);
}

#[test]
fn holder_counts_sum_to_the_strong_count_of_every_live_texture() {
    let pixels = Pixels::new(rgba(9));
    let a = pixels.share();
    let b = a.share();
    let weak = pixels.weak();
    let upgraded = weak.upgrade().expect("alive");
    let holders: Vec<_> = pixel_holders_of(&pixels).iter().map(|h| h.textures).collect();
    assert_eq!(holders.iter().sum::<usize>(), pixels.strong_count());
    assert_eq!(holders.len(), 4, "four call sites hold the texture");
    drop(upgraded);
    drop(b);
    let holders: Vec<_> = pixel_holders_of(&pixels).iter().map(|h| h.textures).collect();
    assert_eq!(holders.iter().sum::<usize>(), pixels.strong_count());
    drop(a);
    drop(pixels);
    assert_eq!(pixel_registry().textures, 0);
}

#[test]
fn pixel_bytes_in_counts_a_texture_once_however_many_holders_it_has() {
    let pixels = Pixels::new(rgba(11));
    let shared = pixels.share();
    assert_eq!(
        pixel_bytes_in("/yu-gfx/tests/"),
        16,
        "two holders of one texture count 16 bytes"
    );
    drop(shared);
    assert_eq!(pixel_bytes_in("/yu-gfx/tests/"), 16);
    drop(pixels);
    assert_eq!(pixel_bytes_in("/yu-gfx/tests/"), 0);
}

#[test]
fn a_strong_handle_outside_the_registry_fails_the_debug_check() {
    let owner = Pixels::new(rgba(7));
    let leaked = yu_gfx::pixels::leak_strong_handle(&owner);
    assert_eq!(leaked.strong_count(), 2);
    let caught = std::panic::catch_unwind(yu_gfx::pixel_registry);
    let message = caught.expect_err("the registry must see the unregistered handle");
    let message = message.downcast_ref::<String>().cloned().unwrap_or_default();
    assert!(message.contains("2 strong handles but 1 registered"), "{message}");
    drop(leaked);
    assert_eq!(yu_gfx::pixel_registry().textures, 1);
    drop(owner);
    assert_eq!(yu_gfx::pixel_registry().textures, 0);
}

#[test]
fn kinds_account_every_texture_once_per_kind_and_only_live_surfaces_pin() {
    let owner = Pixels::new_as(rgba(3), HoldKind::Cache);
    let snapshot = owner.share_as(HoldKind::Snapshot);
    let registry = pixel_registry();
    assert_eq!(registry.textures, 1);
    assert_eq!(registry.kind_bytes(HoldKind::Cache), 16);
    assert_eq!(registry.kind_bytes(HoldKind::Snapshot), 16);
    assert_eq!(registry.held_as(HoldKind::Transient).len(), 0);
    assert!(owner.is_evictable(), "a snapshot holder never pins a cache entry");
    let live = owner.share_as(HoldKind::LiveSurface);
    assert!(!owner.is_evictable(), "a live surface holder pins the pixels");
    assert_eq!(pixel_registry().textures, 1, "three handles, one texture");
    drop((owner, snapshot, live));
    assert_eq!(pixel_registry().textures, 0);
    assert_eq!(
        pixel_registry().by_kind.iter().map(|count| count.bytes).sum::<usize>(),
        0
    );
}
