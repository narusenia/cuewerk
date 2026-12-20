//! Editor-only: draws the scene nodes in the 3D view, as their icon (always facing the camera) and, for zones,
//! the radius and the blend distance as circles.

use godot::classes::{EditorNode3DGizmo, EditorNode3DGizmoPlugin, EditorPlugin, IEditorNode3DGizmoPlugin, IEditorPlugin, Image, ImageTexture, Node3D};
use godot::prelude::*;

use crate::scene::CuewerkZone3D;

/// 3D node class, and its icon (kept in the library so the gizmos need no file in the game project).
const ICONS: [(&str, &str); 3] = [
    ("CuewerkSpeaker3D", include_str!("../demo/icons/CuewerkSpeaker3D.svg")),
    ("CuewerkListener3D", include_str!("../demo/icons/CuewerkListener3D.svg")),
    ("CuewerkZone3D", include_str!("../demo/icons/CuewerkZone3D.svg")),
];

#[derive(GodotClass)]
#[class(tool, init, base = EditorPlugin)]
pub struct CuewerkGizmoPlugin {
    gizmos: Option<Gd<CuewerkGizmos>>,
    base: Base<EditorPlugin>,
}

#[godot_api]
impl IEditorPlugin for CuewerkGizmoPlugin {
    fn enter_tree(&mut self) {
        let mut g = CuewerkGizmos::new_gd();
        for (class, svg) in ICONS {
            let mut img = Image::new_gd();
            // 64 px from the 512 px source, like the Unity icons.
            img.load_svg_from_string_ex(svg).scale(0.125).done();
            if let Some(tex) = ImageTexture::create_from_image(&img) {
                g.create_icon_material(class, &tex);
            }
        }
        g.create_material("zone", Color::from_rgba(0.2, 0.65, 1.0, 1.0));
        g.create_material("zone_blend", Color::from_rgba(0.2, 0.65, 1.0, 0.5));
        self.base_mut().add_node_3d_gizmo_plugin(&g);
        self.gizmos = Some(g);
    }
    fn exit_tree(&mut self) {
        if let Some(g) = self.gizmos.take() {
            self.base_mut().remove_node_3d_gizmo_plugin(&g);
        }
    }
}

#[derive(GodotClass)]
#[class(tool, init, base = EditorNode3DGizmoPlugin)]
pub struct CuewerkGizmos {
    base: Base<EditorNode3DGizmoPlugin>,
}

#[godot_api]
impl IEditorNode3DGizmoPlugin for CuewerkGizmos {
    fn get_gizmo_name(&self) -> GString {
        "Cuewerk".into()
    }
    fn has_gizmo(&self, node: Option<Gd<Node3D>>) -> bool {
        node.is_some_and(|n| ICONS.iter().any(|(c, _)| n.is_class(*c)))
    }
    fn redraw(&mut self, gizmo: Option<Gd<EditorNode3DGizmo>>) {
        let Some(mut gizmo) = gizmo else { return };
        gizmo.clear();
        let Some(node) = gizmo.get_node_3d() else { return };
        let Some((class, _)) = ICONS.iter().find(|(c, _)| node.is_class(*c)) else { return };
        if let Some(m) = self.base_mut().get_material_ex(*class).gizmo(&gizmo).done() {
            gizmo.add_unscaled_billboard_ex(&m).default_scale(0.05).done();
        }
        if let Ok(zone) = node.try_cast::<CuewerkZone3D>() {
            let (radius, blend) = zone.bind().extent();
            for (r, name) in [(radius, "zone"), (radius + blend.max(0.0), "zone_blend")] {
                if let Some(m) = self.base_mut().get_material_ex(name).gizmo(&gizmo).done() {
                    gizmo.add_lines(&circles(r), &m);
                }
            }
        }
    }
}

/// Three circles of radius `r` around the origin, in the XY, XZ and YZ planes, as line segment pairs.
fn circles(r: f32) -> PackedVector3Array {
    const N: usize = 64;
    let mut out = PackedVector3Array::new();
    for plane in 0..3 {
        for i in 0..N {
            for j in [i, i + 1] {
                let a = j as f32 / N as f32 * std::f32::consts::TAU;
                let (s, c) = (a.sin() * r, a.cos() * r);
                out.push(match plane {
                    0 => Vector3::new(c, s, 0.0),
                    1 => Vector3::new(c, 0.0, s),
                    _ => Vector3::new(0.0, c, s),
                });
            }
        }
    }
    out
}
