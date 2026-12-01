// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The programs in WebGL 2's GLSL ES 3.00, translated from their WGSL at
//! build time (`build.rs`; docs/architecture/rendering.md, Shaders).

// Until the GL renderer links them (#475).
#![allow(dead_code)]

/// One entry point of a program.
#[derive(Debug)]
pub struct Stage {
    /// The WGSL file's name, without `.wgsl`.
    pub module: &'static str,
    /// The entry point's name.
    pub entry: &'static str,
    /// A vertex stage, else a fragment stage.
    pub vertex: bool,
    /// Requires `OCULUS_multiview` / `OVR_multiview2` (`layout(num_views = 2) in;`).
    pub multiview: bool,
    pub source: &'static str,
    /// Its samplers: each a texture, with the sampler it is read through.
    pub textures: &'static [Sampled],
    /// Its uniform blocks.
    pub blocks: &'static [Block],
}

/// A GLSL sampler: the WGSL texture and sampler it combines, as (group,
/// binding).
#[derive(Debug)]
pub struct Sampled {
    pub name: &'static str,
    pub texture: (u32, u32),
    pub sampler: Option<(u32, u32)>,
}

/// A GLSL uniform block and the WGSL uniform buffer it is, as (group,
/// binding).
#[derive(Debug)]
pub struct Block {
    pub name: &'static str,
    pub binding: (u32, u32),
}

include!(concat!(env!("OUT_DIR"), "/shaders.rs"));

/// The entry point `entry` of the program `module`.
pub fn stage(module: &str, entry: &str) -> Option<&'static Stage> {
    STAGES
        .iter()
        .find(|s| s.module == module && s.entry == entry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_point_is_glsl_es_300() {
        assert!(STAGES.len() > 20, "{} stages", STAGES.len());
        for s in STAGES {
            assert!(
                s.source.starts_with("#version 300 es\n"),
                "{} {}",
                s.module,
                s.entry
            );
            if s.module == "world" {
                assert!(
                    !s.source.contains("naga_vs_first_instance"),
                    "world {} unexpectedly uses naga_vs_first_instance:\n{}",
                    s.entry,
                    s.source
                );
            }
        }
        let ui = stage("ui", "fs").expect("ui fs");
        assert!(!ui.vertex);
        assert_eq!(ui.textures.len(), 1);
        assert_eq!(ui.textures[0].texture, (0, 0));
        assert_eq!(ui.textures[0].sampler, Some((0, 1)));
        assert!(
            STAGES
                .iter()
                .any(|s| s.module == "world" && !s.vertex && s.textures.len() > 2)
        );
    }

    #[test]
    fn uniform_blocks_name_their_buffers() {
        let ramp = stage("ramp", "fs_ramp").expect("ramp fs");
        assert_eq!(ramp.blocks.len(), 1);
        assert_eq!(ramp.blocks[0].binding, (0, 0));
    }

    #[test]
    fn multiview_entry_points_emit_ovr_multiview2_layout_and_leave_single_view_clean() {
        let mut mv_count = 0usize;
        for s in STAGES {
            if s.entry.ends_with("_mv") {
                mv_count += 1;
                assert!(s.multiview && s.vertex, "{} {}", s.module, s.entry);
                assert!(
                    s.source.contains("#extension GL_OVR_multiview2 : require"),
                    "{} {} missing GL_OVR_multiview2:\n{}",
                    s.module,
                    s.entry,
                    s.source
                );
                assert!(
                    s.source.contains("layout(num_views = 2) in;"),
                    "{} {} missing num_views = 2:\n{}",
                    s.module,
                    s.entry,
                    s.source
                );
                assert!(
                    s.source.contains("gl_ViewID_OVR"),
                    "{} {} missing gl_ViewID_OVR:\n{}",
                    s.module,
                    s.entry,
                    s.source
                );
            } else {
                assert!(!s.multiview, "{} {}", s.module, s.entry);
                assert!(
                    !s.source.contains("GL_OVR_multiview2") && !s.source.contains("num_views"),
                    "{} {} unexpectedly emitted multiview directives:\n{}",
                    s.module,
                    s.entry,
                    s.source
                );
            }
        }
        for (module, entry) in [
            ("world", "vs_lmap_mv"),
            ("world", "vs_terrain_mv"),
            ("world", "vs_vert_mv"),
            ("world", "vs_tree_mv"),
            ("world", "vs_wmark_mv"),
            ("world", "vs_simple_mv"),
            ("world", "vs_lplanes_mv"),
            ("world", "vs_model_mv"),
            ("world", "vs_model_env_mv"),
            ("world", "vs_model_simple_mv"),
            ("world", "vs_model_lplanes_mv"),
            ("world", "vs_light_lmap_mv"),
            ("world", "vs_light_vert_mv"),
            ("world", "vs_light_wmark_mv"),
            ("world", "vs_light_tree_mv"),
            ("world", "vs_light_model_mv"),
            ("sky", "vs_sky_mv"),
            ("sky", "vs_clouds_mv"),
            ("sky", "vs_sun_mv"),
            ("details", "vs_still_mv"),
            ("details", "vs_wave1_mv"),
            ("details", "vs_wave2_mv"),
            ("billboards", "vs_lod_mv"),
            ("particle", "vs_particle_mv"),
            ("xr", "vs_xr_mv"),
            ("postprocess", "vs_quad_mv"),
            ("postprocess", "vs_quad_flipped_mv"),
            ("ramp", "vs_screen_mv"),
        ] {
            assert!(
                stage(module, entry).is_some(),
                "missing multiview stage {module} {entry}"
            );
        }
        assert_eq!(mv_count, 28);
    }
}
