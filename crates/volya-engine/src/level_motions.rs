// SPDX-FileCopyrightText: 2026 Maksym Motorny
// SPDX-License-Identifier: BSD-3-Clause

//! The motions the level's objects play (docs/behavior/motion-playback.md,
//! TC1): an object's model's motion sets read when it first plays one
//! (docs/formats/skeletal-motions.md 1), its playbacks advanced by the
//! tracks update each frame (section 4), and its bones' render matrices
//! (model-shading.md 2), which the drawing skins its meshes by.
//!
//! Every animated object's matrices are computed each frame
//! `time_global()` changes, as if each request insisted (motion-playback
//! 7.4).
// TODO(#1082): which requests for bone matrices the drawing makes (7.4:
// the 100 ms gate), and whether an object not drawn is updated (4.1), are
// not covered by the spec.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use crate::core::head_bone_turning::{turn, turning_angle};
use crate::core::motion_playback::{AnimatedModel, Clock, Motions, Notified};
use crate::core::physics::bone_callbacks::rigid_pose;
use crate::core::physics::shell::inverse_rigid;
use crate::core::vfs::Vfs;
use crate::core::weapons::ModelCycles;
use crate::data::GameData;
use crate::objects::{LoadedModel, Names};
use crate::render::world::{BoneMatrix, bone_matrix};
use volya_engine_formats::model::{Mat4, multiply};
use volya_engine_formats::skeletal_motions::{self, ModelMotions, Motion, MotionParams};

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn context(path: &str, e: io::Error) -> io::Error {
    io::Error::new(e.kind(), format!("{path}: {e}"))
}

/// The file of motion-file list item `item` (skeletal-motions 1.2):
/// `$level$` + item + `.omf`, else `$game_meshes$` + item + `.omf`; neither
/// is "Can't find motion file".
pub fn locate_motion_file(
    tree: &dyn Vfs,
    data: &GameData,
    dir: &str,
    item: &str,
) -> io::Result<String> {
    let name = format!("{item}.omf");
    let level = format!("{dir}\\{name}");
    if tree.exists(&level) {
        return Ok(level);
    }
    let meshes = data.aliases.path("$game_meshes$", &name)?;
    if !tree.exists(&meshes) {
        return Err(invalid(format!("Can't find motion file '{item}'.")));
    }
    Ok(meshes)
}

/// The motion sets of the model file at `path`, in the order of its motion
/// files (or its embedded set), each with its motions decoded with `bones`
/// tracks (skeletal-motions 1, 3, 4.1).
pub fn read_motion_sets(
    tree: &dyn Vfs,
    data: &GameData,
    dir: &str,
    path: &str,
    bones: usize,
) -> io::Result<Vec<(MotionParams, Vec<Motion>)>> {
    let mut file = tree.open(path).map_err(|e| context(path, e))?;
    let read = |file: &mut dyn ReadSeek, what: &str, params: MotionParams| {
        let count = params.definitions.len();
        let motions = skeletal_motions::read_motions(&mut &mut *file, count, bones, what)
            .map_err(|e| context(what, e))?;
        Ok((params, motions))
    };
    match skeletal_motions::read_model_motions(&mut file, path).map_err(|e| context(path, e))? {
        ModelMotions::Files(items) => items
            .iter()
            .map(|item| {
                let p = locate_motion_file(tree, data, dir, item)?;
                let mut f = tree.open(&p).map_err(|e| context(&p, e))?;
                let set =
                    skeletal_motions::read_motion_file(&mut f, &p).map_err(|e| context(&p, e))?;
                read(&mut f, &p, set.params)
            })
            .collect(),
        ModelMotions::Embedded(set) => Ok(vec![read(&mut file, path, set.params)?]),
        ModelMotions::None => Ok(Vec::new()),
    }
}

/// The cycles of the model file at `path` (its definitions, stored speeds
/// and key counts, without decoding the motions' keys), by motion set in
/// the order of its motion files (skeletal-motions 1): a weapon's
/// first-person model's (weapon-states.md 3.1).
pub fn model_cycles(
    tree: &dyn Vfs,
    data: &GameData,
    dir: &str,
    path: &str,
) -> io::Result<ModelCycles> {
    let mut file = tree.open(path).map_err(|e| context(path, e))?;
    let sets = match skeletal_motions::read_model_motions(&mut file, path)
        .map_err(|e| context(path, e))?
    {
        ModelMotions::Files(items) => items
            .iter()
            .map(|item| {
                let p = locate_motion_file(tree, data, dir, item)?;
                let mut f = tree.open(&p).map_err(|e| context(&p, e))?;
                skeletal_motions::read_motion_file(&mut f, &p).map_err(|e| context(&p, e))
            })
            .collect::<io::Result<Vec<_>>>()?,
        ModelMotions::Embedded(set) => vec![set],
        ModelMotions::None => Vec::new(),
    };
    Ok(ModelCycles::of_sets(&sets))
}

/// `Read + Seek` as one object.
trait ReadSeek: io::Read + io::Seek {}
impl<T: io::Read + io::Seek> ReadSeek for T {}

/// The motions of `model` (its names `names`), read as
/// [`read_motion_sets`] reads them, with its bones.
pub fn model_motions(
    tree: &dyn Vfs,
    data: &GameData,
    dir: &str,
    model: &LoadedModel,
    names: &Names,
) -> io::Result<Motions> {
    let path = names.get(model.path);
    let n = model.bone_count();
    let sets = read_motion_sets(tree, data, dir, path, n)?;
    let bone_names: Vec<&str> = (0..n).map(|i| names.get(model.bone_name(i))).collect();
    let parents: Vec<Option<usize>> = (0..n).map(|i| model.bone_parent(i)).collect();
    let binds: Vec<Mat4> = (0..n).map(|i| model.bind(i)).collect();
    Ok(Motions::new(&bone_names, &parents, &binds, sets))
}

/// The objects' render matrices of a frame: every animated instance's,
/// one after another, and where each instance's start (`None`: at rest).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BonePoses {
    pub matrices: Vec<BoneMatrix>,
    pub first: Vec<Option<u32>>,
}

/// A trader's head callback (head-bone-turning.md 2): its model's head
/// bone and the trader's transform *X*.
#[derive(Clone, Copy, Debug)]
pub struct HeadCallback {
    pub bone: usize,
    pub transform: Mat4,
}

/// The bone callbacks of an instance's shell (physics-shells.md 8.1): the
/// poses of the bones with one, by bone, and for a model without motions
/// its bones' bind poses *B* and parents, from which the others are
/// computed, and the *B*⁻¹ of its render matrices.
#[derive(Clone, Debug, Default)]
struct ShellCallbacks {
    poses: Vec<(usize, Mat4)>,
    binds: Arc<[Mat4]>,
    parents: Arc<[Option<usize>]>,
    inverse_binds: Vec<Mat4>,
    cached_matrices: Vec<BoneMatrix>,
    dirty: bool,
}

/// The playbacks of the level's object instances.
#[derive(Debug, Default)]
pub struct LevelMotions {
    /// By instance: its playbacks, once it has played a motion.
    animated: Vec<Option<AnimatedModel>>,
    /// By instance: the head callback attached to its head bone.
    head_callbacks: HashMap<usize, HeadCallback>,
    /// By instance: its shell's bone callbacks, and whether their poses
    /// changed since the matrices were last computed.
    shell_callbacks: HashMap<usize, ShellCallbacks>,
    shell_order: Vec<usize>,
    shells_changed: bool,
    /// The level's controlled object's position (head-bone-turning.md
    /// 3.1), set before each update.
    pub controlled: Option<[f32; 3]>,
    /// The motions of each model (by its index) read so far.
    loaded: HashMap<usize, Arc<Motions>>,
    pose: Vec<Mat4>,
    /// By instance: its bones' model-space matrices of the latest frame
    /// (empty while at rest), for the crosshair's pick.
    bone_poses: Vec<Vec<Mat4>>,
    render: Vec<Mat4>,
    /// The latest frame's matrices, shared with its scene.
    poses: Arc<BonePoses>,
    /// The latest frame's notifications, by instance (5.2).
    notified: Vec<(usize, Notified)>,
    /// The instances whose tracks are not updated (a first-person model
    /// no active item has, hud-first-person-model.md 3).
    still: std::collections::HashSet<usize>,
}

impl LevelMotions {
    pub fn new(instances: usize) -> Self {
        Self {
            animated: (0..instances).map(|_| None).collect(),
            poses: Arc::new(BonePoses {
                matrices: Vec::new(),
                first: vec![None; instances],
            }),
            ..Default::default()
        }
    }

    /// Instance `instance`'s playbacks, made with the motions of model
    /// `model` (read by `read` the first time a model plays).
    pub fn animate(
        &mut self,
        instance: usize,
        model: usize,
        read: impl FnOnce() -> io::Result<Motions>,
    ) -> io::Result<&mut AnimatedModel> {
        if self.animated[instance].is_none() {
            let motions = match self.loaded.get(&model) {
                Some(m) => m.clone(),
                None => {
                    let m = Arc::new(read()?);
                    self.loaded.insert(model, m.clone());
                    m
                }
            };
            self.animated[instance] = Some(AnimatedModel::new(motions));
        }
        Ok(self.animated[instance].as_mut().expect("just made"))
    }

    /// Instance `instance`'s playbacks, made with `motions`, model
    /// `model`'s, the first time a model plays.
    pub fn animate_shared(
        &mut self,
        instance: usize,
        model: usize,
        motions: &Arc<Motions>,
    ) -> &mut AnimatedModel {
        let motions = self.loaded.entry(model).or_insert_with(|| motions.clone());
        self.animated[instance].get_or_insert_with(|| AnimatedModel::new(motions.clone()))
    }

    /// Instance `instance`'s object was destroyed: its playbacks and its
    /// shell's bone callbacks go with it, so a counterpart made again starts
    /// afresh.
    pub fn destroyed(&mut self, instance: usize) {
        if let Some(a) = self.animated.get_mut(instance) {
            *a = None;
        }
        if let Some(p) = self.bone_poses.get_mut(instance) {
            p.clear();
        }
        if self.shell_callbacks.remove(&instance).is_some() {
            self.shell_order.retain(|&i| i != instance);
        }
        self.shells_changed = true;
    }

    /// Attaches the head callback to instance `instance`'s head bone
    /// (head-bone-turning.md 2), replacing any it had.
    pub fn attach_head_callback(&mut self, instance: usize, callback: HeadCallback) {
        self.head_callbacks.insert(instance, callback);
    }

    /// Attaches its shell's bone callbacks to instance `instance`'s bones
    /// (physics-shells.md 8.1), its model's bind poses `binds` and parents
    /// `parents` computing the bones without one while it plays no motion.
    pub fn attach_shell_callbacks(
        &mut self,
        instance: usize,
        binds: Arc<[Mat4]>,
        parents: Arc<[Option<usize>]>,
    ) {
        self.shell_callbacks.insert(
            instance,
            ShellCallbacks {
                poses: Vec::new(),
                inverse_binds: binds.iter().map(inverse_rigid).collect(),
                binds,
                parents,
                cached_matrices: Vec::new(),
                dirty: true,
            },
        );
        if let Err(pos) = self.shell_order.binary_search(&instance) {
            self.shell_order.insert(pos, instance);
        }
        self.shells_changed = true;
    }

    /// The poses of instance `instance`'s bones with a shell callback, by
    /// bone (physics-shells.md 8.1: the later calls), if it has them.
    pub fn set_shell_poses(&mut self, instance: usize, poses: &[(usize, Mat4)]) {
        if let Some(c) = self.shell_callbacks.get_mut(&instance)
            && c.poses != poses
        {
            c.poses.clear();
            c.poses.extend_from_slice(poses);
            c.dirty = true;
            self.shells_changed = true;
        }
    }

    /// Instance `instance`'s head callback, if one is attached.
    pub fn head_callback(&self, instance: usize) -> Option<&HeadCallback> {
        self.head_callbacks.get(&instance)
    }

    /// Instance `instance`'s playbacks, if it has played a motion.
    pub fn model(&self, instance: usize) -> Option<&AnimatedModel> {
        self.animated.get(instance)?.as_ref()
    }

    /// The frame's tracks updates (4.1) and the animated instances'
    /// render matrices.
    pub fn update(&mut self, clock: Clock) {
        let animated = self.animated.iter().any(Option::is_some);
        if !animated && !std::mem::take(&mut self.shells_changed) {
            return;
        }
        self.shells_changed = false;
        let len = self.animated.len();
        if Arc::get_mut(&mut self.poses).is_none() {
            self.poses = Arc::new(BonePoses {
                matrices: Vec::with_capacity(self.poses.matrices.len()),
                first: vec![None; len],
            });
        }
        let poses = Arc::get_mut(&mut self.poses).expect("unique BonePoses");
        poses.matrices.clear();
        poses.first.clear();
        poses.first.resize(len, None);
        self.notified.clear();
        for (i, a) in self.animated.iter_mut().enumerate() {
            let Some(a) = a else { continue };
            if !self.still.contains(&i) {
                a.update_tracks(clock);
            }
            (self.notified).extend(a.drain_notifications().map(|n| (i, n)));
            // head-bone-turning.md 4, 5: the head bone turned by A each
            // time its matrix is computed, under script control too. The
            // level's player is its controlled object from its spawn on
            // (3.1), so `controlled` is always set on a level.
            let head = (self.head_callbacks.get(&i))
                .zip(self.controlled)
                .map(|(h, target)| (h.bone, turning_angle(target, &h.transform)));
            // physics-shells.md 7, 8.1: a bone with its shell's callback
            // follows its body, no longer the motions.
            let shell = self.shell_callbacks.get(&i).map(|c| &c.poses[..]);
            a.pose_following(&mut self.pose, |bone, t| {
                if let Some(&(_, p)) = shell.and_then(|s| s.iter().find(|(b, _)| *b == bone)) {
                    *t = p;
                }
                if let Some((head, angle)) = head
                    && bone == head
                {
                    turn(t, angle);
                }
            });
            a.render_matrices(&self.pose, &mut self.render);
            if self.bone_poses.len() <= i {
                self.bone_poses.resize_with(i + 1, Vec::new);
            }
            self.bone_poses[i].clone_from(&self.pose);
            poses.first[i] = Some(poses.matrices.len() as u32);
            poses.matrices.extend(self.render.iter().map(bone_matrix));
        }
        // physics-shells.md 8.1: the shells' bones of models playing no
        // motion, the others computed from their bind poses (believed, 7).
        for &i in &self.shell_order {
            if !self.animated.get(i).is_some_and(Option::is_none) {
                continue;
            }
            let Some(c) = self.shell_callbacks.get_mut(&i) else {
                continue;
            };
            if c.dirty {
                let poses_ref = &c.poses;
                let follow = |bone| poses_ref.iter().find(|(b, _)| *b == bone).map(|&(_, p)| p);
                rigid_pose(&c.binds, &c.parents, follow, &mut self.pose);
                c.cached_matrices.clear();
                c.cached_matrices.extend(
                    (c.inverse_binds.iter().zip(&self.pose))
                        .map(|(b, t)| bone_matrix(&multiply(b, t))),
                );
                c.dirty = false;
            }
            poses.first[i] = Some(poses.matrices.len() as u32);
            poses.matrices.extend_from_slice(&c.cached_matrices);
        }
    }

    /// Whether instance `instance`'s tracks are updated (hud-first-person-model.md
    /// 3: a first-person model's only while active); all are at first.
    pub fn set_advancing(&mut self, instance: usize, advancing: bool) {
        if advancing {
            self.still.remove(&instance);
        } else {
            self.still.insert(instance);
        }
    }

    /// Instance `instance`'s playbacks to start cycles on, if it has played
    /// a motion.
    pub fn model_mut(&mut self, instance: usize) -> Option<&mut AnimatedModel> {
        self.animated.get_mut(instance)?.as_mut()
    }

    /// The notifications of the latest frame's tracks updates, by
    /// instance, in their order (5.2); those not taken are dropped at the
    /// next frame.
    pub fn take_notifications(&mut self) -> &[(usize, Notified)] {
        &self.notified
    }

    /// Instance `instance`'s bones' model-space matrices of the latest
    /// frame, once it has played a motion.
    pub fn bone_poses(&self, instance: usize) -> Option<&[Mat4]> {
        let p = self.bone_poses.get(instance)?;
        (!p.is_empty()).then_some(p.as_slice())
    }

    /// The latest frame's render matrices.
    pub fn poses(&self) -> Arc<BonePoses> {
        self.poses.clone()
    }
}
