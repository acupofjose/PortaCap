//! PortaCap patch: draws NV12 video surfaces. The two planes are copied into two dynamic
//! textures (luma, and interleaved colour at half size) and the pixel shader turns them into
//! RGB, so nothing is converted on the CPU. A surface that mixes in an earlier picture uses a
//! second pair of textures. See `surface_fragment` in `shaders.hlsl`.

use anyhow::{Context as _, Result};
use gpui::*;
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    Direct3D11::*,
    Dxgi::Common::{DXGI_FORMAT, DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM, DXGI_SAMPLE_DESC},
};

use super::shader_resources::ShaderModule;
use super::{PipelineState, create_blend_state, set_pipeline_state, update_batch_start};

/// First texture register used by the surface shader: `t4` luma, `t5` colour, then `t6` and
/// `t7` for the earlier picture. `t0` to `t3` belong to the other pipelines.
const FIRST_TEXTURE_SLOT: u32 = 4;
/// Sampler register used by the surface shader.
const SAMPLER_SLOT: u32 = 1;

/// One surface as the shader reads it. Must match `struct Surface` in `shaders.hlsl`.
#[derive(Clone, Copy)]
#[repr(C)]
struct SurfaceInstance {
    bounds: Bounds<ScaledPixels>,
    content_mask: ContentMask<ScaledPixels>,
    texture_size: [f32; 2],
    is_full_range: u32,
    earlier_share: f32,
}

/// A texture the CPU rewrites for every new picture.
struct PlaneTexture {
    texture: ID3D11Texture2D,
    view: Option<ID3D11ShaderResourceView>,
}

/// The textures of one picture size, and the picture they hold.
struct Nv12Textures {
    width: u32,
    height: u32,
    luma: PlaneTexture,
    chroma: PlaneTexture,
    /// Kept so a redraw of the same picture uploads nothing. Holding it also keeps its
    /// memory from being reused by a different picture.
    uploaded: Option<Nv12Frame>,
}

/// Everything needed to draw video surfaces. Recreated with the other pipelines after a lost
/// device, which also drops the textures.
///
/// One set of textures is used for a video on screen, and a second one once it mixes in an
/// earlier picture; each picture is then still uploaded once. Several different surfaces would
/// still draw correctly, uploading each one every time.
pub(super) struct SurfacePipeline {
    pipeline: PipelineState<SurfaceInstance>,
    sampler: Option<ID3D11SamplerState>,
    textures: [Option<Nv12Textures>; 2],
    /// The set the last drawn picture is in.
    last_used: usize,
}

impl SurfacePipeline {
    pub(super) fn new(device: &ID3D11Device) -> Result<Self> {
        let pipeline = PipelineState::new(
            device,
            "surface_pipeline",
            ShaderModule::Surface,
            1,
            create_blend_state(device)?,
        )?;
        Ok(Self {
            pipeline,
            sampler: create_clamping_sampler(device)?,
            textures: [None, None],
            last_used: 0,
        })
    }

    pub(super) fn draw(
        &mut self,
        device: &ID3D11Device,
        device_context: &ID3D11DeviceContext,
        batch_params_buffer: &ID3D11Buffer,
        surface: &PaintSurface,
    ) -> Result<()> {
        let frame = &surface.frame;
        let earlier = frame.earlier();
        // The earlier picture first: it is usually uploaded already, and keeping its set
        // leaves the other one for this picture.
        let earlier_views = match &earlier {
            Some(earlier) => Some(self.upload(device, device_context, earlier, Some(frame))?),
            None => None,
        };
        let [luma, chroma] = self.upload(device, device_context, frame, earlier.as_ref())?;
        // Without an earlier picture the shader reads none, but the slots are filled anyway.
        let [earlier_luma, earlier_chroma] =
            earlier_views.unwrap_or_else(|| [luma.clone(), chroma.clone()]);
        let views = [luma, chroma, earlier_luma, earlier_chroma];
        let instance = SurfaceInstance {
            bounds: surface.bounds,
            content_mask: surface.content_mask.clone(),
            texture_size: [frame.width() as f32, frame.height() as f32],
            is_full_range: u32::from(frame.is_full_range()),
            earlier_share: if earlier.is_some() {
                frame.earlier_share()
            } else {
                0.0
            },
        };
        self.pipeline
            .update_buffer(device, device_context, &[instance])?;
        update_batch_start(device_context, batch_params_buffer, 0)?;
        set_pipeline_state(
            device_context,
            std::slice::from_ref(&self.pipeline.instances.view),
            D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
            &self.pipeline.vertex,
            &self.pipeline.fragment,
            &self.pipeline.blend_state,
            &self.pipeline.depth_stencil_state,
        );
        // SAFETY: the sampler and views were created by this device and are alive for the
        // call; the context takes its own references.
        unsafe {
            device_context.PSSetSamplers(SAMPLER_SLOT, Some(std::slice::from_ref(&self.sampler)));
            device_context.PSSetShaderResources(FIRST_TEXTURE_SLOT, Some(&views));
            device_context.DrawInstanced(4, 1, 0, 0);
        }
        Ok(())
    }

    /// The set that holds `frame`, if one does.
    fn set_holding(&self, frame: &Nv12Frame) -> Option<usize> {
        self.textures.iter().position(|textures| {
            textures
                .as_ref()
                .and_then(|textures| textures.uploaded.as_ref())
                .is_some_and(|uploaded| uploaded.is_same_picture(frame))
        })
    }

    /// Makes a set of textures hold `frame` and returns their views, luma first. The set
    /// holding `keep`, if given, is left alone.
    fn upload(
        &mut self,
        device: &ID3D11Device,
        device_context: &ID3D11DeviceContext,
        frame: &Nv12Frame,
        keep: Option<&Nv12Frame>,
    ) -> Result<[Option<ID3D11ShaderResourceView>; 2]> {
        let (width, height) = (frame.width(), frame.height());
        let held_in = self.set_holding(frame);
        let index = held_in.unwrap_or_else(|| {
            keep.and_then(|keep| self.set_holding(keep))
                .map_or(self.last_used, |kept| 1 - kept)
        });
        self.last_used = index;
        let slot = &mut self.textures[index];
        let has_right_size = slot
            .as_ref()
            .is_some_and(|textures| textures.width == width && textures.height == height);
        if !has_right_size {
            *slot = Some(Nv12Textures::new(device, width, height)?);
        }
        let textures = slot.as_mut().context("surface textures missing")?;
        if held_in.is_none() {
            // Forget the old picture first, so a failed upload is retried.
            textures.uploaded = None;
            let row_bytes = width as usize;
            textures
                .luma
                .write(device_context, frame.luma(), row_bytes)?;
            textures
                .chroma
                .write(device_context, frame.chroma(), row_bytes)?;
            textures.uploaded = Some(frame.clone());
        }
        Ok([textures.luma.view.clone(), textures.chroma.view.clone()])
    }
}

impl Nv12Textures {
    fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        Ok(Self {
            width,
            height,
            luma: PlaneTexture::new(device, width, height, DXGI_FORMAT_R8_UNORM)?,
            chroma: PlaneTexture::new(device, width / 2, height / 2, DXGI_FORMAT_R8G8_UNORM)?,
            uploaded: None,
        })
    }
}

impl PlaneTexture {
    fn new(device: &ID3D11Device, width: u32, height: u32, format: DXGI_FORMAT) -> Result<Self> {
        let description = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DYNAMIC,
            BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
            CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
            MiscFlags: 0,
        };
        let mut texture = None;
        // SAFETY: the description is complete and the out pointer is valid for the call.
        unsafe { device.CreateTexture2D(&description, None, Some(&mut texture)) }
            .context("creating a video plane texture")?;
        let texture = texture.context("video plane texture missing")?;
        let mut view = None;
        // SAFETY: `texture` was just created with the shader resource bind flag.
        unsafe { device.CreateShaderResourceView(&texture, None, Some(&mut view)) }
            .context("creating a video plane view")?;
        Ok(Self { texture, view })
    }

    /// Replaces the whole texture with `plane`, whose rows are `row_bytes` long with no
    /// padding. `plane` must hold exactly as many rows as the texture has.
    fn write(
        &self,
        device_context: &ID3D11DeviceContext,
        plane: &[u8],
        row_bytes: usize,
    ) -> Result<()> {
        let mut description = D3D11_TEXTURE2D_DESC::default();
        // SAFETY: the out pointer is valid for the call.
        unsafe { self.texture.GetDesc(&mut description) };
        let rows = description.Height as usize;
        anyhow::ensure!(
            plane.len() == rows * row_bytes,
            "video plane has the wrong length"
        );
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: the texture is dynamic with CPU write access, so it can be mapped with
        // write-discard.
        unsafe {
            device_context.Map(
                &self.texture,
                0,
                D3D11_MAP_WRITE_DISCARD,
                0,
                Some(&mut mapped),
            )
        }
        .context("mapping a video plane texture")?;
        let pitch = mapped.RowPitch as usize;
        let is_wide_enough = pitch >= row_bytes;
        if is_wide_enough {
            for (row, source) in plane.chunks_exact(row_bytes).enumerate() {
                // SAFETY: `Map` succeeded, so `pData` points at `rows * pitch` writable
                // bytes until `Unmap`. `row < rows` (checked above) and
                // `row_bytes <= pitch`, so the copy stays inside the mapping, which cannot
                // overlap `plane`.
                unsafe {
                    let destination = mapped.pData.cast::<u8>().add(row * pitch);
                    std::ptr::copy_nonoverlapping(source.as_ptr(), destination, row_bytes);
                }
            }
        }
        // SAFETY: matches the successful `Map` above.
        unsafe { device_context.Unmap(&self.texture, 0) };
        anyhow::ensure!(is_wide_enough, "video plane texture rows are too short");
        Ok(())
    }
}

/// A smooth sampler that repeats the edge texel outside the picture. The sprite sampler wraps
/// around instead, which would blend each edge of the video with the opposite one.
fn create_clamping_sampler(device: &ID3D11Device) -> Result<Option<ID3D11SamplerState>> {
    let description = D3D11_SAMPLER_DESC {
        Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
        AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
        AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
        MipLODBias: 0.0,
        MaxAnisotropy: 1,
        ComparisonFunc: D3D11_COMPARISON_ALWAYS,
        BorderColor: [0.0; 4],
        MinLOD: 0.0,
        MaxLOD: D3D11_FLOAT32_MAX,
    };
    let mut sampler = None;
    // SAFETY: the description is complete and the out pointer is valid for the call.
    unsafe { device.CreateSamplerState(&description, Some(&mut sampler)) }
        .context("creating the video sampler")?;
    Ok(sampler)
}
