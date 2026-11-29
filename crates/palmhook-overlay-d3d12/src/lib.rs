//! Pictures companion mods show over the title's (`palmhook_host::overlay`),
//! drawn onto a D3D12 back buffer right before the runtime presents it.
//!
//! The runtime implements [`OverlayTarget`] over its own device, command
//! list and upload memory, and calls [`ModLayer::draw`] once per present,
//! after its frame captures, so saved frames keep the title's own picture.
//!
//! Cost is kept off the common path: with nothing shown a present does one
//! atomic load; a picture's pixels are uploaded once, when it changes; each
//! shown picture is then one blended quad per present.
#![cfg(windows)]

use std::sync::Arc;

use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP, ID3DBlob};
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, s};

use palmhook_host::overlay::{self, Picture};

/// What the runtime lends the overlay for one present.
pub trait OverlayTarget {
    /// The device the back buffer belongs to.
    fn device(&self) -> &ID3D12Device;
    /// An open command list that runs before the present.
    fn list(&self) -> &ID3D12GraphicsCommandList;
    /// Keep `resource` alive until [`OverlayTarget::list`] has run.
    fn keep(&self, resource: &ID3D12Resource);
    /// A render target view of `back`, valid until the list is recorded.
    fn rtv(&self, back: &ID3D12Resource) -> D3D12_CPU_DESCRIPTOR_HANDLE;
    /// A mapped upload buffer of at least `bytes`, kept by the caller
    /// through [`OverlayTarget::keep`].
    fn upload(&self, bytes: u64) -> Option<(ID3D12Resource, *mut u8)>;
}

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=4, b0, visibility=SHADER_VISIBILITY_VERTEX), DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL), StaticSampler(s0, filter=FILTER_MIN_MAG_MIP_POINT, addressU=TEXTURE_ADDRESS_CLAMP, addressV=TEXTURE_ADDRESS_CLAMP)"
cbuffer Place : register(b0) { float4 rect; };
Texture2D<float4> picture : register(t0);
SamplerState exact : register(s0);
struct V { float4 at : SV_Position; float2 uv : TEXCOORD0; };
[RootSignature(RS)]
V vs(uint id : SV_VertexID) {
    V v;
    v.uv = float2(id & 1, id >> 1);
    v.at = float4(lerp(rect.xy, rect.zw, v.uv), 0, 1);
    return v;
}
[RootSignature(RS)]
float4 ps(V v) : SV_Target {
    return picture.SampleLevel(exact, v.uv, 0);
}
"#;

/// Shader-visible descriptors, used in turn. A picture's descriptor is
/// written once, when its texture is made; a texture is made again only when
/// a picture's size changes, so a slot comes round again long after any
/// present that read it.
const VIEWS: u32 = 256;

struct Shown {
    owner: u32,
    layer: u32,
    generation: u64,
    width: u32,
    height: u32,
    texture: ID3D12Resource,
    view: u32,
}

/// The mods' pictures as textures, and the pipeline that blends them.
pub struct ModLayer {
    root: Option<ID3D12RootSignature>,
    pso: Option<(DXGI_FORMAT, ID3D12PipelineState)>,
    views: Option<ID3D12DescriptorHeap>,
    step: u32,
    next_view: u32,
    shown: Vec<Shown>,
    /// The overlay generation last brought up to date.
    synced: u64,
    failed: bool,
}

// SAFETY: free-threaded D3D12 objects, used under the presenter's lock.
unsafe impl Send for ModLayer {}

impl Default for ModLayer {
    fn default() -> Self {
        Self::new()
    }
}

fn compile(entry: PCSTR, target: PCSTR) -> windows::core::Result<ID3DBlob> {
    let mut code: Option<ID3DBlob> = None;
    // SAFETY: the source and names live through the call.
    unsafe {
        D3DCompile(
            SOURCE.as_ptr().cast(),
            SOURCE.len(),
            s!("modlayer"),
            None,
            None,
            entry,
            target,
            0,
            0,
            &mut code,
            None,
        )?;
    }
    code.ok_or_else(windows::core::Error::empty)
}

/// A transition barrier for all of `resource`.
pub fn transition(
    resource: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                // SAFETY: a borrowed pointer; the barrier never releases it.
                pResource: unsafe { std::mem::transmute_copy(resource) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

impl ModLayer {
    pub fn new() -> ModLayer {
        ModLayer {
            root: None,
            pso: None,
            views: None,
            step: 0,
            next_view: 0,
            shown: Vec::new(),
            synced: u64::MAX,
            failed: false,
        }
    }

    /// How many pictures have a texture.
    pub fn textures(&self) -> usize {
        self.shown.len()
    }

    fn pipeline(
        &mut self,
        device: &ID3D12Device,
        format: DXGI_FORMAT,
    ) -> windows::core::Result<()> {
        if self.pso.as_ref().is_some_and(|(f, _)| *f == format) {
            return Ok(());
        }
        let (vs, ps) = (
            compile(s!("vs"), s!("vs_5_1"))?,
            compile(s!("ps"), s!("ps_5_1"))?,
        );
        // SAFETY: the blobs' own bytes, alive through the calls.
        unsafe {
            let bytes = |b: &ID3DBlob| {
                std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize())
            };
            if self.root.is_none() {
                self.root = Some(device.CreateRootSignature(0, bytes(&vs))?);
                self.views = Some(device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: VIEWS,
                    Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                    NodeMask: 0,
                })?);
                self.step =
                    device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV);
            }
            let code = |b: &ID3DBlob| D3D12_SHADER_BYTECODE {
                pShaderBytecode: b.GetBufferPointer(),
                BytecodeLength: b.GetBufferSize(),
            };
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(self.root.as_ref().unwrap()),
                VS: code(&vs),
                PS: code(&ps),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                ..Default::default()
            };
            desc.RTVFormats[0] = format;
            // Premultiplied alpha over the title's picture.
            desc.BlendState.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D12_BLEND_ONE,
                DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D12_BLEND_OP_ADD,
                SrcBlendAlpha: D3D12_BLEND_ONE,
                DestBlendAlpha: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D12_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
                ..Default::default()
            };
            let pso = device.CreateGraphicsPipelineState(&desc)?;
            self.pso = Some((format, pso));
        }
        Ok(())
    }

    /// Bring the textures up to date with what mods show: upload changed
    /// pictures into the target's list, drop hidden ones.
    fn sync(
        &mut self,
        target: &impl OverlayTarget,
        pictures: &[Arc<Picture>],
    ) -> windows::core::Result<()> {
        self.shown.retain(|s| {
            let keep = pictures
                .iter()
                .any(|p| (p.owner, p.layer) == (s.owner, s.layer));
            if !keep {
                // A present in flight may still read it.
                target.keep(&s.texture);
            }
            keep
        });
        for picture in pictures {
            let at = self
                .shown
                .iter()
                .position(|s| (s.owner, s.layer) == (picture.owner, picture.layer));
            if at.is_some_and(|i| self.shown[i].generation == picture.generation) {
                continue;
            }
            let reuse = at.filter(|&i| {
                (self.shown[i].width, self.shown[i].height) == (picture.width, picture.height)
            });
            let index = match reuse {
                Some(i) => i,
                None => {
                    if let Some(i) = at {
                        target.keep(&self.shown.remove(i).texture);
                    }
                    let shown = self.make(target.device(), picture)?;
                    self.shown.push(shown);
                    self.shown.len() - 1
                }
            };
            let fresh = reuse.is_none();
            upload(target, &self.shown[index].texture, picture, fresh)?;
            self.shown[index].generation = picture.generation;
        }
        Ok(())
    }

    fn make(&mut self, device: &ID3D12Device, picture: &Picture) -> windows::core::Result<Shown> {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: u64::from(picture.width),
            Height: picture.height,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R8G8B8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            ..Default::default()
        };
        let mut texture: Option<ID3D12Resource> = None;
        let view = self.next_view;
        self.next_view = (self.next_view + 1) % VIEWS;
        // SAFETY: plain creation; the view is written into our own heap.
        unsafe {
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES {
                    Type: D3D12_HEAP_TYPE_DEFAULT,
                    ..Default::default()
                },
                D3D12_HEAP_FLAG_NONE,
                &desc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut texture,
            )?;
            let texture = texture.ok_or_else(windows::core::Error::empty)?;
            let mut at = self
                .views
                .as_ref()
                .unwrap()
                .GetCPUDescriptorHandleForHeapStart();
            at.ptr += (view * self.step) as usize;
            device.CreateShaderResourceView(
                Some(&texture),
                Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_SRV {
                            MipLevels: 1,
                            ..Default::default()
                        },
                    },
                }),
                at,
            );
            Ok(Shown {
                owner: picture.owner,
                layer: picture.layer,
                generation: u64::MAX,
                width: picture.width,
                height: picture.height,
                texture,
                view,
            })
        }
    }

    /// Record the pictures onto `back` (a swap chain buffer `width` by
    /// `height` of `format`), which is in state `before` and is left in
    /// state `after`. Also reports the presented size to the mods. Does
    /// nothing else, and takes no lock, when no mod shows anything.
    pub fn draw(
        &mut self,
        target: &impl OverlayTarget,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        (before, after): (D3D12_RESOURCE_STATES, D3D12_RESOURCE_STATES),
    ) {
        overlay::set_display_size(width, height);
        let drew = self.record(target, back, (width, height), format, before);
        let now = if drew {
            D3D12_RESOURCE_STATE_RENDER_TARGET
        } else {
            before
        };
        if now != after {
            // SAFETY: an open list; `back` is in `now` per the above.
            unsafe {
                target
                    .list()
                    .ResourceBarrier(&[transition(back, now, after)])
            };
        }
    }

    /// Whether anything was drawn, which leaves `back` a render target.
    fn record(
        &mut self,
        target: &impl OverlayTarget,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        before: D3D12_RESOURCE_STATES,
    ) -> bool {
        if self.failed || (!overlay::any() && self.shown.is_empty()) {
            return false;
        }
        // The pipeline also makes the descriptor heap the textures' views go in.
        if let Err(error) = self.pipeline(target.device(), format) {
            tracing::warn!(%error, format = format.0, "mod overlay pipeline not made; it stays hidden");
            self.failed = true;
            return false;
        }
        let generation = overlay::generation();
        if generation != self.synced {
            let pictures = overlay::current();
            let before = self.shown.len();
            if let Err(error) = self.sync(target, &pictures) {
                tracing::warn!(%error, "mod overlay not updated; it stays hidden");
                self.failed = true;
                return false;
            }
            self.synced = generation;
            if self.shown.len() != before {
                let sizes: Vec<String> = self
                    .shown
                    .iter()
                    .map(|s| format!("{}.{} {}x{}", s.owner, s.layer, s.width, s.height))
                    .collect();
                tracing::info!(pictures = self.shown.len(), display = %format!("{width}x{height}"), shown = %sizes.join(", "), "mod overlay pictures changed");
            }
        }
        if self.shown.is_empty() {
            return false;
        }
        let (Some(root), Some((_, pso)), Some(views)) = (&self.root, &self.pso, &self.views) else {
            return false;
        };
        let pictures = overlay::current();
        let list = target.list();
        // SAFETY: an open list; our live textures in the shader-resource
        // state; `back` per the caller.
        unsafe {
            if before != D3D12_RESOURCE_STATE_RENDER_TARGET {
                list.ResourceBarrier(&[transition(
                    back,
                    before,
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                )]);
            }
            let rtv = target.rtv(back);
            list.OMSetRenderTargets(1, Some(&rtv), false, None);
            list.SetDescriptorHeaps(&[Some(views.clone())]);
            list.SetGraphicsRootSignature(root);
            list.SetPipelineState(pso);
            list.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            list.RSSetViewports(&[D3D12_VIEWPORT {
                Width: width as f32,
                Height: height as f32,
                MaxDepth: 1.0,
                ..Default::default()
            }]);
            list.RSSetScissorRects(&[windows::Win32::Foundation::RECT {
                left: 0,
                top: 0,
                right: width as i32,
                bottom: height as i32,
            }]);
            let gpu = views.GetGPUDescriptorHandleForHeapStart();
            for shown in &self.shown {
                let Some(p) = pictures
                    .iter()
                    .find(|p| (p.owner, p.layer) == (shown.owner, shown.layer))
                else {
                    continue;
                };
                let x0 = p.x as f32 / width as f32 * 2.0 - 1.0;
                let y0 = 1.0 - p.y as f32 / height as f32 * 2.0;
                let x1 = (p.x as f32 + shown.width as f32) / width as f32 * 2.0 - 1.0;
                let y1 = 1.0 - (p.y as f32 + shown.height as f32) / height as f32 * 2.0;
                let rect = [x0, y0, x1, y1];
                list.SetGraphicsRoot32BitConstants(0, 4, rect.as_ptr().cast(), 0);
                list.SetGraphicsRootDescriptorTable(
                    1,
                    D3D12_GPU_DESCRIPTOR_HANDLE {
                        ptr: gpu.ptr + u64::from(shown.view * self.step),
                    },
                );
                list.DrawInstanced(4, 1, 0, 0);
                target.keep(&shown.texture);
            }
        }
        true
    }
}

/// Copy `picture` into `texture` through an upload buffer the target keeps.
/// A `fresh` texture starts in the copy-destination state; an existing one
/// is in the shader-resource state.
fn upload(
    target: &impl OverlayTarget,
    texture: &ID3D12Resource,
    picture: &Picture,
    fresh: bool,
) -> windows::core::Result<()> {
    let row = picture.width as usize * 4;
    let pitch = row.next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT as usize);
    let (buffer, mapped) = target
        .upload((pitch * picture.height as usize) as u64)
        .ok_or_else(windows::core::Error::empty)?;
    // SAFETY: a mapped upload buffer of `pitch * height` bytes; the picture
    // holds `row * height`.
    unsafe {
        for y in 0..picture.height as usize {
            std::ptr::copy_nonoverlapping(
                picture.pixels.as_ptr().add(y * row),
                mapped.add(y * pitch),
                row,
            );
        }
    }
    let list = target.list();
    // SAFETY: an open list, live resources, a footprint inside the buffer.
    unsafe {
        if !fresh {
            list.ResourceBarrier(&[transition(
                texture,
                D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            )]);
        }
        let to = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(texture),
            Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                SubresourceIndex: 0,
            },
        };
        let from = D3D12_TEXTURE_COPY_LOCATION {
            pResource: std::mem::transmute_copy(&buffer),
            Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
            Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                    Offset: 0,
                    Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        Width: picture.width,
                        Height: picture.height,
                        Depth: 1,
                        RowPitch: pitch as u32,
                    },
                },
            },
        };
        list.CopyTextureRegion(&to, 0, 0, 0, &from, None);
        list.ResourceBarrier(&[transition(
            texture,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
        )]);
    }
    target.keep(&buffer);
    Ok(())
}

#[cfg(test)]
mod tests;
