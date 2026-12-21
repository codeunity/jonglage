//! Desktop scene pass. The egui window owns the context. Only the 3D panel
//! is resolution limited, so controls, labels and scores stay pixel sharp.
use super::{Stage, Xyz};
use eframe::{
    egui::{self, Color32},
    egui_glow,
    glow::{self as gl, HasContext},
};
use std::sync::{Arc, Mutex};

#[derive(Default)]
pub(in crate::replay) struct Surface {
    pub(in crate::replay) vertices: Vec<Vertex>,
    pub(in crate::replay) indices: Vec<u32>,
    overlay: usize,
}

// This layout is uploaded directly. All fields are fully initialized and
// there is no internal or trailing padding (including on 32-bit builds).
#[repr(C)]
pub(in crate::replay) struct Vertex {
    pub(in crate::replay) position: Xyz,
    normal: Xyz,
    pub(in crate::replay) color: [u8; 4],
    pub(in crate::replay) uv: [f32; 2],
}
const _: () = assert!(size_of::<Vertex>() == 36);

impl Surface {
    // Glass, shadows and thin joinery should tint opaque geometry without
    // occluding it. Compact solid indices in place and defer only overlays.
    pub(in crate::replay) fn sort_layers(&mut self) {
        let mut transparent = Vec::new();
        let mut solid = 0;
        for i in (0..self.indices.len()).step_by(3) {
            let triangle = &self.indices[i..i + 3];
            if triangle
                .iter()
                .any(|&i| self.vertices[i as usize].color[3] < 255)
            {
                transparent.extend_from_slice(triangle);
            } else {
                if i != solid {
                    self.indices.copy_within(i..i + 3, solid);
                }
                solid += 3;
            }
        }
        self.overlay = transparent.len();
        self.indices[solid..].copy_from_slice(&transparent);
    }
    pub(in crate::replay) fn push(&mut self, position: Xyz, normal: Xyz, color: Color32) -> u32 {
        let i = self.vertices.len() as u32;
        self.vertices.push(Vertex {
            position,
            normal,
            color: color.to_array(),
            uv: [-1., 0.],
        });
        i
    }
    pub(in crate::replay) fn quad(&mut self, [a, b, c, d]: [u32; 4]) {
        self.indices.extend_from_slice(&[a, b, c, a, c, d]);
    }
    pub(in crate::replay) fn panel(&mut self, points: [Xyz; 4], colors: [Color32; 4]) {
        let ids = std::array::from_fn(|i| self.push(points[i], [0.; 3], colors[i]));
        self.quad(ids);
    }
    // A ribbon in world units that faces the eye. Includes floorboard
    // seams, camera grid lines and the motion trace, all depth tested.
    pub(in crate::replay) fn line(&mut self, eye: Xyz, a: Xyz, b: Xyz, width: f32, ink: Color32) {
        let [x, y, z] = std::array::from_fn(|i| a[i] - b[i]);
        let [u, v, w] = std::array::from_fn(|i| eye[i] - a[i]);
        let normal = [y * w - z * v, z * u - x * w, x * v - y * u];
        let length = normal[0].hypot(normal[1]).hypot(normal[2]);
        if length < 1e-6 {
            return;
        }
        let edge =
            |p: Xyz, s: f32| std::array::from_fn(|i| p[i] + normal[i] * (s * width * 0.5 / length));
        self.panel(
            [edge(a, 1.), edge(a, -1.), edge(b, -1.), edge(b, 1.)],
            [ink; 4],
        );
    }
    pub(in crate::replay) fn shadow(&mut self, [x, _, z]: Xyz, rx: f32, rz: f32, alpha: f32) {
        let center = self.push(
            [x, 0.003, z],
            [0.; 3],
            super::office::CONTACT.gamma_multiply(alpha),
        );
        for i in 0..24 {
            let (s, c) = (i as f32 * std::f32::consts::TAU / 24.).sin_cos();
            self.push(
                [x + c * rx, 0.003, z + s * rz],
                [0.; 3],
                Color32::TRANSPARENT,
            );
            self.indices
                .extend_from_slice(&[center, center + 1 + i, center + 1 + (i + 1) % 24]);
        }
    }

    pub(super) fn ball(&mut self, p: Xyz, radius: f32) {
        let base = self.vertices.len() as u32;
        for i in 0..=14 {
            let (y, r) = ((i as f32 / 14. - 0.5) * std::f32::consts::PI).sin_cos();
            for j in 0..24 {
                let (s, c) = (j as f32 * std::f32::consts::TAU / 24.).sin_cos();
                let normal = [c * r, y, s * r];
                let world = std::array::from_fn(|k| p[k] + normal[k] * radius);
                let idx = self.push(world, normal, Color32::WHITE);
                self.vertices[idx as usize].uv = [-2., 0.];
                if i > 0 {
                    let next = base + 24 * i + (j + 1) % 24;
                    self.quad([idx - 24, next - 24, next, idx]);
                }
            }
        }
    }
}

const VERTEX: &str = r#"#version 140
in vec3 position;
in vec3 normal;
in vec4 albedo;
in vec2 texcoord;
uniform vec4 orbit;
uniform vec2 lens;
out vec3 n;
out vec3 eye;
out vec4 ink;
out vec2 uv;
void main(){
    vec3 p = position - vec3(0., 1., 3.6);
    float forward = dot(p.xz,orbit.xy);
    float depth = 12. + forward*orbit.w - p.y*orbit.z;
    vec2 screen = vec2(p.x*orbit.y-p.z*orbit.x,p.y*orbit.w+forward*orbit.z);
    // Perspective, +Z into the room. Keep depth precision for thin decals
    // and floor contacts. Camera target and focal length match Stage::screen.
    gl_Position = vec4(screen*lens, (65.*depth-128.)/63., depth);
    n = normal;
    eye = vec3(-12.*orbit.x*orbit.w,12.*orbit.z,-12.*orbit.y*orbit.w) - p;
    ink = albedo;
    uv = texcoord;
}"#;

const FRAGMENT: &str = r#"#version 140
in vec3 n;
in vec3 eye;
in vec4 ink;
in vec2 uv;
uniform sampler2D forest;
uniform vec3 daylight[5];
out vec4 color;
void main(){
    if (uv.x >= 0.) { color = texture(forest,uv); return; }
    if (dot(n,n)<0.001) { color = ink; return; }
    vec3 N = normalize(n);
    vec3 V = normalize(eye);
    if (uv.x < -1.5) {
        vec3 L = normalize(vec3(-0.54,0.78,-0.36));
        float ndl = max(dot(N,L),0.);
        float rim = pow(1.-clamp(dot(N,V),0.,1.),3.);
        float shine = max(dot(N,normalize(L+V)),0.);
        vec3 blue = mix(vec3(0.01,0.16,0.61),vec3(0.10,0.88,1.),ndl);
        color = vec4(mix(blue,vec3(0.98,1.,1.),pow(shine,19.)) + 0.1*rim,1.);
    } else {
        // Broad daylight, cool overhead fill and warm floor bounce. Match
        // people::daylight in the painter. Only the ball gets a glossy highlight.
        float wrap = 0.5 + 0.5*dot(N,daylight[0]);
        float window = wrap*wrap;
        float rim = pow(1.-min(abs(dot(N,V)),1.),3.);
        vec3 light = daylight[1] + N.y*daylight[2] + window*daylight[3];
        vec3 fill = daylight[4]*(0.12 + 0.88*window + rim);
        color = vec4(ink.rgb*light+(ink.a-ink.rgb)*fill,ink.a);
    }
}"#;

// Internal pixel budget varied only after sustained pressure or headroom.
// The GL timer result is always read asynchronously, never blocking eframe.
#[derive(Default)]
struct Budget {
    tier: usize,
    slow: u32,
    fast: u32,
}
impl Budget {
    fn size(&self, width: i32, height: i32) -> [i32; 2] {
        let max_pixels = [1280 * 720, 1088 * 612, 960 * 540, 800 * 450][self.tier] as f32;
        let scale = (max_pixels / (width as f32 * height as f32))
            .sqrt()
            .min(1.)
            .min(1600. / width.max(height) as f32);
        [width, height].map(|v| ((v as f32 * scale).round() as i32).max(1))
    }
    fn observe(&mut self, ns: u32) {
        self.slow = if ns > 7_000_000 {
            self.slow + 1
        } else {
            self.slow.saturating_sub(1)
        };
        self.fast = if ns < 3_000_000 { self.fast + 1 } else { 0 };
        if self.slow >= 12 {
            self.tier = (self.tier + 1).min(3);
            self.slow = 0;
        } else if self.fast >= 90 {
            self.tier = self.tier.saturating_sub(1);
            self.fast = 0;
        }
    }
}

pub(super) struct Viewport(Arc<Mutex<Option<Renderer>>>);
impl Viewport {
    pub(super) fn new(gl: &gl::Context) -> Result<Self, String> {
        if std::env::var_os("JONGLAGE_PAINTER_3D").is_some() {
            return Err("JONGLAGE_PAINTER_3D is set.".into());
        }
        let renderer = Renderer::new(gl)?;
        Ok(Self(Arc::new(Mutex::new(Some(renderer)))))
    }
    pub(super) fn active(&self) -> bool {
        self.0.lock().is_ok_and(|r| r.is_some())
    }
    pub(super) fn destroy(self, gl: &gl::Context) {
        if let Ok(mut resource) = self.0.lock()
            && let Some(r) = resource.take()
        {
            r.objects.destroy(gl);
        }
    }
    pub(super) fn draw(&self, stage: &Stage<'_>, room: Arc<Surface>, mut actors: Surface) {
        actors.sort_layers();
        let (sy, cy) = stage.view.yaw.sin_cos();
        let (sp, cp) = stage.view.pitch.sin_cos();
        let (w, h) = (stage.rect.width(), stage.rect.height());
        let f = w.min(h * 1.75) / 7.6 * stage.view.zoom * 24.;
        let camera = Camera {
            orbit: [sy, cy, sp, cp],
            lens: [f / w, f / h],
            daylight: super::people::daylight(stage.room.yaw),
        };
        let resource = self.0.clone();
        let forest = stage.forest;
        let ctx = stage.painter.ctx().clone();
        stage.painter.add(egui::PaintCallback {
            rect: stage.rect,
            callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
                let rect = info.viewport_in_pixels();
                if rect.width_px <= 0 || rect.height_px <= 0 {
                    return;
                }
                let Ok(mut slot) = resource.lock() else {
                    return;
                };
                let Some(renderer) = slot.as_mut() else {
                    return;
                };
                let target = [
                    rect.left_px,
                    rect.from_bottom_px,
                    rect.width_px,
                    rect.height_px,
                ];
                if let Err(message) = renderer.paint(
                    painter,
                    target,
                    &camera,
                    &room,
                    &actors,
                    forest.and_then(|id| painter.texture(id)),
                ) {
                    if let Some(renderer) = slot.take() {
                        renderer.objects.destroy(painter.gl());
                    }
                    eprintln!("Using the painter for 3D. {message}");
                    ctx.request_repaint();
                }
            })),
        });
    }
}
struct Camera {
    orbit: [f32; 4],
    lens: [f32; 2],
    daylight: [Xyz; 5],
}

#[derive(Default)]
struct Objects {
    program: Option<gl::Program>,
    framebuffer: Option<gl::Framebuffer>,
    resolve: Option<gl::Framebuffer>,
    attachments: Vec<gl::Renderbuffer>,
    buffers: Vec<gl::Buffer>,
    arrays: Vec<gl::VertexArray>,
    query: Option<gl::Query>,
}
impl Objects {
    fn destroy(self, gl: &gl::Context) {
        // SAFETY: invoked only with the creating GL context current, including
        // partial construction, unsuccessful resize and eframe's on_exit.
        unsafe {
            if let Some(p) = self.program {
                gl.delete_program(p);
            }
            if let Some(q) = self.query {
                gl.delete_query(q);
            }
            if let Some(fb) = self.framebuffer {
                gl.delete_framebuffer(fb);
            }
            if let Some(fb) = self.resolve {
                gl.delete_framebuffer(fb);
            }
            for rb in self.attachments {
                gl.delete_renderbuffer(rb);
            }
            for a in self.arrays {
                gl.delete_vertex_array(a);
            }
            for v in self.buffers {
                gl.delete_buffer(v);
            }
        }
    }
    fn batch(&mut self, gl: &gl::Context) -> Result<Batch, String> {
        // SAFETY: each successful allocation is registered for cleanup before
        // making the next fallible call.
        unsafe {
            let vao = gl.create_vertex_array()?;
            self.arrays.push(vao);
            let vertices = gl.create_buffer()?;
            self.buffers.push(vertices);
            let indices = gl.create_buffer()?;
            self.buffers.push(indices);
            Ok(Batch {
                vao,
                vertices,
                indices,
            })
        }
    }
}

struct Batch {
    vao: gl::VertexArray,
    vertices: gl::Buffer,
    indices: gl::Buffer,
}
impl Batch {
    fn draw(&self, gl: &gl::Context, mesh: &Surface, upload: Option<u32>) {
        if mesh.indices.is_empty() {
            return;
        }
        // SAFETY: the two slices reference initialized, contiguous, padding-free
        // Vertex and u32 data for the duration of buffer_data. Indices always
        // refer to vertices in this same surface. All objects belong to gl.
        unsafe {
            gl.bind_vertex_array(Some(self.vao));
            if let Some(usage) = upload {
                gl.bind_buffer(gl::ARRAY_BUFFER, Some(self.vertices));
                gl.buffer_data_u8_slice(
                    gl::ARRAY_BUFFER,
                    std::slice::from_raw_parts(
                        mesh.vertices.as_ptr().cast(),
                        size_of_val(mesh.vertices.as_slice()),
                    ),
                    usage,
                );
                gl.bind_buffer(gl::ELEMENT_ARRAY_BUFFER, Some(self.indices));
                gl.buffer_data_u8_slice(
                    gl::ELEMENT_ARRAY_BUFFER,
                    std::slice::from_raw_parts(
                        mesh.indices.as_ptr().cast(),
                        size_of_val(mesh.indices.as_slice()),
                    ),
                    usage,
                );
                for (i, size, ty, offset) in [
                    (0, 3, gl::FLOAT, 0),
                    (1, 3, gl::FLOAT, 12),
                    (2, 4, gl::UNSIGNED_BYTE, 24),
                    (3, 2, gl::FLOAT, 28),
                ] {
                    gl.enable_vertex_attrib_array(i);
                    gl.vertex_attrib_pointer_f32(i, size, ty, i == 2, 36, offset);
                }
            }
            let solid = mesh.indices.len() - mesh.overlay;
            gl.draw_elements(gl::TRIANGLES, solid as i32, gl::UNSIGNED_INT, 0);
            if mesh.overlay > 0 {
                gl.depth_mask(false);
                gl.draw_elements(
                    gl::TRIANGLES,
                    mesh.overlay as i32,
                    gl::UNSIGNED_INT,
                    (solid * size_of::<u32>()) as i32,
                );
                gl.depth_mask(true);
            }
        }
    }
}
struct Renderer {
    objects: Objects,
    room: Batch,
    actors: Batch,
    previous_room: Option<Arc<Surface>>,
    size: [i32; 2],
    multisampled: bool,
    orbit: gl::UniformLocation,
    lens: gl::UniformLocation,
    daylight: gl::UniformLocation,
    budget: Budget,
    pending: bool,
}
impl Renderer {
    fn new(gl: &gl::Context) -> Result<Self, String> {
        let mut objects = Objects::default();
        // SAFETY: called by initialize_gl with eframe's own context current.
        // No app/UI GL bindings are changed by allocating these objects.
        let result = (|| unsafe {
            let program = gl.create_program()?;
            objects.program = Some(program);
            for (kind, source) in [(gl::VERTEX_SHADER, VERTEX), (gl::FRAGMENT_SHADER, FRAGMENT)] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, source);
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let error = gl.get_shader_info_log(shader);
                    gl.delete_shader(shader);
                    return Err(error);
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            for (i, attr) in ["position", "normal", "albedo", "texcoord"]
                .into_iter()
                .enumerate()
            {
                gl.bind_attrib_location(program, i as u32, attr);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            let uniform = |name| {
                gl.get_uniform_location(program, name)
                    .ok_or_else(|| format!("Missing scene uniform {name}"))
            };
            let orbit = uniform("orbit")?;
            let lens = uniform("lens")?;
            let daylight = uniform("daylight[0]")?;
            objects.framebuffer = Some(gl.create_framebuffer()?);
            objects.attachments.push(gl.create_renderbuffer()?);
            objects.attachments.push(gl.create_renderbuffer()?);
            let v = gl.version();
            if !v.is_embedded && (v.major, v.minor) >= (3, 3) {
                objects.query = gl.create_query().ok();
            }
            // Only enable antialiasing when GPU time can be measured. A
            // sustained slowdown first switches to single-sample rendering.
            if objects.query.is_some() && gl.get_parameter_i32(gl::MAX_SAMPLES) >= 4 {
                objects.resolve = Some(gl.create_framebuffer()?);
                objects.attachments.push(gl.create_renderbuffer()?);
            }
            let room = objects.batch(gl)?;
            let actors = objects.batch(gl)?;
            Ok(Self {
                objects: std::mem::take(&mut objects),
                room,
                actors,
                orbit,
                lens,
                daylight,
                previous_room: None,
                size: [0, 0],
                multisampled: false,
                budget: Budget::default(),
                pending: false,
            })
        })();
        if result.is_err() {
            objects.destroy(gl);
        }
        result
    }

    fn resize(&mut self, gl: &gl::Context, size: [i32; 2]) -> Result<(), String> {
        let multisampled = self.objects.resolve.is_some() && self.budget.tier == 0;
        if self.size == size && self.multisampled == multisampled {
            return Ok(());
        }
        // SAFETY: the private framebuffer is already bound. Invalid or
        // unsupported attachment combinations trigger the painter fallback.
        unsafe {
            let previous = gl.get_parameter_renderbuffer(gl::RENDERBUFFER_BINDING);
            for (i, format, attachment) in [
                (0, gl::RGBA8, gl::COLOR_ATTACHMENT0),
                (1, gl::DEPTH_COMPONENT24, gl::DEPTH_ATTACHMENT),
            ] {
                let buffer = Some(self.objects.attachments[i]);
                gl.bind_renderbuffer(gl::RENDERBUFFER, buffer);
                if multisampled {
                    gl.renderbuffer_storage_multisample(
                        gl::RENDERBUFFER,
                        4,
                        format,
                        size[0],
                        size[1],
                    );
                } else {
                    gl.renderbuffer_storage(gl::RENDERBUFFER, format, size[0], size[1]);
                }
                gl.framebuffer_renderbuffer(gl::FRAMEBUFFER, attachment, gl::RENDERBUFFER, buffer);
            }
            gl.bind_renderbuffer(gl::RENDERBUFFER, previous);
            if gl.check_framebuffer_status(gl::FRAMEBUFFER) != gl::FRAMEBUFFER_COMPLETE {
                return Err("The driver does not support a depth-tested scene target.".into());
            }
            if multisampled {
                gl.bind_framebuffer(gl::FRAMEBUFFER, self.objects.resolve);
                let buffer = Some(self.objects.attachments[2]);
                gl.bind_renderbuffer(gl::RENDERBUFFER, buffer);
                gl.renderbuffer_storage(gl::RENDERBUFFER, gl::RGBA8, size[0], size[1]);
                gl.framebuffer_renderbuffer(
                    gl::FRAMEBUFFER,
                    gl::COLOR_ATTACHMENT0,
                    gl::RENDERBUFFER,
                    buffer,
                );
                gl.bind_renderbuffer(gl::RENDERBUFFER, previous);
                let status = gl.check_framebuffer_status(gl::FRAMEBUFFER);
                gl.bind_framebuffer(gl::FRAMEBUFFER, self.objects.framebuffer);
                if status != gl::FRAMEBUFFER_COMPLETE {
                    return Err("Multisample resolve unsupported.".into());
                }
            }
        }
        self.size = size;
        self.multisampled = multisampled;
        Ok(())
    }

    fn paint(
        &mut self,
        painter: &egui_glow::Painter,
        [x, y, w, h]: [i32; 4],
        camera: &Camera,
        room: &Arc<Surface>,
        actors: &Surface,
        forest: Option<gl::Texture>,
    ) -> Result<(), String> {
        let gl = painter.gl();
        let original = painter.intermediate_fbo();
        // SAFETY: inside the render thread's egui_glow paint callback only.
        // egui sets the scissor, premultiplied blending, texture unit zero and
        // disables culling. It rebinds its program, viewport and VAO on return.
        // Restore the FBO and the remaining state explicitly before returning.
        unsafe {
            if let Some(q) = self.objects.query
                && self.pending
                && gl.get_query_parameter_u32(q, gl::QUERY_RESULT_AVAILABLE) != 0
            {
                self.budget
                    .observe(gl.get_query_parameter_u32(q, gl::QUERY_RESULT));
                self.pending = false;
            }
            gl.bind_framebuffer(gl::FRAMEBUFFER, self.objects.framebuffer);
            if let Err(message) = self.resize(gl, self.budget.size(w, h)) {
                gl.bind_framebuffer(gl::FRAMEBUFFER, original);
                return Err(message);
            }
            let old_buffer = gl.get_parameter_buffer(gl::ARRAY_BUFFER_BINDING);
            let old_tex = gl.get_parameter_texture(gl::TEXTURE_BINDING_2D);
            let old_func = gl.get_parameter_i32(gl::DEPTH_FUNC) as u32;
            let old_mask = gl.get_parameter_bool(gl::DEPTH_WRITEMASK);
            let timed = self.objects.query.filter(|_| !self.pending);
            if let Some(q) = timed {
                gl.begin_query(gl::TIME_ELAPSED, q);
            }
            let [rw, rh] = self.size;
            gl.disable(gl::SCISSOR_TEST);
            gl.viewport(0, 0, rw, rh);
            gl.enable(gl::DEPTH_TEST);
            gl.depth_func(gl::LEQUAL);
            gl.depth_mask(true);
            gl.clear_buffer_f32_slice(gl::COLOR, 0, &[0.047, 0.102, 0.149, 1.]);
            gl.clear_buffer_f32_slice(gl::DEPTH, 0, &[1.]);
            gl.use_program(self.objects.program);
            gl.uniform_4_f32_slice(Some(&self.orbit), &camera.orbit);
            gl.uniform_2_f32_slice(Some(&self.lens), &camera.lens);
            gl.uniform_3_f32_slice(Some(&self.daylight), camera.daylight.as_flattened());
            gl.bind_texture(gl::TEXTURE_2D, forest);
            let changed = self
                .previous_room
                .as_ref()
                .is_none_or(|last| !Arc::ptr_eq(last, room));
            self.room.draw(gl, room, changed.then_some(gl::STATIC_DRAW));
            if changed {
                self.previous_room = Some(room.clone());
            }
            self.actors.draw(gl, actors, Some(gl::STREAM_DRAW));
            gl.bind_buffer(gl::ARRAY_BUFFER, old_buffer);
            gl.bind_texture(gl::TEXTURE_2D, old_tex);
            gl.depth_mask(old_mask);
            gl.depth_func(old_func);
            gl.disable(gl::DEPTH_TEST);
            if self.multisampled {
                // OpenGL requires a same-size resolve before the final
                // upsample into egui's (possibly clipped) viewport.
                gl.bind_framebuffer(gl::DRAW_FRAMEBUFFER, self.objects.resolve);
                gl.blit_framebuffer(
                    0,
                    0,
                    rw,
                    rh,
                    0,
                    0,
                    rw,
                    rh,
                    gl::COLOR_BUFFER_BIT,
                    gl::NEAREST,
                );
                gl.bind_framebuffer(gl::READ_FRAMEBUFFER, self.objects.resolve);
            }
            gl.enable(gl::SCISSOR_TEST);
            gl.bind_framebuffer(gl::DRAW_FRAMEBUFFER, original);
            gl.blit_framebuffer(
                0,
                0,
                rw,
                rh,
                x,
                y,
                x + w,
                y + h,
                gl::COLOR_BUFFER_BIT,
                gl::LINEAR,
            );
            gl.bind_framebuffer(gl::READ_FRAMEBUFFER, original);
            if timed.is_some() {
                gl.end_query(gl::TIME_ELAPSED);
                self.pending = true;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn transparency_cannot_write_over_an_opaque_floor_or_foot() {
        let mut mesh = Surface::default();
        mesh.panel([[0.; 3]; 4], [Color32::from_black_alpha(127); 4]);
        mesh.panel([[0.; 3]; 4], [Color32::WHITE; 4]);
        mesh.shadow([0.; 3], 0.2, 0.2, 0.55);
        mesh.sort_layers();
        assert_eq!(mesh.overlay, 6 + 24 * 3);
        assert_eq!(&mesh.indices[..6], &[4, 5, 6, 4, 6, 7]);
        assert_eq!(&mesh.indices[6..12], &[0, 1, 2, 0, 2, 3]);
        assert!(mesh.indices[12..].iter().all(|&i| i >= 8));
    }

    #[test]
    fn only_sustained_gpu_load_changes_the_pixel_budget() {
        let mut budget = Budget::default();
        assert_eq!(budget.size(3840, 2160), [1280, 720]);
        assert_eq!(budget.size(600, 415), [600, 415]);
        assert_eq!(budget.size(80, 4000), [32, 1600]);
        budget.observe(100_000_000);
        for _ in 0..15 {
            budget.observe(3_500_000);
        }
        assert_eq!(budget.tier, 0);
        for _ in 0..100 {
            budget.observe(11_000_000);
        }
        assert_eq!(budget.size(3840, 2160), [800, 450]);
        for _ in 0..89 {
            budget.observe(1_000_000);
        }
        assert_eq!(budget.tier, 3);
        budget.observe(1_000_000);
        assert_eq!(budget.tier, 2);
    }

    #[test]
    fn ball_silhouette_has_finite_positions_and_unit_normals() {
        let mut surface = Surface::default();
        surface.ball([0., 0.082, 3.], 0.082);
        assert!(
            surface
                .indices
                .iter()
                .all(|i| (*i as usize) < surface.vertices.len())
        );
        for v in surface.vertices {
            assert!(v.position[1] >= 0.);
            let [x, y, z] = v.normal;
            assert!((x.hypot(y).hypot(z) - 1.).abs() < 1e-5);
        }
    }
}
