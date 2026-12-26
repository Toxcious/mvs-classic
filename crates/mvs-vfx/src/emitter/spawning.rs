//! Spawning.

#[allow(clippy::wildcard_imports)]
use super::*;

impl EmitterInstance {
    // ---------- spawning ----------

    // A package can deliberately rotate a very distant attachment in one
    // step. Bound the work before any SpawnPerUnit loop, including ribbons.
    pub(crate) fn batch_count(&self, sys: &SysState, count: f64) -> f64 {
        if !sys.package {
            return count;
        }
        let room = self.t.package_limit.unwrap_or(256).saturating_sub(self.particles.len()).min(64);
        if count.is_finite() { min(count, room as f64) } else { 0. }
    }

    /// Spawn (142c222e0): the SpawnPerUnit rate plus Rate x RateScale at EmitterTime, clamped at 0; the bursts whose
    /// Time has come; the rate particles first, then the burst ones.
    pub(super) fn spawn_rate_and_bursts(
        &mut self,
        mut dt: f64,
        sys: &mut SysState,
        others: Others,
        rng: &mut dyn RandomSource,
    ) {
        let t = self.t.clone();
        let mut rate = 0.0;
        let mut process = true;
        if let Some(spu) = &t.spu {
            let (r, p) = self.spawn_per_unit(dt, sys, rng);
            rate += max(r, 0.0);
            process = p;
            let _ = spu;
        }
        if process {
            let a = sample1(&t.rate, self.time, &sys.params, rng);
            let b = sample1(&t.rate_scale, self.time, &sys.params, rng);
            rate = max(a * b + rate, 0.0);
        }
        let mut burst = 0.0;
        if t.spu.as_ref().is_none_or(|s| s.process_bursts) {
            for (i, b) in t.bursts.iter().enumerate() {
                if self.fired[i] || b.time > self.time {
                    continue;
                }
                if dt < 1e-5 {
                    dt = 1e-5;
                }
                let mut n = b.count;
                if b.count_low > -1.0 {
                    let range = b.count - b.count_low + 1.0;
                    n = b.count_low + if range < 1.0 { 0.0 } else { (rng.next_f64() * range).trunc() };
                }
                burst += (sample1(&t.burst_scale, self.time, &sys.params, rng) * n).ceil();
                self.fired[i] = true;
            }
        }
        if !(rate > 0.0) && !(burst > 0.0) {
            return;
        }
        let nl = rate * dt + self.leftover;
        let n = nl.floor();
        let inc = if rate > 0.0 { 1.0 / rate } else { 0.0 };
        let start = inc * self.leftover + dt - inc;
        self.leftover = nl - n;
        let b_inc = if t.legacy_spawn && burst > 0.0 { 1.0 / burst } else { 0.0 };
        self.spawn_batch(sys, others, rng, n, start, inc);
        self.spawn_batch(sys, others, rng, burst, b_inc * dt, b_inc);
    }

    /// SpawnParticles (142c06f60): Interp runs down from 1 by 1 / Count; without legacy spawning SpawnTime runs down
    /// from StartTime by Increment after each particle kept, with it SpawnTime stays and Interp steps first.
    pub(super) fn spawn_batch(
        &mut self,
        sys: &mut SysState,
        others: Others,
        rng: &mut dyn RandomSource,
        count: f64,
        start_time: f64,
        inc: f64,
    ) {
        let count = self.batch_count(sys, count);
        let legacy = self.t.legacy_spawn;
        let interp_inc = if inc > 0.0 && count > 0.0 { 1.0 / count } else { 0.0 };
        let mut spawn_time = start_time;
        let mut interp = 1.0;
        let mut i = 0.0;
        while i < count {
            i += 1.0;
            if legacy {
                interp -= interp_inc;
            }
            if !self.spawn_one(sys, others, rng, spawn_time, None, interp, None, true) {
                continue;
            }
            if !legacy {
                spawn_time -= inc;
                interp -= interp_inc;
            }
        }
    }

    /// SpawnPerUnit GetSpawnAmount (142c4ff70): (Rate, the answer).
    pub(super) fn spawn_per_unit(&mut self, dt: f64, sys: &SysState, rng: &mut dyn RandomSource) -> (f64, bool) {
        let t = self.t.clone();
        let m = t.spu.as_ref().unwrap();
        let ppu = sample1(&m.value, self.time, &sys.params, rng) / m.unit;
        let mut moved = false;
        let mut rate = 0.0;
        if ppu >= 0.0 {
            let (l, o, k) = (sys.loc, sys.old_loc, m.keep);
            let mut dist = hypot3((l[0] - o[0]) * k[0], (l[1] - o[1]) * k[1], (l[2] - o[2]) * k[2]);
            if m.max_frame > 0.0 && dist > m.max_frame {
                dist = 0.0;
                self.travelled = 0.0;
            }
            if dist > 0.0 {
                if dist > m.tol * m.unit {
                    moved = true;
                }
                let n = ((dist + self.travelled) * ppu).floor();
                rate = if dt > 0.0 { n / dt } else { 0.0 };
                self.travelled = max(0.0, dist + self.travelled - n * m.unit);
            }
        }
        (rate, if m.ignore_rate { !moved } else { m.process_rate })
    }

    /// One particle: PreSpawn, the module Spawns, PostSpawn; one already past RelativeTime 1 is dropped. With
    /// `payload` (not ForceSpawn) HandleParticleSpawned (142c51160) counts it and reports each EPET_Spawn entry.
    /// Returns whether the particle was kept.
    #[allow(clippy::too_many_arguments)]
    pub fn spawn_one(
        &mut self,
        sys: &mut SysState,
        others: Others,
        rng: &mut dyn RandomSource,
        spawn_time: f64,
        at: Option<V3>,
        interp: f64,
        v0: Option<V3>,
        payload: bool,
    ) -> bool {
        let p = self.make_particle(sys, others, rng, spawn_time, at, interp, v0);
        if p.rel_time > 1.0 {
            return false;
        }
        let (loc, vel) = (p.loc, p.vel);
        let s = self.alloc(p);
        self.particles.push(s);
        if payload && !self.t.spawn_events.is_empty() {
            self.spawn_tracking += 1.0;
            let n = self.spawn_tracking;
            for ev in &self.t.spawn_events {
                if ev.freq == 0.0 || n % ev.freq == 0.0 {
                    sys.push_event(&ev.name, EventType::Spawn, loc, vel, self.time);
                }
            }
        }
        true
    }

    /// The EmitterToSimulation origin: the emitter origin for a local emitter; the component location plus the
    /// rotated, unscaled origin for a world one.
    pub(super) fn sim_origin(&self, sys: &SysState) -> V3 {
        let o = self.t.origin;
        if self.t.local {
            return o;
        }
        add3(sys.loc, sys.sim_vector(o))
    }

    /// EmitterToSimulation.TransformVector.
    pub(super) fn to_sim(&self, sys: &SysState, v: V3) -> V3 {
        if self.t.local { v } else { sys.sim_vector(v) }
    }

    /// PreSpawn, the module Spawns and PostSpawn (with its ParticleCounter stamp) of one particle.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn make_particle(
        &mut self,
        sys: &SysState,
        others: Others,
        rng: &mut dyn RandomSource,
        spawn_time: f64,
        at: Option<V3>,
        interp: f64,
        v0: Option<V3>,
    ) -> Particle {
        let t = self.t.clone();
        let mut p = Particle::fresh();
        p.uid = self.next_uid;
        self.next_uid += 1;
        p.loc = at.unwrap_or_else(|| self.sim_origin(sys));
        self.spawn_time = spawn_time;
        p.old = p.loc;
        if let Some(v) = v0 {
            p.vel = v;
            p.base_vel = v;
        }
        for m in &t.mods {
            self.spawn_module(&t, m, &mut p, sys, others, rng);
        }
        if !t.local && interp != 0.0 {
            let (o, l) = (sys.old_loc, sys.loc);
            if pow(o[0] - l[0], 2.0) + pow(o[1] - l[1], 2.0) + pow(o[2] - l[2], 2.0) > 1.0 {
                for c in 0..3 {
                    p.loc[c] += interp * (o[c] - l[c]);
                }
            }
        }
        p.old = p.loc;
        for c in 0..3 {
            p.loc[c] += spawn_time * p.vel[c];
        }
        p.order = self.counter & 0x1ff_ffff;
        self.counter = self.counter.wrapping_add(1);
        if t.mesh_align != 0 {
            align_mesh(t.mesh_align, &mut p);
        }
        p
    }

    pub(super) fn source<'a>(&self, others: Others<'a>, name: &str) -> Source<'a> {
        if let Some(e) = others.before.iter().find(|e| e.t.name == name) {
            return Source::Other(e);
        }
        if self.t.name == name {
            return Source::This;
        }
        match others.after.iter().find(|e| e.t.name == name) {
            Some(e) => Source::Other(e),
            None => Source::None,
        }
    }

    /// A module's Spawn.
    pub(super) fn spawn_module(
        &mut self,
        t: &EmitterTemplate,
        m: &Module,
        p: &mut Particle,
        sys: &SysState,
        others: Others,
        rng: &mut dyn RandomSource,
    ) {
        let et = self.time;
        let pr = &sys.params;
        match m {
            Module::Lifetime { lifetime } => {
                // UParticleModuleLifetime::Spawn 142c23000, in float32.
                let life32 = fround(sample1(lifetime, et, pr, rng));
                p.one_over_life = if life32 > 0.0 { fround(1.0 / life32) } else { 0.0 };
                p.rel_time = fround(fround(self.spawn_time) * p.one_over_life);
            }
            Module::Size { start } => {
                // SpawnEx 142c5ce60: Size += StartSize; BaseSize += StartSize with the Required UVFlippingMode.
                let s = sample(start, et, pr, rng);
                let mut f = s;
                let fl = t.flip;
                if fl == Flip::FlipUv || (fl == Flip::RandomFlipUv && rng.next_f64() > 0.5) {
                    f = f.map(|x| -x);
                } else if fl == Flip::FlipU || (fl == Flip::RandomFlipU && rng.next_f64() > 0.5) {
                    f[0] = -f[0];
                } else if fl == Flip::FlipV || (fl == Flip::RandomFlipV && rng.next_f64() > 0.5) {
                    f[1] = -f[1];
                } else if fl == Flip::RandomFlipUvIndependent {
                    if rng.next_f64() > 0.5 {
                        f[0] = -f[0];
                    }
                    if rng.next_f64() > 0.5 {
                        f[1] = -f[1];
                    }
                }
                for c in 0..3 {
                    p.size[c] += s[c];
                    p.base_size[c] += f[c];
                }
            }
            Module::Color { color, alpha } => {
                // Spawn 142c59470: Color = BaseColor = (StartColor, StartAlpha) at EmitterTime, alpha unclamped.
                let c = sample(color, et, pr, rng);
                let a = sample1(alpha, et, pr, rng);
                p.color = [c[0], c[1], c[2], a];
                p.base_color = p.color;
            }
            Module::ColorOverLife { color, alpha } => {
                // Spawn 142c59520: Color = BaseColor = the curves at RelativeTime.
                let c = sample(color, p.rel_time, pr, rng);
                let a = sample1(alpha, p.rel_time, pr, rng);
                p.color = [c[0], c[1], c[2], a];
                p.base_color = p.color;
            }
            Module::Rotation { start } => {
                p.rot += sample1(start, et, pr, rng) * std::f64::consts::PI * 2.0;
            }
            Module::RotationRate { start } => {
                let r = sample1(start, et, pr, rng) * std::f64::consts::PI * 2.0;
                p.rot_rate += r;
                p.base_rot_rate += r;
            }
            Module::Velocity { start, radial, world } => {
                // SpawnEx 142c5d100: StartVelocity into the simulation space; radial from the EmitterToSimulation
                // origin.
                let v0 = sample(start, et, pr, rng);
                let v = if t.local {
                    if *world { sys.inverse_transform_vector(v0) } else { v0 }
                } else if *world {
                    v0
                } else {
                    sys.sim_vector(v0)
                };
                let rad = sample1(radial, et, pr, rng);
                let eo = self.sim_origin(sys);
                let from = [p.loc[0] - eo[0], p.loc[1] - eo[1], p.loc[2] - eo[2]];
                let len = hypot3(from[0], from[1], from[2]);
                for c in 0..3 {
                    let d = v[c] + if len > 1e-8 { (from[c] / len) * rad } else { 0.0 };
                    p.vel[c] += d;
                    p.base_vel[c] += d;
                }
            }
            Module::Location { start } => {
                // SpawnEx 142c5b6a0: Location += EmitterToSimulation.TransformVector(StartLocation).
                let v = self.to_sim(sys, sample(start, et, pr, rng));
                for c in 0..3 {
                    p.loc[c] += v[c];
                }
            }
            Module::LocationSphere { pos, neg, radius, surface, start, velocity, velocity_scale } => {
                // Spawn 142c5c040: DetermineUnitDirection (142c3df00) per enabled axis; SurfaceOnly normalises it;
                // offset = dir x StartRadius, each axis clamped to |normalised dir| x StartRadius.
                let mut u = [0.0; 3];
                for c in 0..3 {
                    let r = rng.next_f64();
                    u[c] = if pos[c] && neg[c] {
                        r * 2.0 - 1.0
                    } else if pos[c] {
                        r
                    } else if neg[c] {
                        -r
                    } else {
                        0.0
                    };
                }
                let rad = sample1(radius, et, pr, rng);
                let l2 = u[0] * u[0] + u[1] * u[1] + u[2] * u[2];
                let mut n = u;
                if l2 > 1e-8 {
                    for c in 0..3 {
                        n[c] = u[c] / l2.sqrt();
                    }
                }
                let d = if *surface { n } else { u };
                let mut off = [0.0; 3];
                for c in 0..3 {
                    if !pos[c] && !neg[c] {
                        continue;
                    }
                    let mx = n[c].abs() * rad;
                    off[c] = min(max(d[c] * rad, -mx), mx);
                }
                let st = sample(start, et, pr, rng);
                let loc = self.to_sim(sys, add3(off, st));
                for c in 0..3 {
                    p.loc[c] += loc[c];
                }
                if *velocity {
                    let s = sample1(velocity_scale, et, pr, rng);
                    let v = self.to_sim(sys, off);
                    for c in 0..3 {
                        p.vel[c] += v[c] * s;
                        p.base_vel[c] += v[c] * s;
                    }
                }
            }
            Module::LocationCylinder {
                r0,
                r1,
                h,
                pos,
                neg,
                start,
                radius,
                height,
                surface,
                velocity,
                radial_velocity,
                velocity_scale,
            } => {
                // Spawn 142b5b940: a unit direction redrawn until its radial part lies inside the radius (51 draws),
                // height in +-StartHeight / 2, SurfaceOnly normalising the radial part off the caps, clamped.
                let (r0, r1, h) = (*r0, *r1, *h);
                let st = sample(start, et, pr, rng);
                let rad = sample1(radius, et, pr, rng);
                let half = sample1(height, et, pr, rng) / 2.0;
                let mut u = cylinder_dir(pos, neg, rng);
                let mut tries = 0;
                while hypot2(u[r0] * rad, u[r1] * rad) > rad {
                    if tries >= 50 {
                        let l = hypot2(u[r0], u[r1]);
                        let l = if l == 0.0 || l.is_nan() { 1.0 } else { l };
                        u[r0] /= l;
                        u[r1] /= l;
                        break;
                    }
                    u = cylinder_dir(pos, neg, rng);
                    tries += 1;
                }
                let l2 = hypot2(u[r0], u[r1]);
                let n20 = if l2 > 1e-8 { u[r0] / l2 } else { 0.0 };
                let n21 = if l2 > 1e-8 { u[r1] / l2 } else { 0.0 };
                let mut off = [0.0; 3];
                off[h] = u[h] * half;
                let cap = *surface && (off[h].abs() - half).abs() < 1e-4;
                off[r0] = (if *surface && !cap { n20 } else { u[r0] }) * rad;
                off[r1] = (if *surface && !cap { n21 } else { u[r1] }) * rad;
                off[r0] = clamp_abs(off[r0], n20.abs() * rad);
                off[r1] = clamp_abs(off[r1], n21.abs() * rad);
                off[h] = clamp_abs(off[h], half);
                let loc = self.to_sim(sys, add3(off, st));
                for c in 0..3 {
                    p.loc[c] += loc[c];
                }
                if *velocity {
                    let mut v = off;
                    if *radial_velocity {
                        v[h] = 0.0;
                    }
                    let k = sample1(velocity_scale, et, pr, rng);
                    for x in &mut v {
                        *x *= k;
                    }
                    let w = self.to_sim(sys, v);
                    for c in 0..3 {
                        p.vel[c] += w[c];
                        p.base_vel[c] += w[c];
                    }
                }
            }
            Module::CameraOffset { offset, .. } => {
                // Spawn 142c59220: CameraOffset at RelativeTime, x the largest |Scale3D| axis for a world emitter.
                let k =
                    if t.local { 1.0 } else { max(max(sys.scale[0].abs(), sys.scale[1].abs()), sys.scale[2].abs()) };
                p.cam_offset = sample1(offset, p.rel_time, pr, rng) * k;
                p.cam_base = p.cam_offset;
            }
            Module::SubUV { .. } => {
                // Spawn 142c237e0: nothing with None; the random modes pick; the linear ones as the update.
                match t.interp {
                    SubUvMethod::None => {}
                    SubUvMethod::Random | SubUvMethod::RandomBlend => p.sub_image = random_image(t, p, rng),
                    _ => update(t, m, et, p, 0.0, sys, rng, true),
                }
            }
            Module::SubUvMovie { .. } => {
                // Spawn 142c23890 (vtable 1442c14e0): nothing with InterpolationMethod None; the random modes call the
                // module's DetermineImageIndex with SpawnTime as the DeltaTime.
                // Unverified: the linear modes (the 4.26 source from memory; the exe's linear branch not read): the
                // payload Time starts at StartingFrame (class default 1) clamped to [0, SubImages - 1] when above 1,
                // at trunc(rand x (SubImages - 1)) when 0, else at 0; then DetermineImageIndex with SpawnTime.
                if t.interp != SubUvMethod::None {
                if !matches!(t.interp, SubUvMethod::Random | SubUvMethod::RandomBlend)
                    && let Module::SubUvMovie { starting_frame: start, .. } = m
                {
                    let n = t.sub_h * t.sub_v;
                    if *start > 1.0 {
                        p.sub_time = min(max(*start, 0.0), n - 1.0);
                    } else if *start == 0.0 {
                        p.sub_time = (rng.next_f64() * (n - 1.0)).trunc();
                    }
                }
                p.sub_image = movie_image(t, m, et, p, self.spawn_time, sys, rng);
                }
            }
            Module::LocationDirect { location, offset, .. } => {
                // Spawn 142c59ad0 (vtable 1442c5fd0): Location = Location(RelativeTime), through ComponentToWorld
                // (TransformPosition, with scale) unless the emitter is local; the payload = LocationOffset(EmitterTime),
                // added to Location.
                let v = sample(location, p.rel_time, pr, rng);
                let l = if t.local { v } else { sys.to_world(true, v) };
                let o = sample(offset, et, pr, rng);
                p.direct = o;
                for c in 0..3 {
                    p.loc[c] = l[c] + o[c];
                }
            }
            Module::ParameterDynamic { .. } => {
                // PreSpawn zeroes the payload; EDPV_AutoSet leaves it.
                p.dyn_param = [0.0; 4];
                update(t, m, et, p, 0.0, sys, rng, true);
            }
            Module::ColorScaleOverLife { .. }
            | Module::SizeMultiplyLife { .. }
            | Module::RotationRateMultiplyLife { .. } => {
                update(t, m, et, p, 0.0, sys, rng, true);
            }
            Module::VelocityOverLifetime { absolute, vel } => {
                if *absolute {
                    let v = self.to_sim(sys, sample(vel, p.rel_time, pr, rng));
                    p.vel = v;
                    p.base_vel = v;
                }
            }
            Module::LocationEmitter {
                name,
                sequential,
                inherit_velocity,
                velocity_scale,
                inherit_rotation,
                rotation_scale,
            } => {
                // Spawn 142c59ca0: the first emitter instance named EmitterName; its particle picked at random or in
                // order; Location set to it across the spaces.
                let src = self.source(others, name);
                let (n, src_local, src_mesh) = match &src {
                    Source::None => return,
                    Source::This => (self.particles.len(), t.local, t.kind == Kind::Mesh),
                    Source::Other(e) => (e.particles.len(), e.t.local, e.t.kind == Kind::Mesh),
                };
                let mut i = 0.0;
                if *sequential {
                    self.last_selected += 1.0;
                    i = self.last_selected;
                    if i >= n as f64 {
                        i = 0.0;
                        self.last_selected = 0.0;
                    }
                } else if n > 0 {
                    i = (rng.next_f64() * n as f64).trunc();
                }
                let i = i as usize;
                if i >= n {
                    return;
                }
                let read = |q: &Particle| SourceParticle {
                    loc: q.loc,
                    vel: q.vel,
                    rot: q.rot,
                    mesh_rot: q.mesh_rot,
                    rel_time: q.rel_time,
                };
                let sp = match &src {
                    Source::This => read(self.particle(i)),
                    Source::Other(e) => read(e.particle(i)),
                    Source::None => unreachable!(),
                };
                if sp.rel_time == 0.0 && sp.loc[0] == 0.0 && sp.loc[1] == 0.0 && sp.loc[2] == 0.0 {
                    p.loc = if t.local { ZERO3 } else { sys.loc };
                } else if src_local == t.local {
                    p.loc = sp.loc;
                } else if src_local {
                    p.loc = sys.to_world(true, sp.loc);
                } else {
                    let (r, sc) = (&sys.rot, sys.scale);
                    let d = [sp.loc[0] - sys.loc[0], sp.loc[1] - sys.loc[1], sp.loc[2] - sys.loc[2]];
                    for k in 0..3 {
                        p.loc[k] = if sc[k].abs() <= 1e-8 {
                            0.0
                        } else {
                            (d[0] * r[3 * k] + d[1] * r[3 * k + 1] + d[2] * r[3 * k + 2]) / sc[k]
                        };
                    }
                }
                if *inherit_velocity {
                    let k = *velocity_scale;
                    for c in 0..3 {
                        p.base_vel[c] += k * sp.vel[c];
                        p.vel[c] += k * sp.vel[c];
                    }
                }
                if *inherit_rotation {
                    p.rot += sp.rot * *rotation_scale;
                    if t.kind == Kind::Mesh && src_mesh {
                        for c in 0..3 {
                            p.mesh_rot[c] += sp.mesh_rot[c];
                        }
                    }
                }
            }
            Module::Orbit { offset, rotation, rate } => {
                // Spawn 142c5af40, per option with bProcessDuringSpawn, at RelativeTime or EmitterTime.
                if offset.spawn {
                    let v = sample(&offset.amount, if offset.emitter_time { et } else { p.rel_time }, pr, rng);
                    for c in 0..3 {
                        p.orb_prev[c] = p.orbit[c];
                        p.orb_base[c] += v[c];
                        p.orbit[c] += v[c];
                    }
                }
                if rotation.spawn {
                    let v = sample(&rotation.amount, if rotation.emitter_time { et } else { p.rel_time }, pr, rng);
                    for c in 0..3 {
                        p.orb_rot[c] += v[c];
                    }
                }
                if rate.spawn {
                    let v = sample(&rate.amount, if rate.emitter_time { et } else { p.rel_time }, pr, rng);
                    for c in 0..3 {
                        p.orb_base_rate[c] += v[c];
                        p.orb_rate[c] += v[c];
                    }
                }
            }
            Module::TypeDataMesh { rpy } => {
                // FParticleMeshEmitterInstance::PostSpawn (142c19990): InitialOrientation = RollPitchYawRange at
                // SpawnTime.
                p.mesh_init = sample(rpy, self.spawn_time, pr, rng);
            }
            Module::MeshRotation { start, inherit_parent } => {
                // StartRotation in turns; bInheritParent adds the component rotation's Euler (in turns).
                let mut r = sample(start, et, pr, rng);
                if *inherit_parent {
                    let e = rows_to_euler(&sys.rot);
                    for c in 0..3 {
                        r[c] += e[c] / 360.0;
                    }
                }
                for c in 0..3 {
                    p.mesh_rot[c] += r[c] * 360.0;
                }
            }
            Module::MeshRotationRate { start } => {
                let r = sample(start, et, pr, rng);
                for c in 0..3 {
                    p.mesh_rate[c] += r[c] * 360.0;
                    p.mesh_rate_base[c] += r[c] * 360.0;
                }
            }
            Module::Acceleration { accel, owner_scale, world } => {
                // Spawn 142c228a0: UsedAcceleration = Acceleration(EmitterTime); Velocity and BaseVelocity += it x
                // SpawnTime (through the inverse transform for bAlwaysInWorldSpace in a local emitter).
                let mut a = sample(accel, et, pr, rng);
                if *owner_scale {
                    for c in 0..3 {
                        a[c] *= sys.scale[c];
                    }
                }
                p.accel = a;
                let v = if t.local && *world { sys.inverse_transform_vector(a) } else { a };
                for c in 0..3 {
                    p.vel[c] += v[c] * self.spawn_time;
                    p.base_vel[c] += v[c] * self.spawn_time;
                }
            }
            Module::VelocityCone { angle, velocity, direction, world } => {
                // SpawnEx 142c5d490: Angle and Velocity at EmitterTime, then one random fraction; the cone rotator
                // Pitch = trunc(Angle x 182.03784), Yaw = trunc(frac x 65533.625) degrees, D = its matrix's row 2
                // (-sinP cosY, -sinP sinY, cosP), set on the axes from Direction (default and zero: +Z). A world
                // emitter without bInWorldSpace through ComponentToWorld (scale and rotation, not
                // EmitterToSimulation), a local one with bInWorldSpace through its inverse; into Velocity and
                // BaseVelocity. bApplyOwnerScale (never set) would scale it.
                let a = sample1(angle, et, pr, rng);
                let speed = sample1(velocity, et, pr, rng);
                let pitch = ((a * 182.03784).trunc() * std::f64::consts::PI) / 180.0;
                let yaw = ((rng.next_f64() * 65533.625).trunc() * std::f64::consts::PI) / 180.0;
                let sp = sin(pitch);
                let (d0, d1, d2) = (-sp * cos(yaw), -sp * sin(yaw), cos(pitch));
                let f = *direction;
                let (mut r, mut u);
                if !(f[0] == 0.0 && f[1] == 0.0 && f[2].abs() == 1.0) {
                    r = cross3(UNIT_Z, f);
                    u = cross3(f, r);
                } else {
                    u = cross3(f, UNIT_X);
                    r = cross3(u, f);
                }
                unit3(&mut r);
                unit3(&mut u);
                let mut v0 = [0.0; 3];
                for c in 0..3 {
                    v0[c] = (d0 * r[c] + d1 * u[c] + d2 * f[c]) * speed;
                }
                let v = if t.local {
                    if *world { sys.inverse_transform_vector(v0) } else { v0 }
                } else if *world {
                    v0
                } else {
                    sys.transform_vector(v0)
                };
                for c in 0..3 {
                    p.vel[c] += v[c];
                    p.base_vel[c] += v[c];
                }
            }
            Module::Collision { damping, damping_rotation, max, delay, .. } => {
                // UParticleModuleCollision::Spawn 142c59340, every distribution at EmitterTime: UsedDampingFactor,
                // UsedDampingFactorRotation, UsedCollisions = RoundToInt(MaxCollisions) (floor(x + 0.5)), Delay =
                // DelayAmount; SpawnTime < Delay sets DelayCollisions (and clears CollisionHasOccurred).
                p.coll_damp = sample(damping, et, pr, rng);
                p.coll_damp_rot = sample(damping_rotation, et, pr, rng);
                p.coll = (sample1(max, et, pr, rng) + 0.5).floor();
                p.coll_delay = delay.as_ref().map_or(0.0, |d| sample1(d, et, pr, rng));
                if self.spawn_time < p.coll_delay {
                    p.flags = (p.flags | PF_DELAY_COLLISIONS) & !PF_COLLISION_HAS_OCCURRED;
                }
            }
            Module::AccelerationConstant { accel, world } => {
                // Unverified: UParticleModuleAccelerationConstant::Spawn (the 4.26 source from memory, not read in the
                // exe): Velocity and BaseVelocity += Acceleration (a plain vector, no distribution and no owner scale)
                // x SpawnTime, through ComponentToWorld.InverseTransformVector for bAlwaysInWorldSpace in a local
                // emitter, else as it is (EmitterToSimulation of a local emitter is the identity here: no emitter
                // origin or rotation is ported).
                let a = if t.local && *world { sys.inverse_transform_vector(*accel) } else { *accel };
                for c in 0..3 {
                    p.vel[c] += a[c] * self.spawn_time;
                    p.base_vel[c] += a[c] * self.spawn_time;
                }
            }
            Module::MeshRotationRateMultiplyLife { mult } => {
                // Unverified: UParticleModuleMeshRotationRateMultiplyLife::Spawn (the 4.26 source from memory, not
                // read in the exe): the mesh rotation payload's RotationRate x LifeMultiplier at RelativeTime, per
                // axis (RotationRateBase kept). The Update does the same every tick.
                let v = sample(mult, p.rel_time, pr, rng);
                for c in 0..3 {
                    p.mesh_rate[c] *= v[c];
                }
            }
            // (RotationOverLifetime's Spawn is the empty stub; SizeScale has none; SizeScaleBySpeed's Spawn +0x270 is
            // a stub, vtable 1442cacd8)
            Module::RotationOverLifetime { .. } | Module::SizeScale { .. } | Module::SizeScaleBySpeed { .. } => {}
            Module::AttractorPoint { .. }
            | Module::SourceMovement { .. }
            | Module::AccelerationDrag { .. }
            // (UParticleModuleAccelerationOverLifetime has no Spawn of its own)
            | Module::AccelerationOverLifetime { .. }
            // (UParticleModuleMeshRotationRateOverLife has no Spawn of its own: see its Update)
            | Module::MeshRotationRateOverLife { .. }
            | Module::None => {}
        }
    }

    /// Each particle's update modules in the template's order, particle by particle.
    pub(super) fn update_all(&mut self, dt: f64, sys: &mut SysState, rng: &mut dyn RandomSource) {
        let t = self.t.clone();
        if t.upd_mods.is_empty() {
            return;
        }
        let time = self.time;
        for &s in &self.particles {
            let p = &mut self.slots[s];
            for &mi in &t.upd_mods {
                let m = &t.mods[mi];
                if let Module::Collision { done, reach, .. } = m {
                    collide(&t, *done, *reach, p, dt, sys, &mut self.collision_tracking, time);
                } else {
                    update(&t, m, time, p, dt, sys, rng, false);
                }
            }
        }
    }
}
