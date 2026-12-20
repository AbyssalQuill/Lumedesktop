//! Materials on the GPU: the glass shaders from `lume-material`, run with
//! Direct3D 11 into a DirectComposition surface under a surface's content,
//! sampling the wallpaper texture of the monitor below.
//!
//! Shaders compile on a worker the first time (`D3DCompile`, part of
//! Windows) and the bytecode is cached on disk, so later starts only load
//! it. Until the shaders and wallpaper are ready, the scene renderer draws a
//! flat stand-in.

use std::path::PathBuf;

use lume_geometry::Rect;
use lume_material::acrylic::Atlas;
use lume_material::placement::Image;
use lume_material::{
    GLASS_CONSTANTS_SIZE, GlassConstants, GlassKind, GlassSettings, Lens, shaders,
};
use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::Graphics::Direct3D::Fxc::{D3DCOMPILE_OPTIMIZATION_LEVEL3, D3DCompile};
use windows::Win32::Graphics::Direct3D::{D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_BIND_SHADER_RESOURCE,
    D3D11_BLEND_DESC, D3D11_BLEND_INV_SRC_ALPHA, D3D11_BLEND_ONE, D3D11_BLEND_OP_ADD,
    D3D11_BUFFER_DESC, D3D11_COLOR_WRITE_ENABLE_ALL, D3D11_CPU_ACCESS_WRITE, D3D11_CULL_NONE,
    D3D11_FILL_SOLID, D3D11_FILTER_MIN_MAG_MIP_LINEAR, D3D11_MAP_WRITE_DISCARD,
    D3D11_MAPPED_SUBRESOURCE, D3D11_RASTERIZER_DESC, D3D11_RENDER_TARGET_BLEND_DESC,
    D3D11_RESOURCE_MISC_GENERATE_MIPS, D3D11_SAMPLER_DESC, D3D11_TEXTURE_ADDRESS_CLAMP,
    D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC, D3D11_VIEWPORT,
    ID3D11BlendState, ID3D11Buffer, ID3D11Device, ID3D11DeviceContext1, ID3D11PixelShader,
    ID3D11RasterizerState, ID3D11RenderTargetView, ID3D11SamplerState, ID3D11ShaderResourceView,
    ID3D11Texture2D, ID3D11VertexShader,
};
use windows::Win32::Graphics::DirectComposition::IDCompositionSurface;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows_core::{PCSTR, Result, s};

/// Bytecode for the vertex shader and the two glass pixel shaders.
pub type Bytecode = [Vec<u8>; 3];

/// Changes whenever the sources do, so a stale cache is never loaded.
fn source_hash() -> u64 {
    // FNV-1a.
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for src in [shaders::VERTEX, shaders::LIQUID, shaders::FROSTED] {
        for b in src.bytes().chain([0]) {
            h ^= u64::from(b);
            h = h.wrapping_mul(0x0100_0000_01b3);
        }
    }
    h
}

fn cache_path() -> Option<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(
        PathBuf::from(base)
            .join("Lume")
            .join("cache")
            .join(format!("glass-{:016x}.bin", source_hash())),
    )
}

fn read_cache() -> Option<Bytecode> {
    let bytes = std::fs::read(cache_path()?).ok()?;
    let mut rest = bytes.as_slice();
    let mut next = || {
        let (len, tail) = rest.split_first_chunk::<4>()?;
        let len = u32::from_le_bytes(*len) as usize;
        let (blob, tail) = (tail.get(..len)?, tail.get(len..)?);
        rest = tail;
        Some(blob.to_vec())
    };
    Some([next()?, next()?, next()?])
}

fn write_cache(code: &Bytecode) {
    let Some(path) = cache_path() else { return };
    let mut out = Vec::new();
    for blob in code {
        out.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        out.extend_from_slice(blob);
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(path, out);
}

fn compile(source: &str, name: PCSTR, target: PCSTR) -> std::result::Result<Vec<u8>, String> {
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    let result = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            name,
            None,
            None,
            s!("main"),
            target,
            D3DCOMPILE_OPTIMIZATION_LEVEL3,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    let bytes = |blob: &ID3DBlob| unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
            .to_vec()
    };
    match (result, code) {
        (Ok(()), Some(code)) => Ok(bytes(&code)),
        (r, _) => Err(format!(
            "{}: {}",
            r.err().map_or_else(String::new, |e| e.to_string()),
            errors
                .as_ref()
                .map(|e| String::from_utf8_lossy(&bytes(e)).into_owned())
                .unwrap_or_default()
        )),
    }
}

/// Loads the cached bytecode or compiles it (worker thread; slow once).
pub fn load_shaders() -> std::result::Result<Bytecode, String> {
    if let Some(code) = read_cache() {
        return Ok(code);
    }
    let code = [
        compile(shaders::VERTEX, s!("vertex.hlsl"), s!("vs_5_0"))?,
        compile(shaders::LIQUID, s!("liquid-glass.hlsl"), s!("ps_5_0"))?,
        compile(shaders::FROSTED, s!("frosted-glass.hlsl"), s!("ps_5_0"))?,
    ];
    write_cache(&code);
    Ok(code)
}

/// The compiled pipeline. One per process.
pub struct Pipeline {
    device: ID3D11Device,
    context: ID3D11DeviceContext1,
    vertex: ID3D11VertexShader,
    liquid: ID3D11PixelShader,
    frosted: ID3D11PixelShader,
    sampler: ID3D11SamplerState,
    raster: ID3D11RasterizerState,
    /// Premultiplied "over", for panels drawn onto a lens.
    over: ID3D11BlendState,
    constants: ID3D11Buffer,
}

/// One draw into a glass surface.
#[derive(Debug, Clone)]
pub struct Pass {
    pub kind: GlassKind,
    pub constants: GlassConstants,
    /// Blend over what is there (panels) instead of replacing it.
    pub over: bool,
    /// Target pixels the pass may touch.
    pub scissor: RECT,
}

impl std::fmt::Debug for Pipeline {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pipeline")
    }
}

impl Pipeline {
    pub fn new(device: &ID3D11Device, code: &Bytecode) -> Result<Self> {
        unsafe {
            let context: ID3D11DeviceContext1 =
                windows_core::Interface::cast(&device.GetImmediateContext()?)?;
            let mut vertex = None;
            device.CreateVertexShader(&code[0], None, Some(&mut vertex))?;
            let mut liquid = None;
            device.CreatePixelShader(&code[1], None, Some(&mut liquid))?;
            let mut frosted = None;
            device.CreatePixelShader(&code[2], None, Some(&mut frosted))?;
            let mut sampler = None;
            device.CreateSamplerState(
                &D3D11_SAMPLER_DESC {
                    Filter: D3D11_FILTER_MIN_MAG_MIP_LINEAR,
                    AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                    AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                    MaxLOD: f32::MAX,
                    ..Default::default()
                },
                Some(&mut sampler),
            )?;
            let mut raster = None;
            device.CreateRasterizerState(
                &D3D11_RASTERIZER_DESC {
                    FillMode: D3D11_FILL_SOLID,
                    CullMode: D3D11_CULL_NONE,
                    ScissorEnable: true.into(),
                    DepthClipEnable: true.into(),
                    ..Default::default()
                },
                Some(&mut raster),
            )?;
            let mut over = None;
            let mut blend = D3D11_BLEND_DESC::default();
            blend.RenderTarget[0] = D3D11_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                SrcBlend: D3D11_BLEND_ONE,
                DestBlend: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D11_BLEND_OP_ADD,
                SrcBlendAlpha: D3D11_BLEND_ONE,
                DestBlendAlpha: D3D11_BLEND_INV_SRC_ALPHA,
                BlendOpAlpha: D3D11_BLEND_OP_ADD,
                RenderTargetWriteMask: D3D11_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            device.CreateBlendState(&blend, Some(&mut over))?;
            let mut constants = None;
            device.CreateBuffer(
                &D3D11_BUFFER_DESC {
                    ByteWidth: GLASS_CONSTANTS_SIZE as u32,
                    Usage: D3D11_USAGE_DYNAMIC,
                    BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                    CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                    ..Default::default()
                },
                None,
                Some(&mut constants),
            )?;
            let missing = || windows_core::Error::from(windows::Win32::Foundation::E_FAIL);
            Ok(Self {
                device: device.clone(),
                context,
                vertex: vertex.ok_or_else(missing)?,
                liquid: liquid.ok_or_else(missing)?,
                frosted: frosted.ok_or_else(missing)?,
                sampler: sampler.ok_or_else(missing)?,
                raster: raster.ok_or_else(missing)?,
                over: over.ok_or_else(missing)?,
                constants: constants.ok_or_else(missing)?,
            })
        }
    }

    /// Clears `target` (all of it is redrawn) and runs `passes` into it.
    pub fn draw(
        &self,
        target: &IDCompositionSurface,
        size: (u32, u32),
        wallpaper: &ID3D11ShaderResourceView,
        passes: &[Pass],
    ) -> Result<()> {
        unsafe {
            let mut offset = POINT::default();
            let texture: ID3D11Texture2D = target.BeginDraw(None, &mut offset)?;
            let result = self.draw_into(&texture, offset, size, wallpaper, passes);
            target.EndDraw()?;
            result
        }
    }

    fn draw_into(
        &self,
        texture: &ID3D11Texture2D,
        offset: POINT,
        (w, h): (u32, u32),
        wallpaper: &ID3D11ShaderResourceView,
        passes: &[Pass],
    ) -> Result<()> {
        unsafe {
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            self.device
                .CreateRenderTargetView(texture, None, Some(&mut rtv))?;
            let ctx = &self.context;
            let area = RECT {
                left: offset.x,
                top: offset.y,
                right: offset.x + w as i32,
                bottom: offset.y + h as i32,
            };
            if let Some(rtv) = &rtv {
                ctx.ClearView(rtv, &[0.0; 4], Some(&[area]));
            }
            ctx.OMSetRenderTargets(Some(&[rtv.clone()]), None);
            ctx.RSSetState(&self.raster);
            ctx.RSSetViewports(Some(&[D3D11_VIEWPORT {
                TopLeftX: offset.x as f32,
                TopLeftY: offset.y as f32,
                Width: w as f32,
                Height: h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]));
            ctx.IASetInputLayout(None);
            ctx.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            ctx.VSSetShader(&self.vertex, None);
            let cb = Some(self.constants.clone());
            ctx.VSSetConstantBuffers(0, Some(std::slice::from_ref(&cb)));
            ctx.PSSetConstantBuffers(0, Some(std::slice::from_ref(&cb)));
            ctx.PSSetShaderResources(0, Some(&[Some(wallpaper.clone())]));
            ctx.PSSetSamplers(0, Some(&[Some(self.sampler.clone())]));
            for pass in passes {
                let s = pass.scissor;
                let clip = RECT {
                    left: (s.left + offset.x).max(area.left),
                    top: (s.top + offset.y).max(area.top),
                    right: (s.right + offset.x).min(area.right),
                    bottom: (s.bottom + offset.y).min(area.bottom),
                };
                if clip.left >= clip.right || clip.top >= clip.bottom {
                    continue;
                }
                let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
                ctx.Map(
                    &self.constants,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&mut mapped),
                )?;
                let bytes = pass.constants.to_bytes();
                std::ptr::copy_nonoverlapping(
                    bytes.as_ptr(),
                    mapped.pData.cast::<u8>(),
                    bytes.len(),
                );
                ctx.Unmap(&self.constants, 0);
                if pass.over {
                    ctx.OMSetBlendState(&self.over, None, 0xffff_ffff);
                } else {
                    ctx.OMSetBlendState(None, None, 0xffff_ffff);
                }
                ctx.RSSetScissorRects(Some(&[clip]));
                ctx.PSSetShader(
                    match pass.kind {
                        GlassKind::Liquid => &self.liquid,
                        GlassKind::Frosted => &self.frosted,
                    },
                    None,
                );
                ctx.Draw(3, 0);
            }
            // Leave nothing bound that Direct2D could trip over.
            ctx.OMSetBlendState(None, None, 0xffff_ffff);
            ctx.PSSetShaderResources(0, Some(&[None]));
            ctx.OMSetRenderTargets(None, None);
        }
        Ok(())
    }
}

/// A monitor's wallpaper as a mipmapped texture.
pub fn upload(device: &ID3D11Device, image: &Image) -> Result<ID3D11ShaderResourceView> {
    unsafe {
        let context = device.GetImmediateContext()?;
        let mut texture: Option<ID3D11Texture2D> = None;
        device.CreateTexture2D(
            &D3D11_TEXTURE2D_DESC {
                Width: image.width,
                Height: image.height,
                MipLevels: 0,
                ArraySize: 1,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                CPUAccessFlags: 0,
                MiscFlags: D3D11_RESOURCE_MISC_GENERATE_MIPS.0 as u32,
            },
            None,
            Some(&mut texture),
        )?;
        let texture =
            texture.ok_or_else(|| windows_core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        context.UpdateSubresource(
            &texture,
            0,
            None,
            image.pixels.as_ptr().cast(),
            image.width * 4,
            0,
        );
        let mut view = None;
        device.CreateShaderResourceView(&texture, None, Some(&mut view))?;
        let view =
            view.ok_or_else(|| windows_core::Error::from(windows::Win32::Foundation::E_FAIL))?;
        context.GenerateMips(&view);
        Ok(view)
    }
}

/// One monitor's wallpaper as the materials use it.
pub struct Backdrop {
    /// Physical screen pixels.
    pub monitor: Rect,
    pub atlas: Atlas,
    pub texture: Option<ID3D11ShaderResourceView>,
}

impl std::fmt::Debug for Backdrop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Backdrop")
            .field("monitor", &self.monitor)
            .field("texture", &self.texture.is_some())
            .finish_non_exhaustive()
    }
}

/// Everything the surfaces need to draw materials.
#[derive(Debug, Default)]
pub struct Materials {
    pub pipeline: Option<Pipeline>,
    pub backdrops: Vec<Backdrop>,
    pub settings: GlassSettings,
    /// Bumps when the wallpaper or the pipeline changes, so cached glass
    /// and acrylic redraw.
    pub generation: u64,
    /// A surface wanted glass and found no wallpaper texture.
    pub missing_texture: bool,
    /// Wallpaper textures are wanted (some surface used glass).
    pub glass_in_use: bool,
}

impl Materials {
    pub fn backdrop_at(&self, x: f32, y: f32) -> Option<&Backdrop> {
        let p = lume_geometry::Point::new(x, y);
        self.backdrops.iter().find(|b| b.monitor.contains(p))
    }

    pub fn atlases(&self) -> Vec<&Atlas> {
        self.backdrops.iter().map(|b| &b.atlas).collect()
    }

    /// The lens for a glass backdrop at `body` (physical screen px) drawn on
    /// a surface at `surface`.
    pub fn lens(
        &self,
        surface: Rect,
        body: Rect,
        corner_dip: f32,
        dpi: f32,
    ) -> Option<(Lens, &ID3D11ShaderResourceView)> {
        let c = body.center();
        let backdrop = self.backdrop_at(c.x, c.y)?;
        let texture = backdrop.texture.as_ref()?;
        Some((
            Lens {
                surface,
                output: backdrop.monitor,
                sample_bounds: backdrop.monitor,
                body,
                corner_dip,
                dpi,
            },
            texture,
        ))
    }
}
