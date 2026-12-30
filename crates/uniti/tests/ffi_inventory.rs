//! Unity consumes these slots by value via Cdecl.
use std::mem::{align_of, offset_of, size_of};
use uniti::ffi_inventory::*;

#[test]
fn slot_layout_matches_the_unity_binding() {
    assert_eq!(size_of::<FfiSlot>(), 12);
    assert_eq!(align_of::<FfiSlot>(), 4);
    assert_eq!(offset_of!(FfiSlot, item_id), 0);
    assert_eq!(offset_of!(FfiSlot, quantity), 4);
    assert_eq!(offset_of!(FfiSlot, valid), 8);
}

#[test]
fn a_full_stack_preserves_overflow_and_distinguishes_item_zero_from_empty() {
    let handle = uniti_inventory_new(1);
    // SAFETY: this test owns the handle until the final free.
    unsafe {
        assert_eq!(uniti_inventory_add(handle, 0, 17), 1);
        assert_eq!(uniti_inventory_has_room(handle, 0, 1), 0);
        let slot = uniti_inventory_get_slot(handle, 0);
        assert_eq!((slot.item_id, slot.quantity, slot.valid), (0, 16, 1));
        assert_eq!(uniti_inventory_remove(handle, 0, 17), 16);
        let empty = uniti_inventory_get_slot(handle, 0);
        assert_eq!((empty.item_id, empty.quantity, empty.valid), (0, 0, 0));
        assert_eq!(uniti_inventory_slot_count(handle), 0);
        uniti_inventory_free(handle);
    }
}

#[test]
fn unknown_ids_and_null_handles_are_rejected_without_writes() {
    let handle = uniti_inventory_new(1);
    // SAFETY: handle is live and null is explicitly supported.
    unsafe {
        assert_eq!(uniti_inventory_add(handle, u16::MAX, 7), 7);
        assert_eq!(uniti_inventory_slot_count(handle), 0);
        assert_eq!(uniti_inventory_get_slot(handle, u32::MAX).valid, 0);
        uniti_inventory_free(handle);
        let null = std::ptr::null_mut();
        assert_eq!(uniti_inventory_add(null, 1, 2), 2);
        assert_eq!(uniti_inventory_get_slot(null, 0).valid, 0);
        uniti_inventory_free(null);
    }
}
