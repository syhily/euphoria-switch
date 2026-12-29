use std::io::Write;
use std::ptr;

use yu_render::core::exact::ExactGpuParams;
use yu_render::core::exact::ExactKernel;

use crate::dk_present::ffi;
use crate::dk_present::gpu::DkPresenter;
use crate::dk_present::gpu::FRAG_DKSH;
use crate::dk_present::gpu::GpuImage;
use crate::dk_present::gpu::NUM_IMAGE_DESCRIPTORS;
use crate::dk_present::gpu::NUM_SAMPLER_DESCRIPTORS;
use crate::dk_present::gpu::VERT_DKSH;
use crate::dk_present::gpu::load_shader;
use crate::dk_present::gpu::record_copy_to_image;
use crate::dk_present::vectors;
use crate::dk_present::vectors::HEIGHT;
use crate::dk_present::vectors::PIXELS;
use crate::dk_present::vectors::ProbeVector;
use crate::dk_present::vectors::WIDTH;

const LOG: &str = "sdmc:/switch/euphoria/gpu-probe.log";
const PREFIX: usize = 256;
const READBACK: usize = 4096;
const INPUT: usize = 8192;
const LUT: usize = 20480;
const LUT_BYTES: usize = 256 * 256 * 4;
const REQUIRED: usize = LUT + LUT_BYTES * 4;
const STAGE: u32 = ffi::DkStage_Compute;
const BARRIER: u32 = ffi::DkInvalidateFlags_Image | ffi::DkInvalidateFlags_Shader;
const _: () = assert!(READBACK + PIXELS * 4 <= INPUT && INPUT + PIXELS * 12 <= LUT);

fn checkpoint(message: &str) -> Result<(), String> {
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(LOG)
        .map_err(|e| e.to_string())?;
    writeln!(file, "{message}").map_err(|e| e.to_string())
}

fn program(kernel: ExactKernel) -> &'static [u8] {
    macro_rules! dksh {
        ($entry:literal) => {
            include_bytes!(concat!(env!("YU_DKSH_DIR"), "/", $entry, ".dksh"))
        };
    }
    match kernel {
        ExactKernel::Pixels => dksh!("exact_compose_main"),
        ExactKernel::Mask => dksh!("exact_mask_main"),
        ExactKernel::Tiles => dksh!("exact_tiles"),
        ExactKernel::Rows => dksh!("exact_rows"),
        ExactKernel::Seeds => dksh!("exact_seeds"),
        ExactKernel::Resolve => dksh!("exact_resolve"),
    }
}

struct Images(Vec<GpuImage>);

impl Drop for Images {
    fn drop(&mut self) {
        for image in &mut self.0 {
            image.destroy();
        }
    }
}

impl DkPresenter {
    pub(crate) fn probe_start() -> Result<(), String> {
        std::fs::create_dir_all(crate::SWITCH_DIAG_DIR).map_err(|e| e.to_string())?;
        std::fs::write(LOG, "creating deko3d presenter\n").map_err(|e| e.to_string())
    }

    pub(crate) fn probe_exact(&mut self) -> Result<(), String> {
        let mut used = (VERT_DKSH.len() + FRAG_DKSH.len()) as u32;
        let mut shaders = Vec::new();
        for kernel in ExactKernel::ALL {
            checkpoint(&format!("load {}", kernel.entry()))?;
            // SAFETY: The presenter's code block is CPU accessible and includes the reserved DKSH tail.
            shaders.push(unsafe { load_shader(self.code_mem, &mut used, program(kernel), kernel.entry()) }?);
        }
        checkpoint("allocate offscreen images")?;
        let slot = self.slots.first().ok_or("missing first frame slot")?;
        let capacity = slot.scene_tex.width as usize * slot.scene_tex.height as usize * 4;
        if slot.in_flight
            || capacity < REQUIRED
            || ExactGpuParams::prefix_bytes(WIDTH, HEIGHT) > (READBACK - PREFIX) as u64
        {
            return Err("insufficient probe staging capacity".into());
        }
        let mut images = Images(Vec::new());
        for i in 0..8 {
            let (w, h, format) = if (2..6).contains(&i) {
                (256, 256, ffi::DkImageFormat_RGBA8_Uint)
            } else {
                (WIDTH, HEIGHT, ffi::DkImageFormat_RGBA8_Unorm)
            };
            let flags = if i == 7 { ffi::DkImageFlags_UsageLoadStore } else { 0 };
            let image = GpuImage::allocate(self.device, w, h, format, flags)?;
            // SAFETY: Descriptors 5..12 are free in the live 16-entry descriptor block and remain live until the fence.
            unsafe {
                let base = ffi::dkMemBlockGetCpuAddr(self.desc_mem).cast::<ffi::DkImageDescriptor>();
                if base.is_null() {
                    return Err("null probe descriptor address".into());
                }
                ffi::dkImageDescriptorInitialize(base.add(5 + i), &image.view(), i == 7, false);
            }
            images.0.push(image);
        }
        let tables = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../reverse/evidence/cpu_blend_mode_tables.bin"
        ));
        // SAFETY: No frame has been submitted and the uncached staging block holds all four LUTs.
        let staging = unsafe { std::slice::from_raw_parts_mut(slot.staging_cpu, REQUIRED) };
        for (i, texel) in staging[LUT..].chunks_exact_mut(4).enumerate() {
            for (channel, byte) in texel.iter_mut().enumerate() {
                *byte = tables[(i / 65536 * 4 + channel) * 65536 + i % 65536];
            }
        }
        for vector in vectors::vectors() {
            self.probe_case(&images.0, &shaders, &vector)?;
            checkpoint(&format!("PASS {}", vector.name))?;
        }
        checkpoint("PASS all exact kernels")
    }

    fn probe_case(&mut self, images: &[GpuImage], shaders: &[ffi::DkShader], v: &ProbeVector) -> Result<(), String> {
        checkpoint(&format!("record {}", v.name))?;
        let slot = &mut self.slots[0];
        let cmd = slot.cmd;
        let gpu = slot.staging_gpu;
        let rect = ffi::DkImageRect {
            x: 0,
            y: 0,
            z: 0,
            width: WIDTH,
            height: HEIGHT,
            depth: 1,
        };
        let output = ffi::DkCopyBuf {
            addr: gpu + READBACK as u64,
            rowLength: WIDTH * 4,
            imageHeight: HEIGHT * WIDTH * 4,
        };
        let params = ffi::DkBufExtents { addr: gpu, size: 256 };
        let states = ffi::DkBufExtents {
            addr: gpu + PREFIX as u64,
            size: (READBACK - PREFIX) as u32,
        };
        let handles = [5, 6, 7, 8, 9, 10, 11].map(|i| ffi::make_texture_handle(i, 0));
        let mut fence = ffi::DkFence::default();
        // SAFETY: All staging ranges are disjoint and bounded by REQUIRED. No CPU reference survives submission.
        unsafe {
            let staging = std::slice::from_raw_parts_mut(slot.staging_cpu, REQUIRED);
            staging[..256].fill(0);
            staging[..v.params.as_bytes().len()].copy_from_slice(v.params.as_bytes());
            staging[READBACK..INPUT].fill(0xcc);
            ffi::dkCmdBufClear(cmd);
            ffi::dkCmdBufBindImageDescriptorSet(cmd, self.desc_gpu, NUM_IMAGE_DESCRIPTORS);
            ffi::dkCmdBufBindSamplerDescriptorSet(cmd, self.sampler_gpu, NUM_SAMPLER_DESCRIPTORS);
            for (index, (image, bytes)) in [(0, &v.src), (1, &v.mask), (6, &v.dst)].into_iter().enumerate() {
                let offset = INPUT + index * 4096;
                staging[offset..offset + PIXELS * 4].copy_from_slice(bytes);
                record_copy_to_image(cmd, &images[image], gpu + offset as u64, WIDTH, HEIGHT);
            }
            for i in 0..4 {
                record_copy_to_image(cmd, &images[2 + i], gpu + (LUT + i * LUT_BYTES) as u64, 256, 256);
            }
            ffi::dkCmdBufBarrier(cmd, ffi::DkBarrier_Full, BARRIER | ffi::DkInvalidateFlags_Descriptors);
            ffi::dkCmdBufBindTextures(cmd, STAGE, 0, handles.as_ptr(), 7);
            ffi::dkCmdBufBindImages(cmd, STAGE, 0, &12, 1);
            ffi::dkCmdBufBindUniformBuffers(cmd, STAGE, 0, &params, 1);
            ffi::dkCmdBufBindStorageBuffers(cmd, STAGE, 0, &states, 1);
            v.params.dispatch(|kernel, x, y| {
                let shader = ptr::from_ref(&shaders[kernel as usize]);
                ffi::dkCmdBufBindShaders(cmd, 1 << STAGE, &shader, 1);
                ffi::dkCmdBufDispatchCompute(cmd, x, y, 1);
                ffi::dkCmdBufBarrier(cmd, ffi::DkBarrier_Full, BARRIER);
            });
            ffi::dkCmdBufCopyImageToBuffer(cmd, &images[7].view(), &rect, &output, 0);
        }
        checkpoint(&format!("submit {}", v.name))?;
        // SAFETY: The queue owns all referenced images and command memory until fence success or process exit.
        unsafe {
            let list = ffi::dkCmdBufFinishList(cmd);
            if list == 0 {
                return Err("empty compute list".into());
            }
            ffi::dkQueueSubmitCommands(self.queue, list);
            ffi::dkQueueSignalFence(self.queue, &mut fence, true);
            ffi::dkQueueFlush(self.queue);
            let status = ffi::dkFenceWait(&mut fence, 2_000_000_000);
            if status != ffi::DkResult::Success || ffi::dkQueueIsInErrorState(self.queue) {
                let error = format!("FAIL {} fence={status:?}", v.name);
                let _ = checkpoint(&error);
                crate::report_error(&error);
                crate::horizon::immediate_exit();
            }
        }
        // SAFETY: The completed fence makes the uncached readback range available to the CPU.
        let pixels = unsafe { std::slice::from_raw_parts(slot.staging_cpu.add(READBACK), PIXELS * 4) };
        if let Some(i) = pixels.iter().zip(&v.expected).position(|(gpu, cpu)| gpu != cpu) {
            let error = format!(
                "FAIL {} pixel={} channel={} CPU={} GPU={}",
                v.name,
                i / 4,
                i % 4,
                v.expected[i],
                pixels[i]
            );
            checkpoint(&error)?;
            return Err(error);
        }
        Ok(())
    }
}
