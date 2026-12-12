//! Beams.

#[allow(clippy::wildcard_imports)]
use super::*;

impl EmitterInstance {
    // ---------- beams ----------

    /// FParticleBeam2EmitterInstance::Tick (142bfc2e0): Tick_EmitterTimeSetup, KillParticles (past RelativeTime 1,
    /// swapped with the last), the spawn, ResetParticleParameters, the module updates, Tick_ModulePostUpdate
    /// (142bfd460: the Source, Target and Noise modules' Update, then the TypeData's), UpdateBoundingBox; EmitterTime
    /// gets the delay back. No CheckEmitterFinished: bEmitterIsDone stays false.
    /// The spawn (not while suppressed or EmitterTime < 0; EmitterLoops 0, LoopCount < EmitterLoops or
    /// SecondsSinceCreation < EmitterLoops x EmitterDuration): SpawnRate = Rate(EmitterTime); with fewer live beams
    /// than BeamCount, a rate <= 0 becomes 1 / DeltaTime (one beam: how the Lasso emitter, Rate 0 and no burst, gets
    /// its beam) and bAlwaysOn (DeltaTime > 1e-4) adds a burst of BeamCount at BeamCount / DeltaTime; Number =
    /// floor(SpawnRate x DeltaTime + SpawnFraction), Count = max(Burst, Number), 1 when no beam lives and Count is 0,
    /// capped at BeamCount - live. So a beam that dies is replaced in the same tick.
    pub(super) fn tick_beam(&mut self, dt: f64, sys: &mut SysState, others: Others, rng: &mut dyn RandomSource) {
        let t = self.t.clone();
        let b = t.beam.as_ref().unwrap();
        let delay = self.time_setup(dt, rng);
        let mut i = self.particles.len();
        while i > 0 {
            i -= 1;
            if self.slots[self.particles[i]].rel_time > 1.0 {
                self.remove_at(i);
            }
        }
        if sys.active
            && self.time >= 0.0
            && (t.loops == 0.0 || self.loop_count < t.loops || self.secs < t.loops * self.duration)
        {
            let mut rate = sample1(&t.rate, self.time, &sys.params, rng);
            let inv = if dt > 0.0 { 1.0 / dt } else { 0.0 };
            let mut burst = 0.0;
            let live = self.particles.len();
            if live < b.count {
                if rate <= 0.0 {
                    rate = inv;
                }
                if b.always_on && dt > 1e-4 {
                    burst = b.count as f64;
                    rate += b.count as f64 * inv;
                }
            }
            if rate > 0.0 {
                let nl = rate * dt + self.leftover;
                let n = nl.floor();
                let inc = 1.0 / rate;
                let start = inc * self.leftover + dt - inc;
                self.leftover = nl - n;
                let mut count = max(burst, n);
                if live == 0 && count == 0.0 {
                    count = 1.0;
                }
                count = min(count, b.count.saturating_sub(live) as f64);
                let mut k = 0.0;
                while k < count {
                    self.spawn_beam(sys, others, rng, start);
                    k += 1.0;
                }
            }
        }
        self.reset_params(dt);
        self.update_all(dt, sys, rng);
        for i in 0..self.particles.len() {
            self.update_beam(i, sys, rng, false);
        }
        // UpdateBoundingBox (142bff620): float32 in the build. Per live beam the particle's
        // OldLocation = Location, then (unless just spawned without legacy spawning) Location += dt x Velocity and
        // Rotation += dt x RotationRate, Rotation = Fmod(Rotation, 2 pi). Without a fixed relative box the box starts
        // at the component location and takes the particle's Location, SourcePoint and TargetPoint, each also shifted
        // by NoiseRange's out range min and max on all three axes (raw: no NoiseRangeScale, no transform); then it
        // grows on every axis by MaxSize = the largest |Size x Scale| of any axis, at least 1.
        // Unverified: Component.bWarmingUp is not kept by the player (taken as false); PositionOffsetThisTick is 0
        // (no origin shift).
        let (nmin, nmax) = b.noise.as_ref().map_or((0.0, 0.0), |n| n.out_range);
        let mut bx = Box3 { min: sys.loc, max: sys.loc };
        let mut max_size: f64 = 1.0;
        for &s in &self.particles {
            let p = &mut self.slots[s];
            p.old = p.loc;
            if !p.just_spawned || t.legacy_spawn {
                for c in 0..3 {
                    p.loc[c] += dt * p.vel[c];
                }
                p.rot += dt * p.rot_rate;
            }
            p.just_spawned = false;
            p.rot %= std::f64::consts::TAU;
            let bm = p.bm.as_ref().unwrap();
            for pt in [p.loc, bm.src, bm.tgt] {
                for d in [0.0, nmin, nmax] {
                    for c in 0..3 {
                        bx.min[c] = min(bx.min[c], pt[c] + d);
                        bx.max[c] = max(bx.max[c], pt[c] + d);
                    }
                }
            }
            for c in 0..3 {
                max_size = max(max_size, (p.size[c] * sys.scale[c]).abs());
            }
        }
        if !sys.fixed_box {
            self.bbox = Some(if self.particles.is_empty() {
                Box3 { min: sys.loc.map(|v| v - 1.0), max: sys.loc.map(|v| v + 1.0) }
            } else {
                Box3 { min: bx.min.map(|v| v - max_size), max: bx.max.map(|v| v + max_size) }
            });
        }
        self.time += delay;
    }

    /// One beam: the module Spawns, then PostSpawn (142bf3c40: the Source, Target and Noise modules' Spawn, the
    /// TypeData's, the base PostSpawn). Noise Spawn (142bfb1f0, with bLowFreq_Enabled and a Frequency): the frequency
    /// is Frequency, or trunc((Frequency - Frequency_LowRange) x rand + Frequency_LowRange) with a low range; that many
    /// + 1 noise points.
    pub(super) fn spawn_beam(
        &mut self,
        sys: &mut SysState,
        others: Others,
        rng: &mut dyn RandomSource,
        spawn_time: f64,
    ) {
        let t = self.t.clone();
        let b = t.beam.as_ref().unwrap();
        let mut p = self.make_particle(sys, others, rng, spawn_time, None, 0.0, None);
        if p.rel_time > 1.0 {
            return;
        }
        let freq = match &b.noise {
            Some(n) if n.low > 0.0 => ((n.freq - n.low) * rng.next_f64() + n.low).trunc(),
            Some(n) => n.freq,
            None => 0.0,
        };
        // TaperValues count (TypeData Spawn 142bfb770): with an enabled low-frequency BeamNoise (frequency + 1) x
        // NoiseTessellation (at least 1), else 2 without interpolation points and InterpolationPoints + 1 with them.
        let tapers = match (&b.taper, &b.noise) {
            (None, _) => 0.0,
            (Some(_), Some(n)) => (freq + 1.0) * n.tess,
            (Some(_), None) if b.interp == 0 => 2.0,
            (Some(_), None) => b.interp as f64 + 1.0,
        };
        p.bm = Some(Box::new(BeamPayload {
            src: ZERO3,
            src_tan: ZERO3,
            src_str: 0.0,
            tgt: ZERO3,
            tgt_tan: ZERO3,
            tgt_str: 0.0,
            freq,
            noise: if freq > 0.0 { vec![ZERO3; freq as usize + 1] } else { Vec::new() },
            noise_scale: 1.0,
            dir: UNIT_X,
            step: 0.0,
            steps: 0.0,
            tris: 0.0,
            pts: if b.interp > 0 { vec![ZERO3; b.interp] } else { Vec::new() },
            taper: vec![0.0; tapers as usize],
        }));
        let s = self.alloc(p);
        self.particles.push(s);
        self.update_beam(self.particles.len() - 1, sys, rng, true);
    }

    /// The beam modules on beam `i`, at its spawn and in every tick.
    /// Source (ResolveSourceData 142bf5450). UserSet: the instance's UserSetSourceArray, entry [beam index], [0] past
    /// its end; Emitter: the component's location; Actor: the root component's place of the actor in the component's
    /// instance parameter named SourceName (142bf5340; looked up again at every call); an empty array, no actor and
    /// Default: the Source distribution at EmitterTime, through ComponentToWorld (with its scale) unless
    /// bSourceAbsolute. Tangent (Direct): ComponentToWorld.TransformVector(1, 0, 0); strength: SourceStrength at
    /// EmitterTime. No Source module (TypeData Spawn 142bfb770): the component's location, that tangent, strength 1.
    /// Target (ResolveTargetData 142bf5cd0): the same with TargetName / Target / bTargetAbsolute; no Target module and
    /// BeamMethod Distance: the source + the component's X axis x Distance.
    /// Noise Update (142bfd820) with 0 <= NoiseLockTime <= 1e-4: every tick point i = NoiseRange at i / (frequency +
    /// 1), so the curve runs along the beam. Spawn (142bfb1f0) fills the points at the same t = i x (1 / (frequency +
    /// 1)); the same call is used here. Unverified: a longer NoiseLockTime runs a timer that
    /// rewrites the points without bSmooth in a way not read; here they keep the Spawn's values (the
    /// grapple's 0.5 s is its beam's Lifetime: the beam is replaced as the timer would end).
    /// TypeData Update (142bfdfd0), Speed 0: the particle sits on the target and the beam is locked; Direction =
    /// target - source, normalised; with noise StepSize = distance / (frequency + 1), Steps = frequency,
    /// TriangleCount = (Steps + 1) x NoiseTessellation x 2; without, one step and two triangles, or with
    /// InterpolationPoints > 0 StepSize = distance / InterpolationPoints, Steps = InterpolationPoints and 2 x Steps
    /// triangles. With InterpolationPoints > 0 (noise or not), the InterpolatedPoints k = 1 .. InterpolationPoints at
    /// t = k / InterpolationPoints on FMath::CubicInterp(source, source tangent x source strength, target, target
    /// tangent x target strength), a tangent with every component within 1e-4 taken as
    /// ComponentToWorld.TransformVector(1, 0, 0).
    /// FrequencyDistance > 0 (with noise): the frequency is capped at trunc(distance / FrequencyDistance) and, with
    /// bApplyNoiseScale, the noise distance scale is NoiseScale(capped / frequency) (from
    /// 142bfdfd0). Unverified: the capped count taken for Steps, StepSize and TriangleCount alike, the ratio's
    /// denominator taken as the beam's own frequency (both the same for the one beam with FrequencyDistance, the
    /// grapple's), and the interpolated points with noise computed as without (142bfdfd0's noise branch not read: the
    /// interpolated-noise fill 142c3eb10 reads them, with InterpolationSteps taken as InterpolationPoints).
    /// Tangents (ResolveSourceData / ResolveTargetData, +0x8c): Direct and Emitter
    /// ComponentToWorld.TransformVector(1, 0, 0); UserSet the instance's UserSetSourceTangentArray (no graph calls
    /// SetBeamSourceTangent or its kin: always empty here), empty: the Tangent distribution at the particle's
    /// RelativeTime through TransformVector unless bSourceAbsolute; Distribution that sample as it is. Strength: the
    /// Strength distribution at RelativeTime (the UserSet strength array is empty as well).
    /// BeamModifier (TypeData Spawn 142bfb770 and Update 142bfdfd0, after the ends are resolved): the source slot's
    /// payload adds its Position to SourcePoint (multiplies with bScale) and its Strength to SourceStrength; the
    /// target slot's the same to the target. World space, untransformed; Source Spawn has put the particle on the
    /// source point before. Unverified: the module's own Spawn / Update (its vtable +0x270 / +0x278), which fill the
    /// payload, are not read: the payload is taken as the Position / Strength distributions at EmitterTime (every
    /// module here has constants).
    /// Taper (TypeData Spawn 142bfb770, TaperMethod not None, Full or Partial alike): TaperValues[i] = TaperFactor(t)
    /// x TaperScale(t), t = i / (count - 1); written at the spawn only.
    pub(super) fn update_beam(&mut self, i: usize, sys: &SysState, rng: &mut dyn RandomSource, spawning: bool) {
        let t = self.t.clone();
        let b = t.beam.as_ref().unwrap();
        let et = self.time;
        let pp = &sys.params;
        let slot = self.particles[i];
        let p = &mut self.slots[slot];
        let rel = p.rel_time;
        let bm = p.bm.as_deref_mut().unwrap();
        let x = sys.transform_vector(UNIT_X);
        match &b.source {
            None => {
                if spawning {
                    bm.src = sys.loc;
                    bm.src_tan = x;
                    bm.src_str = 1.0;
                }
            }
            Some(e) if spawning || !e.locked => {
                let user = usize::try_from(b.index).ok().and_then(|k| sys.beam_sources.get(k));
                bm.src = beam_resolve(e, user, i, et, sys, rng);
                bm.src_tan = beam_tangent(e, rel, x, sys, rng);
                bm.src_str = sample1(&e.strength, rel, pp, rng);
            }
            Some(_) => {}
        }
        match &b.target {
            None => {
                if spawning {
                    let d = if b.by_distance { sample1(&b.distance, et, pp, rng) } else { 0.0 };
                    let xn = safe_normal(x);
                    for c in 0..3 {
                        bm.tgt[c] = bm.src[c] + xn[c] * d;
                    }
                    bm.tgt_tan = x;
                    bm.tgt_str = 1.0;
                }
            }
            Some(e) if spawning || !e.locked => {
                let user = usize::try_from(b.index).ok().and_then(|k| sys.beam_targets.get(k));
                bm.tgt = beam_resolve(e, user, i, et, sys, rng);
                bm.tgt_tan = beam_tangent(e, rel, x, sys, rng);
                bm.tgt_str = sample1(&e.strength, rel, pp, rng);
            }
            Some(_) => {}
        }
        if let Some(n) = &b.noise
            && !bm.noise.is_empty()
            && (spawning || (n.lock_time >= 0.0 && n.lock_time <= 1e-4))
        {
            let step = 1.0 / (bm.freq + 1.0);
            for (k, v) in bm.noise.iter_mut().enumerate() {
                *v = sample(&n.range, k as f64 * step, pp, rng).map(fround);
            }
        }
        if spawning {
            // Source Spawn (142bfb4a0) puts the new particle on the source point; TypeData Spawn then applies the
            // modifiers and writes the taper values.
            p.loc = bm.src;
            bm.src_str = beam_modify(b.src_mod.as_ref(), &mut bm.src, bm.src_str, et, pp, rng);
            bm.tgt_str = beam_modify(b.tgt_mod.as_ref(), &mut bm.tgt, bm.tgt_str, et, pp, rng);
            if let Some((factor, scale)) = &b.taper {
                let n = bm.taper.len() as f64;
                for (k, v) in bm.taper.iter_mut().enumerate() {
                    let a = k as f64 * (1.0 / (n - 1.0));
                    *v = fround(sample1(factor, a, pp, rng) * sample1(scale, a, pp, rng));
                }
            }
            return;
        }
        bm.src_str = beam_modify(b.src_mod.as_ref(), &mut bm.src, bm.src_str, et, pp, rng);
        bm.tgt_str = beam_modify(b.tgt_mod.as_ref(), &mut bm.tgt, bm.tgt_str, et, pp, rng);
        p.loc = bm.tgt;
        let d = [bm.tgt[0] - bm.src[0], bm.tgt[1] - bm.src[1], bm.tgt[2] - bm.src[2]];
        let len = max(hypot3(d[0], d[1], d[2]), 1e-8);
        bm.dir = [d[0] / len, d[1] / len, d[2] / len];
        if let (Some(n), false) = (&b.noise, bm.noise.is_empty()) {
            let mut steps = bm.freq;
            if n.freq_dist > 0.0 {
                steps = min(steps, (len / n.freq_dist).trunc());
                if n.apply_scale {
                    bm.noise_scale = fround(sample1(&n.scale, steps / bm.freq, pp, rng));
                }
            }
            bm.step = len / (steps + 1.0);
            bm.steps = steps;
            bm.tris = (steps + 1.0) * n.tess * 2.0;
            if !bm.pts.is_empty() {
                interp_points(bm, b.interp, x);
            }
        } else if !bm.pts.is_empty() {
            let n = b.interp as f64;
            bm.step = len / n;
            bm.steps = n;
            bm.tris = n * 2.0;
            interp_points(bm, b.interp, x);
        } else {
            bm.step = len;
            bm.steps = 1.0;
            bm.tris = 2.0;
        }
    }
}
