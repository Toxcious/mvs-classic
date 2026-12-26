//! A local-space LayeredBoneBlend over two montage slots. BlendListByBool
//! supplies the first child's weight, and the mask replaces whole bones.

use super::montages::{instance_data, state_ref};
use super::update::shown_uid;
use super::{SkelWork, SlotPose, put_skel_work, take_skel_work};
use crate::Real;
use crate::fighter::FighterId;
use crate::world::World;
use mvs_anim::skel_pose::{
    Skel, SkelClip, SkelPose, add_weighted_pose, normalize_rotations, replace, sample_clip, weight_pose, write_shapes,
};
use mvs_data::fighter::{Montage, Segment, Slot};

const ZERO_W: Real = 1e-5;
const FULL_W: Real = 0.99999;

#[derive(Debug)]
pub(crate) enum Missing {
    Skeleton,
    Mask,
    Clip { name: String, montage: String },
}

/// Each slot uses the first non-additive track with segments.
fn tracks<'a>(m: &'a Montage, slots: [&str; 2]) -> [Option<&'a Slot>; 2] {
    let of = |n: &str| m.slots.iter().find(|x| x.slot == n && !x.segments.is_empty() && x.additive != Some(true));
    [of(slots[0]), of(slots[1])]
}

fn plays_clip(m: &Montage, anim: &str) -> bool {
    m.slots.iter().any(|x| x.segments.iter().any(|g| g.anim == anim))
}

/// The shown montage and its skeleton.
struct Ctx<'a> {
    w: &'a World,
    f: FighterId,
    uid: u32,
    m: &'a Montage,
    sk: &'a Skel,
}

impl Ctx<'_> {
    fn clip(&self, name: &str) -> Result<&SkelClip, Missing> {
        self.sk
            .clip_index
            .get(name)
            .map(|&i| &self.sk.clips[i])
            .ok_or_else(|| Missing::Clip { name: name.to_owned(), montage: self.m.name.clone() })
    }

    /// Sample the slot at the montage's position, falling back to the base pose between segments.
    fn slot_pose(&self, slot: Option<&Slot>, p: &SkelPose, out: &mut SkelPose) -> Result<(), Missing> {
        let st = state_ref(self.w, self.f, self.uid);
        let seg = slot.and_then(|s| st.and_then(|st| st.seg_at(&s.segments).map(|i| (st, &s.segments[i]))));
        let Some((st, seg)) = seg else {
            out.copy(p);
            return Ok(());
        };
        let c = self.clip(&seg.anim)?;
        sample_clip(self.sk, c, st.seg_time(seg), out);
        Ok(())
    }
}

/// An absent segment or the same clip and time as the base pose.
fn same_as_base(w: &World, f: FighterId, uid: u32, slot: Option<&Slot>) -> bool {
    let Some(st) = state_ref(w, f, uid) else { return true };
    let seg: Option<&Segment> = slot.and_then(|s| st.seg_at(&s.segments).map(|i| &s.segments[i]));
    let fa = &w.fighter(f).anim;
    seg.is_none_or(|seg| w.names.str(fa.anim) == seg.anim && st.seg_time(seg) == f64::from(fa.anim_time))
}

/// Replace the masked bones in the sampled row. Leave it untouched if the
/// layer is absent, the pose is unchanged or a required track is missing.
pub(crate) fn pose(
    w: &World,
    f: FighterId,
    s: &mut [f32],
    slots: [&str; 2],
    mask: &str,
    left_weight: Real,
    mix: &[SlotPose],
) -> Result<bool, Missing> {
    let Some(uid) = shown_uid(w, f) else { return Ok(false) };
    let Some(m) = instance_data(&w.data, w, f, uid) else { return Ok(false) };
    let [tl, tr] = tracks(m, slots);
    if tl.is_none() && tr.is_none() {
        return Ok(false);
    }
    // On the tick the montage starts, keep the current clip until the slot walk reaches it.
    if !plays_clip(m, w.names.str(w.fighter(f).anim.anim)) {
        return Ok(false);
    }
    // An unmixed base clip already at the time of each weighted slot needs no resampling.
    let wl = left_weight;
    if mix.is_empty() && (wl <= ZERO_W || same_as_base(w, f, uid, tl)) && (wl >= FULL_W || same_as_base(w, f, uid, tr))
    {
        return Ok(false);
    }
    let sk = w.fixed.skels.get(&w.fighter(f).ch).ok_or(Missing::Skeleton)?;
    let mask = sk.masks.get(mask).ok_or(Missing::Mask)?;
    let cx = Ctx { w, f, uid, m, sk };
    let mut wk = take_skel_work(w, sk.n);
    let SkelWork { sc, p: [p, sp, l, r, o], .. } = &mut wk;
    let result = compose(&cx, mix, wl, [tl, tr], mask, [p, sp, l, r, o]);
    if result.is_ok() {
        write_shapes(sk, sc, p, s);
    }
    put_skel_work(w, wk);
    result.map(|()| true)
}

/// Mix both slots by child 0's weight, then replace the masked bones of the base pose.
fn compose(
    cx: &Ctx,
    mix: &[SlotPose],
    wl: Real,
    [tl, tr]: [Option<&Slot>; 2],
    mask: &[f32],
    [p, sp, l, r, o]: [&mut SkelPose; 5],
) -> Result<(), Missing> {
    let (w, sk) = (cx.w, cx.sk);
    let fa = &w.fighter(cx.f).anim;
    // the base pose as the slot walk mixed it
    let base = cx.clip(w.names.str(fa.anim))?;
    sample_clip(sk, base, fa.anim_time, p);
    for x in mix {
        let c = cx.clip(w.names.str(x.anim))?;
        sample_clip(sk, c, x.time, sp);
        weight_pose(p, 1.0 - x.w, o);
        add_weighted_pose(sp, x.w, o);
        normalize_rotations(o);
        p.copy(o);
    }
    // the list's two slots mixed by child 0's weight
    if wl >= FULL_W {
        cx.slot_pose(tl, p, l)?;
    } else if wl <= ZERO_W {
        cx.slot_pose(tr, p, l)?;
    } else {
        cx.slot_pose(tl, p, l)?;
        cx.slot_pose(tr, p, r)?;
        weight_pose(r, 1.0 - wl, o);
        add_weighted_pose(l, wl, o);
        normalize_rotations(o);
        l.copy(o);
    }
    replace(p, l, mask);
    Ok(())
}
