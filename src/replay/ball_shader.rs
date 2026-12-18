//! Analytic sphere in one small OpenGL draw call. The replay still works
//! with the egui painter alone on older drivers and in headless tests.
use eframe::{
    egui::{self, Color32, Painter, Pos2, Rect, Vec2},
    egui_glow,
    glow::{self, HasContext},
};
use std::sync::Arc;

const VERTEX: &str = r#"#version 140
out vec2 uv;
void main() {
    vec2 p = vec2(gl_VertexID == 1 ? 3.0 : -1.0, gl_VertexID == 2 ? 3.0 : -1.0);
    uv = 2.0 * p;
    gl_Position = vec4(p, 0.0, 1.0);
}"#;

const FRAGMENT: &str = r#"#version 140
in vec2 uv;
out vec4 color;
void main() {
    float r = length(uv);
    float edge = max(fwidth(r), 0.002);
    float body = 1.0 - smoothstep(1.0-edge, 1.0+edge, r);
    vec3 n = vec3(uv, sqrt(max(0.0, 1.0 - dot(uv,uv))));
    vec3 light = normalize(vec3(-0.45,0.6,0.68));
    float diffuse = clamp(dot(n, light),0.0,1.0);
    vec3 blue = mix(vec3(0.01,0.20,0.66),vec3(0.09,0.86,1.0),diffuse);
    float gleam = pow(max(dot(n,normalize(vec3(-0.34,0.42,0.84))),0.0),15.);
    blue = mix(blue,vec3(0.91,1.0,1.0),gleam);
    float halo = (1.0 - body) * (1.0-smoothstep(0.86,2.0,r)) * 0.48;
    color = vec4(blue * body + vec3(0.05,0.72,1.0) * halo, body + halo);
}"#;

pub(super) struct BallShader {
    program: glow::Program,
    vao: glow::VertexArray,
}
impl BallShader {
    pub fn new(gl: &glow::Context) -> Result<Self, String> {
        // SAFETY: created with the current eframe context on the GUI thread.
        // Mark attached shaders for deletion immediately, including failures.
        unsafe {
            let program = gl.create_program()?;
            let compile = || {
                for (kind, source) in [
                    (glow::VERTEX_SHADER, VERTEX),
                    (glow::FRAGMENT_SHADER, FRAGMENT),
                ] {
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
                gl.link_program(program);
                if !gl.get_program_link_status(program) {
                    return Err(gl.get_program_info_log(program));
                }
                gl.create_vertex_array()
            };
            match compile() {
                Ok(vao) => Ok(Self { program, vao }),
                Err(error) => {
                    gl.delete_program(program);
                    Err(error)
                }
            }
        }
    }
    pub fn destroy(self, gl: &glow::Context) {
        // SAFETY: eframe calls on_exit while the same context is current.
        unsafe {
            gl.delete_vertex_array(self.vao);
            gl.delete_program(self.program);
        }
    }
}

pub(super) fn draw(
    p: &Painter,
    shader: Option<&BallShader>,
    center: Pos2,
    r: f32,
    estimated: bool,
) {
    let cyan = Color32::from_rgb(77, 213, 255);
    if estimated {
        p.circle_filled(center, r, cyan.gamma_multiply(0.3));
        p.circle_stroke(center, r, (1.6f32, cyan));
    } else if let Some(&BallShader { program, vao }) = shader {
        p.add(egui::PaintCallback {
            rect: Rect::from_center_size(center, Vec2::splat(r * 4.)),
            callback: Arc::new(egui_glow::CallbackFn::new(move |_, painter| {
                let gl = painter.gl();
                // SAFETY: egui_glow runs callbacks on the render thread, sets
                // the clipped viewport, then restores its own program and VAO.
                unsafe {
                    gl.use_program(Some(program));
                    gl.bind_vertex_array(Some(vao));
                    gl.draw_arrays(glow::TRIANGLES, 0, 3);
                    gl.bind_vertex_array(None);
                    gl.use_program(None);
                }
            })),
        });
    } else {
        for i in (0..5).rev() {
            p.circle_filled(center, r * (1. + i as f32 * 0.2), cyan.gamma_multiply(0.09));
        }
        let offset = egui::vec2(-0.32, -0.38) * r;
        p.circle_filled(center, r, Color32::from_rgb(6, 84, 199));
        p.circle_filled(
            center + offset * 0.34,
            r * 0.81,
            Color32::from_rgb(0, 164, 230),
        );
        p.circle_filled(center + offset * 0.74, r * 0.52, cyan);
        p.circle_filled(center + offset, r * 0.26, Color32::from_rgb(217, 250, 255));
    }
}
