//! The blend on a real D3D12 device: WARP, so the result does not depend
//! on the card or its driver. With the debug layer installed, any D3D12
//! error it reports fails the test.

use std::cell::RefCell;

use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, DXGI_CREATE_FACTORY_FLAGS, IDXGIAdapter, IDXGIFactory4,
};
use windows::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};
use windows::core::Interface;

use super::*;

struct Warp {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    rtvs: ID3D12DescriptorHeap,
    kept: RefCell<Vec<ID3D12Resource>>,
    debug: bool,
}

impl OverlayTarget for Warp {
    fn device(&self) -> &ID3D12Device {
        &self.device
    }

    fn list(&self) -> &ID3D12GraphicsCommandList {
        &self.list
    }

    fn keep(&self, resource: &ID3D12Resource) {
        self.kept.borrow_mut().push(resource.clone());
    }

    fn rtv(&self, back: &ID3D12Resource) -> D3D12_CPU_DESCRIPTOR_HANDLE {
        // SAFETY: our one-slot heap and a live resource.
        unsafe {
            let at = self.rtvs.GetCPUDescriptorHandleForHeapStart();
            self.device.CreateRenderTargetView(back, None, at);
            at
        }
    }

    fn upload(&self, bytes: u64) -> Option<(ID3D12Resource, *mut u8)> {
        let mut buffer: Option<ID3D12Resource> = None;
        let mut data = std::ptr::null_mut();
        // SAFETY: plain creation and mapping of an upload buffer.
        unsafe {
            self.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_UPLOAD,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &buffer_desc(bytes),
                    D3D12_RESOURCE_STATE_GENERIC_READ,
                    None,
                    &mut buffer,
                )
                .ok()?;
            let buffer = buffer?;
            buffer.Map(0, None, Some(&mut data)).ok()?;
            Some((buffer, data.cast()))
        }
    }
}

fn buffer_desc(bytes: u64) -> D3D12_RESOURCE_DESC {
    D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: bytes.max(1),
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        ..Default::default()
    }
}

fn warp() -> windows::core::Result<Warp> {
    // SAFETY: plain creation calls with valid out parameters.
    unsafe {
        let mut layer: Option<ID3D12Debug> = None;
        let debug = D3D12GetDebugInterface(&mut layer).is_ok() && layer.is_some();
        if let Some(layer) = &layer {
            layer.EnableDebugLayer();
        }
        let factory: IDXGIFactory4 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;
        let adapter: IDXGIAdapter = factory.EnumWarpAdapter()?;
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device)?;
        let device = device.ok_or_else(windows::core::Error::empty)?;
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
            Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
            ..Default::default()
        })?;
        let allocator: ID3D12CommandAllocator =
            device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None)?;
        let rtvs = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_RTV,
            NumDescriptors: 1,
            ..Default::default()
        })?;
        Ok(Warp {
            device,
            queue,
            allocator,
            list,
            rtvs,
            kept: RefCell::new(Vec::new()),
            debug,
        })
    }
}

impl Warp {
    /// Run the open list to completion and reopen it.
    fn run(&self) {
        // SAFETY: our own queue, list and fence; we wait for the fence.
        unsafe {
            self.list.Close().unwrap();
            self.queue
                .ExecuteCommandLists(&[Some(self.list.cast().unwrap())]);
            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            self.queue.Signal(&fence, 1).unwrap();
            let event = CreateEventW(None, false, false, None).unwrap();
            fence.SetEventOnCompletion(1, event).unwrap();
            WaitForSingleObject(event, INFINITE);
            let _ = CloseHandle(event);
            self.device.GetDeviceRemovedReason().unwrap();
            self.kept.borrow_mut().clear();
            self.allocator.Reset().unwrap();
            self.list.Reset(&self.allocator, None).unwrap();
        }
        self.check_messages();
    }

    /// Fail on any error the debug layer reported.
    fn check_messages(&self) {
        let Ok(queue) = self.device.cast::<ID3D12InfoQueue>() else {
            return;
        };
        // SAFETY: sizes and buffers as the info queue asks.
        unsafe {
            for i in 0..queue.GetNumStoredMessages() {
                let mut len = 0;
                let _ = queue.GetMessage(i, None, &mut len);
                let mut bytes = vec![0_u64; len.div_ceil(8)];
                let message = bytes.as_mut_ptr().cast::<D3D12_MESSAGE>();
                if queue.GetMessage(i, Some(message), &mut len).is_ok()
                    && (*message).Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0
                {
                    let text = std::slice::from_raw_parts(
                        (*message).pDescription,
                        (*message).DescriptionByteLength,
                    );
                    panic!("D3D12 debug layer: {}", String::from_utf8_lossy(text));
                }
            }
            queue.ClearStoredMessages();
        }
    }

    fn back(&self, (w, h): (u32, u32), format: DXGI_FORMAT) -> ID3D12Resource {
        let mut back: Option<ID3D12Resource> = None;
        // SAFETY: plain creation.
        unsafe {
            self.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_DEFAULT,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                        Width: u64::from(w),
                        Height: h,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        Format: format,
                        SampleDesc: DXGI_SAMPLE_DESC {
                            Count: 1,
                            Quality: 0,
                        },
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    None,
                    &mut back,
                )
                .unwrap();
        }
        back.unwrap()
    }

    /// Clear `back` (a render target) to dark red.
    fn clear(&self, back: &ID3D12Resource) {
        // SAFETY: an open list and a render target.
        unsafe {
            self.list
                .ClearRenderTargetView(self.rtv(back), &[0.5, 0.0, 0.0, 1.0], None)
        };
    }

    /// The first two rows of `back` (in the copy-source state), RGBA8.
    fn read(&self, back: &ID3D12Resource) -> [[u8; 16]; 2] {
        // SAFETY: footprint, buffer and copy for our own texture; mapped
        // after the list ran.
        unsafe {
            let desc = back.GetDesc();
            let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            let mut total = 0;
            self.device.GetCopyableFootprints(
                &desc,
                0,
                1,
                0,
                Some(&mut footprint),
                None,
                None,
                Some(&mut total),
            );
            let mut buffer: Option<ID3D12Resource> = None;
            self.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES {
                        Type: D3D12_HEAP_TYPE_READBACK,
                        ..Default::default()
                    },
                    D3D12_HEAP_FLAG_NONE,
                    &buffer_desc(total),
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    None,
                    &mut buffer,
                )
                .unwrap();
            let buffer = buffer.unwrap();
            let to = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&buffer),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    PlacedFootprint: footprint,
                },
            };
            let from = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(back),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                    SubresourceIndex: 0,
                },
            };
            self.list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
            self.run();
            let mut mapped = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut mapped)).unwrap();
            let start = mapped.cast::<u8>().add(footprint.Offset as usize);
            let row = |r: usize| -> [u8; 16] {
                std::slice::from_raw_parts(start.add(r * footprint.Footprint.RowPitch as usize), 16)
                    .try_into()
                    .unwrap()
            };
            let rows = [row(0), row(1)];
            buffer.Unmap(0, None);
            rows
        }
    }
}

fn assert_near(actual: [u8; 16], expected: [u8; 16], what: &str) {
    for (a, e) in actual.iter().zip(expected) {
        assert!(
            a.abs_diff(e) <= 1,
            "{what}: {actual:?}, expected {expected:?}"
        );
    }
}

const RED: [u8; 4] = [128, 0, 0, 255];

/// A half-opaque green and an opaque blue pixel, placed one pixel in,
/// blend over a dark red picture; the rest stays untouched. Then the same
/// picture's pixels change (its texture is reused) and the back buffer comes
/// and goes in other states.
#[test]
fn pictures_blend_premultiplied_at_their_place() {
    let target = match warp() {
        Ok(target) => target,
        Err(error) => {
            eprintln!("skipping mod overlay readback: no WARP device ({error})");
            return;
        }
    };
    let format = DXGI_FORMAT_R8G8B8A8_UNORM;
    let (w, h) = (4_u32, 2_u32);
    let back = target.back((w, h), format);
    const OWNER: u32 = 77;
    let pixels: [u8; 8] = [0, 128, 0, 128, 0, 0, 255, 255];
    unsafe { overlay::submit(OWNER, 0, Some((pixels.as_ptr(), 2, 1, 8)), 1, 0) }.unwrap();
    let mut layer = ModLayer::new();

    // As ScarlettPort's presenter: the buffer is a copy destination before
    // and after.
    target.clear(&back);
    // SAFETY: an open list; `back` is a render target.
    unsafe {
        target.list.ResourceBarrier(&[transition(
            &back,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )]);
    }
    let copy_dest = D3D12_RESOURCE_STATE_COPY_DEST;
    layer.draw(&target, &back, (w, h), format, (copy_dest, copy_dest));
    assert_eq!(overlay::display_size(), Some((w, h)));
    assert_eq!(layer.textures(), 1, "one texture for the one picture");
    unsafe {
        target.list.ResourceBarrier(&[transition(
            &back,
            copy_dest,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
    }
    let rows = target.read(&back);
    let expected = [
        128, 0, 0, 255, 64, 128, 0, 255, 0, 0, 255, 255, 128, 0, 0, 255,
    ];
    assert_near(rows[0], expected, "blend");
    assert_near(
        rows[1],
        [RED, RED, RED, RED].concat().try_into().unwrap(),
        "outside the picture nothing changes",
    );
    eprintln!(
        "WARP mod overlay readback RGBA: {:?} (debug layer: {})",
        rows[0], target.debug
    );

    // New pixels of the same size, drawn from a render target and left a
    // copy source.
    let pixels: [u8; 8] = [255, 255, 255, 255, 0, 0, 0, 0];
    unsafe { overlay::submit(OWNER, 0, Some((pixels.as_ptr(), 2, 1, 8)), 1, 1) }.unwrap();
    unsafe {
        target.list.ResourceBarrier(&[transition(
            &back,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        )]);
    }
    target.clear(&back);
    layer.draw(
        &target,
        &back,
        (w, h),
        format,
        (
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        ),
    );
    assert_eq!(
        layer.textures(),
        1,
        "the texture is reused for a picture of the same size"
    );
    let rows = target.read(&back);
    assert_near(
        rows[0],
        [RED, RED, RED, RED].concat().try_into().unwrap(),
        "the old place is clear",
    );
    assert_near(
        rows[1],
        [RED, [255, 255, 255, 255], RED, RED]
            .concat()
            .try_into()
            .unwrap(),
        "white, then clear",
    );

    // Hidden: nothing is drawn, but the buffer still ends in the state
    // asked for.
    overlay::clear_owner(OWNER);
    unsafe {
        target.list.ResourceBarrier(&[transition(
            &back,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
            D3D12_RESOURCE_STATE_RENDER_TARGET,
        )]);
    }
    target.clear(&back);
    layer.draw(
        &target,
        &back,
        (w, h),
        format,
        (
            D3D12_RESOURCE_STATE_RENDER_TARGET,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        ),
    );
    assert_eq!(layer.textures(), 0, "a hidden picture's texture is let go");
    let rows = target.read(&back);
    assert_near(
        rows[1],
        [RED, RED, RED, RED].concat().try_into().unwrap(),
        "hidden",
    );
}
