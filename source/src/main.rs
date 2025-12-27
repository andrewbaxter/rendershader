use {
    aargvark::{
        Aargvark,
        vark,
    },
    flowcontrol::ta_return,
    glam::vec2,
    loga::{
        DebugDisplay,
        ResultContext,
        ea,
        fatal,
    },
    std::{
        path::PathBuf,
        process::Stdio,
        sync::mpsc,
    },
    tokio::{
        fs::{
            read_to_string,
        },
        io::AsyncWriteExt,
        process::Command,
    },
    wgpu::{
        ShaderModuleDescriptor,
        util::DeviceExt,
    },
};

mod shader_gen;

#[tokio::main(flavor = "current_thread")]
async fn main() {
    match async {
        ta_return!((), loga::Error);

        #[derive(Aargvark)]
        struct Args {
            #[vark(flag = "--input")]
            input: PathBuf,
            #[vark(flag = "--width")]
            width: usize,
            #[vark(flag = "--height")]
            height: usize,
            #[vark(flag = "--duration")]
            duration: f32,
            #[vark(flag = "--fps")]
            fps: f32,
            #[vark(flag = "--output")]
            output: PathBuf,
        }

        let args = vark::<Args>();

        // Prep rendering
        let (device, queue) =
            wgpu::Instance::default()
                .request_adapter(&wgpu::RequestAdapterOptions::default())
                .await
                .unwrap()
                .request_device(&wgpu::DeviceDescriptor {
                    label: None,
                    required_features: wgpu::Features::empty(),
                    required_limits: wgpu::Limits::downlevel_defaults(),
                    experimental_features: wgpu::ExperimentalFeatures::disabled(),
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                    trace: wgpu::Trace::Off,
                })
                .await
                .unwrap();
        let render_target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: args.width as u32,
                height: args.height as u32,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba16Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[wgpu::TextureFormat::Rgba16Float],
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&shader_gen::src::base::create_pipeline_layout(&device)),
            vertex: shader_gen::src::base::vertex_state(
                &shader_gen::src::base::create_shader_module_embed_source(&device),
                &shader_gen::src::base::main_entry(wgpu::VertexStepMode::Vertex),
            ),
            fragment: Some(wgpu::FragmentState {
                module: &device.create_shader_module(ShaderModuleDescriptor {
                    label: Some("Frag"),
                    source: {
                        let source = read_to_string(&args.input).await.context("Error reading input shader")?;
                        match args.input.extension().map(|x| x.as_encoded_bytes()) {
                            Some(b"glsl") | Some(b"frag") => {
                                let mut source = source;
                                if let Some(source0) = source.strip_prefix("#version 300 es\n") {
                                    // Hack to make 300 es glsl shader good enough to use with wgpu/naga
                                    let mut binding_count = 0;
                                    source =
                                        regex::Regex::new("(?m)^uniform ")
                                            .unwrap()
                                            .replace_all(&source0, |caps: &regex::Captures| {
                                                let out =
                                                    format!(
                                                        "layout (binding={}) {}",
                                                        binding_count,
                                                        caps.get_match().as_str()
                                                    );
                                                binding_count += 1;
                                                return out;
                                            })
                                            .to_string();
                                }
                                wgpu::ShaderSource::Glsl {
                                    stage: wgpu::naga::ShaderStage::Fragment,
                                    defines: &[],
                                    shader: source.into(),
                                }
                            },
                            Some(b"wgsl") => {
                                wgpu::ShaderSource::Wgsl(source.into())
                            },
                            other => {
                                return Err(
                                    loga::err(
                                        &format!(
                                            "Unsupported shader file extension [{:?}]",
                                            other.map(String::from_utf8_lossy)
                                        ),
                                    ),
                                );
                            },
                        }
                    },
                }),
                entry_point: Some("main"),
                compilation_options: Default::default(),
                targets: &[Some(wgpu::TextureFormat::Rgba16Float.into())],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });
        let stride = args.width * 8;
        let row_size_bytes = stride.next_multiple_of(256);
        let output_buf_gpu = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Download frame result"),
            size: (row_size_bytes * args.height) as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let vertex_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Verts"),
            contents: bytemuck::cast_slice(&vec![
                //. .
                shader_gen::src::base::VertexInput { position: vec2(-1., -1.) },
                shader_gen::src::base::VertexInput { position: vec2(1., -1.) },
                shader_gen::src::base::VertexInput { position: vec2(1., 1.) },
                shader_gen::src::base::VertexInput { position: vec2(-1., 1.) },
            ]),
            usage: wgpu::BufferUsages::VERTEX,
        });
        let index_buf;
        let index_buf_len;
        {
            let index_data = vec![0 as u16, 1, 2, 2, 3, 0];
            index_buf_len = index_data.len();
            index_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Index Buffer"),
                contents: bytemuck::cast_slice(&index_data),
                usage: wgpu::BufferUsages::INDEX,
            });
        }
        let buf_uniform_reso = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Resolution"),
            contents: bytemuck::cast_slice(&[glam::vec2(args.width as f32, args.height as f32)]),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let buf_uniform_time = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Time"),
            contents: bytemuck::cast_slice(&[0. as f32]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        // Start background ffmpeg
        let mut ffmpeg_args = Command::new("ffmpeg");

        //. ffmpeg_args.arg("-r").arg(args.fps.to_string());
        ffmpeg_args.arg("-f").arg("rawvideo");
        if !cfg!(target_endian = "little") {
            panic!();
        }
        ffmpeg_args.arg("-pixel_format").arg("rgbaf16le");
        ffmpeg_args.arg("-framerate").arg(args.fps.to_string());
        ffmpeg_args.arg("-video_size").arg(&format!("{}x{}", args.width, args.height));
        ffmpeg_args.arg("-i").arg("-");
        ffmpeg_args.arg("-threads").arg("0");
        ffmpeg_args.arg("-preset").arg("fast");
        ffmpeg_args.arg("-y");
        ffmpeg_args.arg("-pixel_format").arg("yuv420p");
        ffmpeg_args.arg("-crf").arg("18");
        ffmpeg_args.arg("-filter:v").arg("vflip");
        ffmpeg_args.arg(&args.output);
        ffmpeg_args.stdin(Stdio::piped());
        let mut ffmpeg =
            ffmpeg_args
                .spawn()
                .context_with("Error spawning ffmpeg to encode video", ea!(command = ffmpeg_args.dbg_str()))?;
        let mut ffmpeg_in = ffmpeg.stdin.take().unwrap();

        // Render
        let frames = (args.duration * args.fps).ceil() as usize;
        let mut output_frame_buf = Vec::<u8>::with_capacity(stride * args.height);
        for f in 0 .. frames {
            queue.write_buffer(&buf_uniform_time, 0, bytemuck::cast_slice(&[(f as f32) / args.fps]));
            let mut command_encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            {
                let mut render_pass = command_encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &render_target.create_view(&wgpu::TextureViewDescriptor::default()),
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: None,
                });
                shader_gen::src::base::WgpuBindGroup0::from_bindings(
                    &device,
                    shader_gen::src::base::WgpuBindGroup0Entries::new(
                        shader_gen::src::base::WgpuBindGroup0EntriesParams {
                            in_time: buf_uniform_time.as_entire_buffer_binding(),
                            in_reso: buf_uniform_reso.as_entire_buffer_binding(),
                        },
                    ),
                ).set(&mut render_pass);
                render_pass.set_pipeline(&pipeline);
                render_pass.set_index_buffer(index_buf.slice(..), wgpu::IndexFormat::Uint16);
                render_pass.set_vertex_buffer(0, vertex_buf.slice(..));
                render_pass.draw_indexed(0 .. index_buf_len as u32, 0, 0 .. 1)
            }
            command_encoder.copy_texture_to_buffer(
                //. .
                wgpu::TexelCopyTextureInfo {
                    texture: &render_target,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &output_buf_gpu,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row_size_bytes as u32),
                        rows_per_image: Some(args.height as u32),
                    },
                },
                wgpu::Extent3d {
                    width: args.width as u32,
                    height: args.height as u32,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(Some(command_encoder.finish()));
            let buffer_slice = output_buf_gpu.slice(..);
            let (frame_tx, frame_rx) = mpsc::channel();
            buffer_slice.map_async(wgpu::MapMode::Read, move |r| frame_tx.send(r).unwrap());
            device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
            frame_rx.recv().unwrap().context("Error reading buffer from gpu")?;
            output_frame_buf.clear();
            {
                let view = buffer_slice.get_mapped_range();
                for row in view.chunks_exact(row_size_bytes) {
                    output_frame_buf.extend_from_slice(&row[0 .. row_size_bytes]);
                }
            }
            ffmpeg_in.write_all(&output_frame_buf).await.context("Error writing frame to temp file")?;
            output_buf_gpu.unmap();
        }
        ffmpeg_in.flush().await.context("Error flushing raw frame temp data")?;
        drop(ffmpeg_in);

        // Wait for ffmpeg to finish
        let res = ffmpeg.wait().await.context_with("ffmpeg failed with error", ea!(command = ffmpeg_args.dbg_str()))?;
        if !res.success() {
            return Err(loga::err(format!("ffmpeg exited with bad code: {:?}", res)));
        }
        return Ok(());
    }.await {
        Ok(_) => { },
        Err(e) => {
            fatal(e);
        },
    }
}
