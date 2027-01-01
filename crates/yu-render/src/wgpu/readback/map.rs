use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::core::Surface;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::readback::ReadbackCache;

pub(crate) struct CopyRegionRect {
    pub origin_x: u32,
    pub origin_y: u32,
    pub width: u32,
    pub height: u32,
}

impl ReadbackCache {
    pub(crate) fn record_copy(
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        buffer: &wgpu::Buffer,
        width: u32,
        height: u32,
        padded_row: u64,
    ) -> Result<(), Diag> {
        Self::record_copy_region(
            encoder,
            texture,
            buffer,
            CopyRegionRect {
                origin_x: 0,
                origin_y: 0,
                width,
                height,
            },
            padded_row,
        )
    }

    pub(crate) fn record_copy_region(
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
        buffer: &wgpu::Buffer,
        params: CopyRegionRect,
        padded_row: u64,
    ) -> Result<(), Diag> {
        let CopyRegionRect {
            origin_x,
            origin_y,
            width,
            height,
        } = params;
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: origin_x,
                    y: origin_y,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(u32::try_from(padded_row).map_err(|_| {
                        Diag::fatal(code::READBACK, Boundary::Platform).with_detail("readback row stride exceeds u32")
                    })?),
                    rows_per_image: Some(height),
                },
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        Ok(())
    }

    pub(crate) fn try_collect(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if ctx.device.poll(wgpu::PollType::Poll).is_err() {
            return Ok(());
        }
        let Some(receiver) = self.receiver.as_ref() else {
            return Ok(());
        };
        match receiver.try_recv() {
            Ok(Ok(())) => {}
            Ok(Err(err)) => {
                self.receiver = None;
                return Err(Diag::fatal(code::READBACK, Boundary::Platform)
                    .with_detail(format!("readback buffer map failed: {err}")));
            }
            Err(mpsc::TryRecvError::Empty) => return Ok(()),
            Err(mpsc::TryRecvError::Disconnected) => {
                self.receiver = None;
                return Err(Diag::fatal(code::READBACK, Boundary::Platform).with_detail("readback map callback lost"));
            }
        }
        self.receiver = None;
        if let Some(surface) = self.take_mapped()? {
            self.last = Some(Arc::clone(&surface));
        }
        Ok(())
    }

    fn take_mapped(&self) -> Result<Option<Arc<Surface>>, Diag> {
        let (Some(buffer), Some((width, height, padded_row))) = (self.buffer.as_ref(), self.layout) else {
            return Ok(None);
        };
        let surface = {
            let slice = buffer.slice(..padded_row * u64::from(height));
            let mapped = slice.get_mapped_range().map_err(|error| {
                Diag::fatal(code::READBACK, yu_diag::Boundary::Platform)
                    .with_detail(format!("readback buffer map failed: {error}"))
            })?;
            let unpadded_row = u64::from(width) * 4;
            let mut rgba = Vec::with_capacity((unpadded_row * u64::from(height)) as usize);
            for row in 0..height as usize {
                let start = row * padded_row as usize;
                let end = start + unpadded_row as usize;
                rgba.extend_from_slice(&mapped[start..end]);
            }
            drop(mapped);
            Arc::new(Surface { width, height, rgba })
        };
        buffer.unmap();
        Ok(Some(surface))
    }

    pub(crate) fn collect_blocking(&mut self, ctx: &GpuContext) -> Result<Option<Arc<Surface>>, Diag> {
        if self.buffer.is_none() || self.layout.is_none() {
            return Ok(None);
        }

        let Some((_, height, padded_row)) = self.layout else {
            return Ok(None);
        };
        if self.receiver.is_none()
            && let Some(buffer) = self.buffer.as_ref()
        {
            let slice = buffer.slice(..padded_row * u64::from(height));
            let (sender, receiver) = mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |result| {
                let _ = sender.send(result);
            });
            self.receiver = Some(receiver);
        }
        self.poll_wait(ctx)?;
        if let Some(receiver) = self.receiver.as_ref() {
            receiver
                .recv()
                .map_err(|_| Diag::fatal(code::READBACK, Boundary::Platform).with_detail("readback map callback lost"))?
                .map_err(|err| {
                    Diag::fatal(code::READBACK, Boundary::Platform)
                        .with_detail(format!("readback buffer map failed: {err}"))
                })?;
            self.receiver = None;
        }
        self.take_mapped()
    }

    fn poll_wait(&self, ctx: &GpuContext) -> Result<(), Diag> {
        Self::wait_for(ctx, self.submission.clone(), self.wait_timeout)
    }

    pub(crate) fn wait_for(
        ctx: &GpuContext,
        submission: Option<wgpu::SubmissionIndex>,
        timeout: Duration,
    ) -> Result<(), Diag> {
        let Some(submission) = submission else {
            return Err(
                Diag::fatal(code::READBACK, Boundary::Platform).with_detail("the GPU rejected the readback submission")
            );
        };
        ctx.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission.clone()),
                timeout: Some(timeout),
            })
            .map(|_| ())
            .map_err(|err| match err {
                wgpu::PollError::Timeout => Diag::recoverable(code::READBACK, Boundary::Platform).with_detail(format!(
                    "GPU readback submission {submission:?} did not complete within {timeout:?}"
                )),
                other => Diag::fatal(code::READBACK, Boundary::Platform)
                    .with_detail(format!("waiting for GPU readback failed: {other}")),
            })
    }
}
