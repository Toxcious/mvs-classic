//! Ribbons.

#[allow(clippy::wildcard_imports)]
use super::*;

impl EmitterInstance {
    // ---------- ribbons ----------

    /// FParticleRibbonEmitterInstance::Tick (142c80fb0): time setup, UpdateSourceData, KillParticles, the ribbon
    /// Spawn, ResetParticleParameters, the module updates, UpdateBoundingBox (142c82160: the integration, then
    /// OldLocation = Location), Tick_RecalculateTangents; RunningTime += DeltaTime, LastTickTime = TimeSeconds. No
    /// CheckEmitterFinished.
    pub(super) fn tick_ribbon(&mut self, dt: f64, sys: &mut SysState, others: Others, rng: &mut dyn RandomSource) {
        let t = self.t.clone();
        let first = self.secs <= 0.0;
        let delay = self.time_setup(dt, rng);
        self.update_source(sys, first, others, rng);
        self.kill_ribbon(sys);
        let active = sys.active
            && self.time >= 0.0
            && (t.loops == 0.0 || self.loop_count < t.loops || self.secs < t.loops * self.duration || first);
        if active {
            self.spawn_ribbon(dt, sys, others, rng);
        }
        self.reset_params(dt);
        self.update_all(dt, sys, rng);
        for &s in &self.particles {
            let p = &mut self.slots[s];
            if !p.just_spawned || t.legacy_spawn {
                p.loc[0] += dt * p.vel[0];
                p.loc[1] += dt * p.vel[1];
                p.loc[2] += dt * p.vel[2];
                p.rot += dt * p.rot_rate;
            }
            p.old = p.loc;
            p.just_spawned = false;
        }
        if !sys.fixed_box {
            self.update_box(sys);
        }
        if t.ribbon.as_ref().is_some_and(|r| r.every_frame) {
            self.recalc_tangents();
        }
        self.time += delay;
        self.running += dt;
        self.last_tick = sys.world_time;
    }

    /// UpdateSourceData (142c82bd0), per trail. The source (GetSourcePosition 142c7b580) is the component location
    /// without a particle TrailSource (particle_source with one), world in both spaces; Up =
    /// ComponentToWorld.TransformVector(0, 0, 1) on every path. With a particle source and no particle held after the
    /// call: Last = Current = the source and SourceTime = 0, so nothing spawns (the tangents there are the PSC's
    /// PartSysVelocity, not kept: no spawn reads them, as a hold that starts zeroes LastTangent and CurrentTangent is
    /// made each tick). Else, on the first tick or when a hold has just started: Last = the source with a zero tangent
    /// and SourceTime = RunningTime; then Current = the source, CurrentTangent = (Current - Last) / (RunningTime -
    /// SourceTime), or (1, 0, 0) when no time passed (a source particle's own Location - OldLocation is not used).
    pub(super) fn update_source(&mut self, sys: &SysState, first: bool, others: Others, rng: &mut dyn RandomSource) {
        let up = sys.transform_vector(UNIT_Z);
        let ts = self.t.trail_source.is_some();
        for ti in 0..self.trails.len() {
            let before = self.trails[ti].held.is_some();
            let pos = if ts { self.particle_source(sys, ti, others, rng) } else { sys.loc };
            let s = &mut self.trails[ti];
            if ts && s.held.is_none() {
                s.last = pos;
                s.cur = pos;
                s.last_tan = ZERO3;
                s.cur_tan = ZERO3;
                s.last_up = up;
                s.cur_up = up;
                s.time = 0.0;
                continue;
            }
            if first || (ts && !before) {
                s.last = pos;
                s.last_tan = ZERO3;
                s.last_up = up;
                s.time = self.running;
            }
            s.cur = pos;
            let e = self.running - s.time;
            if e == 0.0 {
                s.cur_tan = UNIT_X;
            } else {
                for c in 0..3 {
                    s.cur_tan[c] = (s.cur[c] - s.last[c]) * (1.0 / e);
                }
            }
            s.cur_up = up;
        }
    }

    /// GetSourcePosition (142c7b580) for TrailSource PET2SRCM_Particle. The source emitter is the first instance
    /// whose EmitterName is SourceName (ResolveSource 142c7b200; the ribbon itself is not left out). With none, or no
    /// live particle in it, the no-source answer (the component location) and the held particle and SourceTimes stay
    /// as they are. Else a held particle is kept while its RelativeTime is at most 1, and without one a new one is
    /// picked: random (trunc(fraction x ActiveParticles), the other trails not checked) or sequential (LastSelected +
    /// 1, back to 0 at ActiveParticles, then on past each particle another trail holds; -1 once past the last). None:
    /// the component location and SourceTimes 0. Held: its Location + the source emitter's SimulationToWorld origin
    /// (the component location for a local emitter, zero for a world one), SourceTimes = its RelativeTime. No
    /// SourceOffset on this path.
    pub(super) fn particle_source(
        &mut self,
        sys: &SysState,
        ti: usize,
        others: Others,
        rng: &mut dyn RandomSource,
    ) -> V3 {
        let t = self.t.clone();
        let ts = t.trail_source.as_ref().expect("a particle trail source");
        let mut trails = std::mem::take(&mut self.trails);
        let mut sel = self.trail_selected;
        let pos = match self.source(others, &ts.name) {
            Source::None => sys.loc,
            Source::This => held_source(self, ts, &mut trails, &mut sel, ti, sys, rng),
            Source::Other(e) => held_source(e, ts, &mut trails, &mut sel, ti, sys, rng),
        };
        self.trails = trails;
        self.trail_selected = sel;
        pos
    }

    /// The ribbon Spawn (142c7e2b0): Spawn_Source first (false skips the rest), then rate particles on trail 0.
    pub(super) fn spawn_ribbon(&mut self, dt: f64, sys: &mut SysState, others: Others, rng: &mut dyn RandomSource) {
        if !self.spawn_source(dt, sys, others, rng) {
            return;
        }
        let t = self.t.clone();
        let rb = t.ribbon.as_ref().unwrap();
        let rate = sample1(&t.rate, self.time, &sys.params, rng);
        let frac = self.leftover;
        let nl = rate * dt + frac;
        let number = nl.floor();
        self.leftover = nl - number;
        let number = self.batch_count(sys, number);
        let over = self.particles.len() as f64 - rb.max + number;
        if rb.max > 0.0 && over > 0.0 {
            self.kill_trail(0, over, sys);
        }
        if !(rate > 0.0 && number > 0.0) {
            return;
        }
        let mut start = self.trail_start(0);
        let inc = 1.0 / rate;
        let up = if rb.source_up { sys.transform_vector(UNIT_Z) } else { UNIT_Z };
        let mut i = 0.0;
        while i < number {
            let spawn_time = inc * frac + dt - inc - i * inc;
            let alpha = min(max((i + 1.0) / number, 0.0), 1.0);
            let mut p = self.make_particle(sys, others, rng, spawn_time, None, 1.0 - (i + 1.0) / number, None);
            self.trail_life_size(0, &mut p, start.is_none(), spawn_time, sys, rng);
            let tan = [-dt * p.vel[0], -dt * p.vel[1], -dt * p.vel[2]];
            p.rb = Some(new_payload(0, self.running + alpha * dt, i * inc, 1.0, tan, up, false, false));
            let ps = self.add_to_trail(0, p, start);
            let (spawn_time_r, loc) = (self.slots[ps].rb().spawn_time, self.slots[ps].loc);
            if self.slots[ps].rb().tangent.iter().all(|x| x.abs() <= 1e-4) {
                let n = self.skip_interp(self.slots[ps].rb().next);
                if let Some(n) = n {
                    let k = 1.0 / (spawn_time_r - self.slots[n].rb().spawn_time);
                    let nl = self.slots[n].loc;
                    let r = self.slots[ps].rb_mut();
                    for c in 0..3 {
                        r.tangent[c] = (loc[c] - nl[c]) * k;
                    }
                }
            }
            if rb.prev_tangent {
                let pv = self.skip_interp(self.slots[ps].rb().next);
                if let Some(pv) = pv {
                    let pp = self.skip_interp(self.slots[pv].rb().next);
                    let b = pp.unwrap_or(pv);
                    let dt2 = spawn_time_r - self.slots[b].rb().spawn_time;
                    let bl = self.slots[b].loc;
                    let r = self.slots[pv].rb_mut();
                    for c in 0..3 {
                        r.tangent[c] = (loc[c] - bl[c]) / dt2;
                    }
                }
            }
            self.trails[0].time = spawn_time_r;
            start = Some(ps);
            i += 1.0;
        }
    }

    /// The first particle from `from` on (older ones) not spawned by interpolation.
    pub(super) fn skip_interp(&self, mut from: Option<usize>) -> Option<usize> {
        while let Some(n) = from {
            if !self.slots[n].rb().interp {
                break;
            }
            from = self.slots[n].rb().next;
        }
        from
    }

    /// Spawn_Source (142c7f5f0), per trail: Count from GetSpawnPerUnitAmount with a SpawnPerUnit module (else 0; its
    /// answer, true without one, is what Spawn_Source returns), less the overflow past MaxParticleInTrailCount; Count
    /// particles along the cubic Hermite from Last to Current with the tangents x Elapsed.
    pub(super) fn spawn_source(
        &mut self,
        dt: f64,
        sys: &mut SysState,
        others: Others,
        rng: &mut dyn RandomSource,
    ) -> bool {
        let t = self.t.clone();
        let rb = t.ribbon.as_ref().unwrap();
        let mut ret = true;
        for ti in 0..self.trails.len() {
            let mut count = 0.0;
            if t.spu.is_some() {
                let (c, r) = self.spawn_per_unit_amount(ti, dt, sys, rng);
                count = self.batch_count(sys, c);
                ret = r;
            }
            if rb.max > 0.0 {
                let over = self.particles.len() as f64 - rb.max + count;
                if over > 0.0 {
                    self.kill_trail(ti, over, sys);
                }
                if self.particles.len() as f64 + count > rb.max {
                    count = max(rb.max - self.particles.len() as f64, 0.0);
                }
            }
            let mut start = self.trail_start(ti);
            // Source loss (bDeadTrailsOnSourceLoss and LastSourceTimes > SourceTimes; both stay 0 without a particle
            // source): the START becomes a DEADTRAIL, Last = Current; nothing spawns.
            if rb.dead_on_loss && self.trails[ti].last_src_time > self.trails[ti].src_time {
                if let Some(st) = start {
                    self.slots[st].rb_mut().ty = R_DEAD;
                }
                let s = &mut self.trails[ti];
                s.last = s.cur;
                s.last_tan = s.cur_tan;
                s.last_up = s.cur_up;
                s.last_src_time = s.src_time;
                s.held = None;
                continue;
            }
            if count <= 0.0 {
                continue;
            }
            if self.secs < self.trails[ti].time {
                let s = &mut self.trails[ti];
                for c in 0..3 {
                    s.last_tan[c] = (s.cur[c] - s.last[c]) * (1.0 / self.running);
                }
            }
            if rb.prev_tangent
                && let Some(st) = start
            {
                self.prev_tangent_source(ti, st);
            }
            let s = self.trails[ti].clone();
            let e = self.running - s.time;
            let inc = 1.0 / count;
            let mut t0 = [0.0; 3];
            let mut t1 = [0.0; 3];
            for c in 0..3 {
                t0[c] = s.last_tan[c] * e;
                t1[c] = s.cur_tan[c] * e;
            }
            let (p0, p1) = (s.last, s.cur);
            let mut i = 0.0;
            while i < count {
                let a = min(max((i + 1.0) * inc, 0.0), 1.0);
                let a2 = a * a;
                let a3 = a2 * a;
                let h00 = 2.0 * a3 - 3.0 * a2 + 1.0;
                let h10 = a3 - 2.0 * a2 + a;
                let h01 = 3.0 * a2 - 2.0 * a3;
                let h11 = a3 - a2;
                let mut pos = [0.0; 3];
                let mut tan = [0.0; 3];
                for c in 0..3 {
                    pos[c] = p0[c] * h00 + t0[c] * h10 + p1[c] * h01 + t1[c] * h11;
                }
                for c in 0..3 {
                    tan[c] = ((6.0 * p0[c] + 3.0 * t0[c] + 3.0 * t1[c] - 6.0 * p1[c]) * a2
                        + (-6.0 * p0[c] - 4.0 * t0[c] - 2.0 * t1[c] + 6.0 * p1[c]) * a
                        + t0[c])
                        * inc;
                }
                let mut up = UNIT_Z;
                if rb.source_up {
                    for c in 0..3 {
                        up[c] = s.last_up[c] + (s.cur_up[c] - s.last_up[c]) * a;
                    }
                }
                let spawn_time = dt - i * inc * dt;
                let mut p = self.make_particle(sys, others, rng, spawn_time, Some(pos), 0.0, None);
                self.trail_life_size(ti, &mut p, start.is_none(), spawn_time, sys, rng);
                p.rb =
                    Some(new_payload(ti, self.running - (1.0 - a) * e, a * e, count, tan, up, i != count - 1.0, true));
                start = Some(self.add_to_trail(ti, p, start));
                i += 1.0;
            }
            let s = &mut self.trails[ti];
            s.last = s.cur;
            s.last_tan = s.cur_tan;
            s.last_up = s.cur_up;
            s.time = self.running;
            s.last_src_time = s.src_time;
            // A particle source past its life (SourceTimes > 1): the new START becomes a DEADTRAIL and the hold ends.
            if t.trail_source.is_some() && self.trails[ti].src_time > 1.0 {
                if let Some(st) = start {
                    self.slots[st].rb_mut().ty = R_DEAD;
                }
                self.trails[ti].held = None;
            }
        }
        ret
    }

    /// Spawn_Source's previous tangent pass: Prev = the START or the first older particle not spawned by
    /// interpolation, PrevPrev the next such one; the particles Prev's spawn interpolated are laid again along the
    /// Hermite from PrevPrev to Prev with NewTangent, which becomes LastSourceTangent.
    pub(super) fn prev_tangent_source(&mut self, ti: usize, start: usize) {
        let Some(pv) = self.skip_interp(Some(start)) else { return };
        let Some(pp) = self.skip_interp(self.slots[pv].rb().next) else { return };
        let dt = self.running - self.slots[pp].rb().spawn_time;
        let cur = self.trails[ti].cur;
        let mut nt = [0.0; 3];
        if 1e-8 < dt {
            for c in 0..3 {
                nt[c] = (cur[c] - self.slots[pp].loc[c]) / dt;
            }
        }
        let n = self.slots[pv].rb().points;
        if n > 0.0 {
            let diff = self.slots[pv].rb().spawn_time - self.slots[pp].rb().spawn_time;
            let inc = 1.0 / n;
            let p0 = self.slots[pp].loc;
            let t0 = self.slots[pp].rb().tangent;
            let t1 = [nt[0] * diff, nt[1] * diff, nt[2] * diff];
            let mut o = self.slots[pp].rb().prev;
            let mut i = 1.0;
            while i <= n {
                let Some(os) = o else { break };
                let a = i * inc;
                let a2 = a * a;
                let a3 = a2 * a;
                let h00 = 2.0 * a3 - 3.0 * a2 + 1.0;
                let h10 = a3 - 2.0 * a2 + a;
                let h01 = 3.0 * a2 - 2.0 * a3;
                let h11 = a3 - a2;
                // (axis by axis: an axis reads only that axis of Prev, which o may be)
                for c in 0..3 {
                    let p1 = self.slots[pv].loc[c];
                    let pos = p0[c] * h00 + t0[c] * h10 + p1 * h01 + t1[c] * h11;
                    let tan = ((6.0 * p0[c] + 3.0 * t0[c] + 3.0 * t1[c] - 6.0 * p1) * a2
                        + (-6.0 * p0[c] - 4.0 * t0[c] - 2.0 * t1[c] + 6.0 * p1) * a
                        + t0[c])
                        * inc;
                    let q = &mut self.slots[os];
                    q.old[c] = q.loc[c];
                    q.loc[c] = pos;
                    q.rb_mut().tangent[c] = tan;
                }
                o = self.slots[os].rb().prev;
                i += 1.0;
            }
        }
        self.trails[ti].last_tan = nt;
    }

    /// GetSpawnPerUnitAmount (142c73e30): (Count, the answer).
    pub(super) fn spawn_per_unit_amount(
        &mut self,
        ti: usize,
        dt: f64,
        sys: &SysState,
        rng: &mut dyn RandomSource,
    ) -> (f64, bool) {
        let t = self.t.clone();
        let m = t.spu.as_ref().unwrap();
        let v = sample1(&m.value, dt, &sys.params, rng) / m.unit;
        let mut count = 0.0;
        let mut moving = false;
        if v >= 0.0 {
            let s = &mut self.trails[ti];
            let mut dist = hypot3(s.cur[0] - s.last[0], s.cur[1] - s.last[1], s.cur[2] - s.last[2]);
            if (m.max_frame > 0.0 && dist > m.max_frame) || dist > 1048576.0 {
                dist = 0.0;
                self.travelled = 0.0;
                s.last = s.cur;
            }
            if dist > 0.0 {
                let total = dist + s.rem;
                moving = m.tol * m.unit < dist;
                let f = total * v;
                count = if t.ribbon.as_ref().unwrap().initial && self.particles.is_empty() && f < 1.0 {
                    1.0
                } else {
                    f.floor()
                };
                s.rem = max(total - count * m.unit, 0.0);
            }
        }
        (count, if m.ignore_rate { !moving } else { m.process_rate })
    }

    /// GetParticleLifetimeAndSize (142c734f0): a trail's first particle sets the trail's OneOverMaxLifetime and Size;
    /// every particle takes both, then Size.Y = Size.X, BaseSize = Size and RelativeTime = SpawnTime x
    /// OneOverMaxLifetime.
    pub(super) fn trail_life_size(
        &mut self,
        ti: usize,
        p: &mut Particle,
        first: bool,
        spawn_time: f64,
        sys: &SysState,
        rng: &mut dyn RandomSource,
    ) {
        if first {
            let mut oo = 1.0;
            let life = match &self.t.lifetime {
                Some(l) => sample1(l, self.time, &sys.params, rng),
                None => 0.0,
            };
            if life > 0.0 && 1.0 / life != 0.0 {
                oo = if life < 0.001 { 999.99994 } else { fround(1.0 / fround(life)) };
            }
            self.trails[ti].ooml = oo;
            self.trails[ti].size = p.size[0];
        }
        let s = &self.trails[ti];
        p.one_over_life = s.ooml;
        p.size[0] = s.size;
        p.size[1] = s.size;
        p.base_size = p.size;
        p.rel_time = fround(fround(spawn_time) * p.one_over_life);
    }

    /// A new particle becomes its trail's START: the old START turns END when alone, else MIDDLE, with the new one
    /// as prev; TiledU from SourceDistanceTraveled with a TilingDistance. Returns the new particle's slot.
    pub(super) fn add_to_trail(&mut self, ti: usize, p: Particle, start: Option<usize>) -> usize {
        let tiling = self.t.ribbon.as_ref().unwrap().tiling;
        let ps = self.alloc(p);
        match start {
            None => self.trails[ti].dist = 0.0,
            Some(st) => {
                let o = self.slots[st].rb_mut();
                o.ty = if o.next.is_some() { R_MIDDLE } else { R_END };
                o.prev = Some(ps);
                self.slots[ps].rb_mut().next = Some(st);
                if tiling.abs() > 1e-8 {
                    let (a, b) = (self.slots[ps].loc, self.slots[st].loc);
                    self.trails[ti].dist += hypot3(a[0] - b[0], a[1] - b[1], a[2] - b[2]);
                    self.slots[ps].rb_mut().tiled_u = self.trails[ti].dist / tiling;
                }
            }
        }
        self.particles.push(ps);
        ps
    }

    /// The trail's START: the first in index order.
    pub(super) fn trail_start(&self, ti: usize) -> Option<usize> {
        self.particles.iter().copied().find(|&s| {
            let r = self.slots[s].rb();
            r.ty == R_START && r.trail == ti
        })
    }

    /// Kills N of a trail's oldest (142c76a70): from its END towards its START, RelativeTime = 1.1, then
    /// KillParticles.
    pub(super) fn kill_trail(&mut self, ti: usize, n: f64, sys: &SysState) {
        let Some(mut p) = self.particles.iter().copied().find(|&s| {
            let r = self.slots[s].rb();
            r.ty == R_END && r.trail == ti
        }) else {
            return;
        };
        let mut i = 0.0;
        while i < n {
            self.slots[p].rel_time = 1.1;
            i += 1.0;
            let Some(pr) = self.slots[p].rb().prev else { continue };
            p = pr;
            let r = self.slots[pr].rb_mut();
            if r.ty == R_START {
                break;
            }
            if r.ty == R_DEAD {
                r.triangles = 0.0;
                r.interp_count = 1.0;
            }
        }
        if n > 0.0 {
            self.kill_ribbon(sys);
        }
    }

    /// The ribbon KillParticles' new END of a chain: a DEADTRAIL stays one with TriangleCount 0 and
    /// RenderingInterpCount 1, a START stays, anything else becomes the END.
    pub(super) fn end_at(&mut self, q: usize) {
        let r = self.slots[q].rb_mut();
        if r.ty == R_DEAD {
            r.triangles = 0.0;
            r.interp_count = 1.0;
        } else if r.ty != R_START {
            r.ty = R_END;
        }
        r.next = None;
    }

    /// The ribbon KillParticles (142c76bb0): a particle past RelativeTime 1, or one whose lifetime is shorter than
    /// the World TimeSeconds since the last Tick, leaves its chain; a dying MIDDLE force-kills every older one.
    pub(super) fn kill_ribbon(&mut self, sys: &SysState) {
        let now = sys.world_time;
        let mut forced = false;
        let mut i = self.particles.len();
        while i > 0 {
            i -= 1;
            let s = self.particles[i];
            let p = &self.slots[s];
            if !(p.rel_time > 1.0 || (now != 0.0 && 1.0 / p.one_over_life < now - self.last_tick)) {
                continue;
            }
            let (ty, prev, next) = (p.rb().ty, p.rb().prev, p.rb().next);
            if ty == R_START || ty == R_DEAD {
                if let Some(n) = next {
                    self.slots[n].rb_mut().ty = ty;
                }
            } else if ty == R_END {
                if let Some(pr) = prev {
                    self.end_at(pr);
                }
            } else if ty == R_MIDDLE {
                if let Some(pr) = prev {
                    self.end_at(pr);
                }
                let mut q = next;
                while let Some(qs) = q {
                    self.slots[qs].rb_mut().ty = R_FORCE;
                    forced = true;
                    q = self.slots[qs].rb().next;
                }
            }
            if ty != R_FORCE {
                if let Some(n) = next {
                    self.slots[n].rb_mut().prev = None;
                }
                if let Some(pr) = prev {
                    self.slots[pr].rb_mut().next = None;
                }
            }
            let r = self.slots[s].rb_mut();
            r.prev = None;
            r.next = None;
            self.remove_at(i);
        }
        if !forced {
            return;
        }
        let mut i = self.particles.len();
        while i > 0 {
            i -= 1;
            let s = self.particles[i];
            let r = self.slots[s].rb_mut();
            if r.ty != R_FORCE {
                continue;
            }
            r.prev = None;
            r.next = None;
            self.remove_at(i);
        }
    }

    /// Tick_RecalculateTangents (142c81430): along each trail's live chain from its START, 142c81660 sets Tangent =
    /// (A - B) / |A.SpawnTime - B.SpawnTime| x D / SpawnedTessellationPoints (a zero gap counting as 0.0032).
    pub(super) fn recalc_tangents(&mut self) {
        for ti in 0..self.trails.len() {
            let Some(st) = self.trail_start(ti) else { continue };
            let Some(mut cur) = self.slots[st].rb().next else { continue };
            let mut prev = st;
            let d = self.slots[st].rb().spawn_time - self.slots[cur].rb().spawn_time;
            self.recalc_tangent(st, cur, d, st);
            while let Some(next) = self.slots[cur].rb().next {
                let d = self.slots[cur].rb().spawn_time - self.slots[next].rb().spawn_time;
                self.recalc_tangent(prev, next, d, cur);
                prev = cur;
                cur = next;
            }
            let d = self.slots[prev].rb().spawn_time - self.slots[cur].rb().spawn_time;
            self.recalc_tangent(prev, cur, d, cur);
        }
    }

    pub(super) fn recalc_tangent(&mut self, a: usize, b: usize, d: f64, out: usize) {
        let gap = self.slots[a].rb().spawn_time - self.slots[b].rb().spawn_time;
        let k = 1.0 / if gap != 0.0 { gap.abs() } else { 0.0032 };
        let (al, bl) = (self.slots[a].loc, self.slots[b].loc);
        let r = self.slots[out].rb_mut();
        let n = r.points;
        for c in 0..3 {
            r.tangent[c] = (k * (al[c] - bl[c]) * d) / n;
        }
    }

    /// OnDeactivateSystem: the ribbon's (142c782d0) turns every START into a DEADTRAIL with bDeadTrailsOnDeactivate.
    pub fn on_deactivate(&mut self) {
        if !self.t.ribbon.as_ref().is_some_and(|r| r.dead_on_deactivate) {
            return;
        }
        for &s in &self.particles {
            let r = self.slots[s].rb_mut();
            if r.ty == R_START {
                r.ty = R_DEAD;
            }
        }
    }

    /// UpdateBoundingBox with bUpdateBox: the box of this tick's particle locations in world space. Sprite
    /// (142c2ad30): each location padded by the larger of |Size x Scale3D| per axis (or the orbit payload's |Offset|)
    /// plus the larger of |Size.X x PivotX| and |Size.Y x PivotY|. Mesh (142c2b4c0): the mesh's extent x Size x
    /// Scale3D. Ribbon (142c82160): from the component location (world) or the origin (local), each location +- Size
    /// x Scale3D, then a local box through ComponentToWorld.
    pub(super) fn update_box(&mut self, sys: &SysState) {
        let t = &self.t;
        let sc = sys.scale;
        if t.kind == Kind::Ribbon {
            let base = if t.local { ZERO3 } else { sys.loc };
            let mut b = Box3 { min: base, max: base };
            for &s in &self.particles {
                let p = &self.slots[s];
                for c in 0..3 {
                    let k = p.size[c] * sc[c];
                    b.min[c] = min(min(b.min[c], p.loc[c] - k), p.loc[c] + k);
                    b.max[c] = max(max(b.max[c], p.loc[c] - k), p.loc[c] + k);
                }
            }
            self.bbox = Some(if t.local { sys.transform_box(&b) } else { b });
            return;
        }
        let h = 1048576.0;
        let mut b = Box3 { min: [h; 3], max: [-h; 3] };
        let mesh = t.kind == Kind::Mesh;
        for &s in &self.particles {
            let p = &self.slots[s];
            let pos = sys.to_world(t.local, p.loc);
            let mut pad = [0.0; 3];
            if mesh {
                for c in 0..3 {
                    pad[c] = t.mesh_extent[c] * p.size[c] * sc[c];
                }
            } else {
                let mut r = if t.orbit_scale.is_some() {
                    max(max(p.orbit[0].abs(), p.orbit[1].abs()), p.orbit[2].abs())
                } else {
                    max(max((p.size[0] * sc[0]).abs(), (p.size[1] * sc[1]).abs()), (p.size[2] * sc[2]).abs())
                };
                r += max(max((p.size[0] * t.pivot[0]).abs(), (p.size[1] * t.pivot[1]).abs()), 0.0);
                pad = [r; 3];
            }
            for c in 0..3 {
                b.min[c] = min(b.min[c], pos[c] - pad[c]);
                b.max[c] = max(b.max[c], pos[c] + pad[c]);
            }
        }
        self.bbox = Some(b);
    }

    /// UpdateOrbitData (142c2c5d0) with one Orbit module: ChainMode Scale zeroes the payload; Add / Link: Rotation
    /// += RotationRate x dt; with any |Rotation| above 1e-4 the Offset turns by FRotationMatrix(Rotation x 360).
    pub(super) fn update_orbit_data(&mut self, dt: f64) {
        let scale = self.t.orbit_scale == Some(true);
        for &s in &self.particles {
            let p = &mut self.slots[s];
            if scale {
                p.orb_rot = ZERO3;
                p.orbit = ZERO3;
                continue;
            }
            for c in 0..3 {
                p.orb_rot[c] += p.orb_rate[c] * dt;
            }
            let r = p.orb_rot;
            if r[0].abs() <= 1e-4 && r[1].abs() <= 1e-4 && r[2].abs() <= 1e-4 {
                continue;
            }
            let k = 2.0 * std::f64::consts::PI;
            let (cp, sp, cy, sy, cr, sr) =
                (cos(r[1] * k), sin(r[1] * k), cos(r[2] * k), sin(r[2] * k), cos(r[0] * k), sin(r[0] * k));
            let [x, y, z] = p.orbit;
            p.orbit[0] = x * (cp * cy) + y * (sr * sp * cy - cr * sy) + z * -(cr * sp * cy + sr * sy);
            p.orbit[1] = x * (cp * sy) + y * (sr * sp * sy + cr * cy) + z * (cy * sr - cr * sp * sy);
            p.orbit[2] = x * sp + y * (-sr * cp) + z * (cr * cp);
        }
    }
}
