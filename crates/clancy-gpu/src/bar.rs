//! Whether the card's BAR is large (Resizable BAR / Smart Access Memory on), asked of Vulkan:
//! a heap of card memory the CPU can map larger than the classic 256 MiB window. D3D12 says it
//! only through GPU upload heaps, which need Windows 11 24H2 (WDDM 3.2) and a recent driver, and
//! NVIDIA's NVAPI query only when CPU-visible VRAM is asked for; Vulkan's memory heaps say it on
//! every Windows with any vendor's driver. `vulkan-1.dll` comes with the video driver; without
//! it, or with no matching card, the answer is unknown.

use std::ffi::c_void;

use windows::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
use windows::core::{PCSTR, w};

/// A mappable card-memory heap above this is a large BAR (the classic window is 256 MiB; some
/// drivers show a little less).
const LARGE_BAR_BYTES: u64 = 512 << 20;

const VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO: u32 = 1;
const VK_MEMORY_PROPERTY_DEVICE_LOCAL: u32 = 0x1;
const VK_MEMORY_PROPERTY_HOST_VISIBLE: u32 = 0x2;
const VK_MEMORY_HEAP_DEVICE_LOCAL: u32 = 0x1;

#[repr(C)]
struct InstanceCreateInfo {
    s_type: u32,
    p_next: *const c_void,
    flags: u32,
    p_application_info: *const c_void,
    enabled_layer_count: u32,
    pp_enabled_layer_names: *const *const u8,
    enabled_extension_count: u32,
    pp_enabled_extension_names: *const *const u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MemoryType {
    property_flags: u32,
    heap_index: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MemoryHeap {
    size: u64,
    flags: u32,
}

#[repr(C)]
struct MemoryProperties {
    memory_type_count: u32,
    memory_types: [MemoryType; 32],
    memory_heap_count: u32,
    memory_heaps: [MemoryHeap; 16],
}

/// `VkPhysicalDeviceProperties` is 824 bytes on 64-bit; only its first four words are read
/// (apiVersion, driverVersion, vendorID, deviceID). Room to spare.
#[repr(C, align(8))]
struct DeviceProperties([u32; 512]);

type CreateInstance = unsafe extern "system" fn(*const InstanceCreateInfo, *const c_void, *mut usize) -> i32;
type DestroyInstance = unsafe extern "system" fn(usize, *const c_void);
type EnumerateDevices = unsafe extern "system" fn(usize, *mut u32, *mut usize) -> i32;
type GetProperties = unsafe extern "system" fn(usize, *mut DeviceProperties);
type GetMemoryProperties = unsafe extern "system" fn(usize, *mut MemoryProperties);

/// The largest heap of card memory the CPU can map, given a device's memory properties.
fn mappable_card_bytes(p: &MemoryProperties) -> u64 {
    let types = &p.memory_types[..(p.memory_type_count as usize).min(32)];
    let heaps = &p.memory_heaps[..(p.memory_heap_count as usize).min(16)];
    types
        .iter()
        .filter(|t| {
            let want = VK_MEMORY_PROPERTY_DEVICE_LOCAL | VK_MEMORY_PROPERTY_HOST_VISIBLE;
            t.property_flags & want == want
        })
        .filter_map(|t| heaps.get(t.heap_index as usize))
        .filter(|h| h.flags & VK_MEMORY_HEAP_DEVICE_LOCAL != 0)
        .map(|h| h.size)
        .max()
        .unwrap_or(0)
}

/// Whether the card `vendor`:`device` (PCI ids) cannot have a large BAR at all, whatever the
/// BIOS says: NVIDIA's before the GeForce RTX 30 (Ampere's ids start at 0x2200; the RTX 20, GTX
/// 16 and older never got Resizable BAR). Only cards known to lack it: others may have it.
pub fn card_lacks_bar(vendor: u32, device: u32) -> bool {
    vendor == 0x10de && device < 0x2200
}

/// Whether the card `vendor`:`device` (PCI ids, as DXGI gives them) has a large BAR; `None`
/// when Vulkan cannot say.
pub fn large_bar(vendor: u32, device: u32) -> Option<bool> {
    // SAFETY: vulkan-1.dll from System32, its exported entry points called with structures of
    // their C layout; the instance is destroyed before returning.
    unsafe {
        let lib = LoadLibraryExW(w!("vulkan-1.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let get = |name: &[u8]| GetProcAddress(lib, PCSTR(name.as_ptr()));
        let create: CreateInstance = std::mem::transmute(get(b"vkCreateInstance\0")?);
        let destroy: DestroyInstance = std::mem::transmute(get(b"vkDestroyInstance\0")?);
        let enumerate: EnumerateDevices = std::mem::transmute(get(b"vkEnumeratePhysicalDevices\0")?);
        let properties: GetProperties = std::mem::transmute(get(b"vkGetPhysicalDeviceProperties\0")?);
        let memory: GetMemoryProperties = std::mem::transmute(get(b"vkGetPhysicalDeviceMemoryProperties\0")?);
        let info = InstanceCreateInfo {
            s_type: VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
            p_next: std::ptr::null(),
            flags: 0,
            p_application_info: std::ptr::null(),
            enabled_layer_count: 0,
            pp_enabled_layer_names: std::ptr::null(),
            enabled_extension_count: 0,
            pp_enabled_extension_names: std::ptr::null(),
        };
        let mut instance = 0usize;
        if create(&info, std::ptr::null(), &mut instance) != 0 || instance == 0 {
            return None;
        }
        let mut count = 0u32;
        let mut answer = None;
        if enumerate(instance, &mut count, std::ptr::null_mut()) >= 0 && count > 0 {
            let mut devices = vec![0usize; count as usize];
            if enumerate(instance, &mut count, devices.as_mut_ptr()) >= 0 {
                for &d in devices.iter().take(count as usize) {
                    let mut p = DeviceProperties([0; 512]);
                    properties(d, &mut p);
                    if p.0[2] != vendor || p.0[3] != device {
                        continue;
                    }
                    let mut m = MemoryProperties {
                        memory_type_count: 0,
                        memory_types: [MemoryType::default(); 32],
                        memory_heap_count: 0,
                        memory_heaps: [MemoryHeap::default(); 16],
                    };
                    memory(d, &mut m);
                    let bytes = mappable_card_bytes(&m);
                    answer = Some(answer.unwrap_or(false) || bytes > LARGE_BAR_BYTES);
                }
            }
        }
        destroy(instance, std::ptr::null());
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(types: &[(u32, u32)], heaps: &[(u64, u32)]) -> MemoryProperties {
        let mut m = MemoryProperties {
            memory_type_count: types.len() as u32,
            memory_types: [MemoryType::default(); 32],
            memory_heap_count: heaps.len() as u32,
            memory_heaps: [MemoryHeap::default(); 16],
        };
        for (i, &(property_flags, heap_index)) in types.iter().enumerate() {
            m.memory_types[i] = MemoryType { property_flags, heap_index };
        }
        for (i, &(size, flags)) in heaps.iter().enumerate() {
            m.memory_heaps[i] = MemoryHeap { size, flags };
        }
        m
    }

    #[test]
    fn nvidia_cards_before_the_rtx_30_lack_it() {
        assert!(card_lacks_bar(0x10de, 0x1f06)); // RTX 2060 SUPER
        assert!(card_lacks_bar(0x10de, 0x2184)); // GTX 1660
        assert!(!card_lacks_bar(0x10de, 0x2204)); // RTX 3090
        assert!(!card_lacks_bar(0x10de, 0x2d05)); // RTX 5060
        assert!(!card_lacks_bar(0x1002, 0x1000)); // not NVIDIA: not said
    }

    #[test]
    fn the_layout_is_vulkans() {
        assert_eq!(std::mem::size_of::<MemoryProperties>(), 520);
        assert_eq!(std::mem::size_of::<InstanceCreateInfo>(), 64);
    }

    #[test]
    fn the_classic_window_is_small_and_a_resized_one_large() {
        // AMD without SAM: a 256 MiB device-local, host-visible heap beside the card's 16 GiB.
        let small = props(&[(0x1, 0), (0x6, 1), (0x7, 2)], &[(16 << 30, 1), (32 << 30, 0), (256 << 20, 1)]);
        assert!(mappable_card_bytes(&small) <= LARGE_BAR_BYTES);
        // With it: the whole card is mappable.
        let large = props(&[(0x1, 0), (0x6, 1), (0x7, 0)], &[(16 << 30, 1), (32 << 30, 0)]);
        assert!(mappable_card_bytes(&large) > LARGE_BAR_BYTES);
        // Host-visible system memory is not card memory.
        let none = props(&[(0x1, 0), (0x6, 1)], &[(16 << 30, 1), (32 << 30, 0)]);
        assert_eq!(mappable_card_bytes(&none), 0);
    }
}
