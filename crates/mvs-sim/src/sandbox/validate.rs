//! Bound work and reject non-finite numbers at the same boundary for menu, history and file commands.
use super::{Command, Setting, Side, SpawnKind, Target};
use crate::Real;

fn valid_setting(value: Setting) -> bool {
    use Setting::*;
    match value {
        Size(v) => (0.1..=10.0).contains(&v),
        Gravity(v) => (-10.0..=10.0).contains(&v),
        Speed(v) | Jump(v) | Weight(v) | Hitstun(v) | Cooldown(v) => (0.0..=10.0).contains(&v),
        Damage(v) | DamageTaken(v) | Knockback(v) | KnockbackTaken(v) => (0.0..=100.0).contains(&v),
        AttackSpeed(v) => (0.1..=5.0).contains(&v),
        Shots(n) => (1..=20).contains(&n),
        Spread(v) => (0.0..=360.0).contains(&v),
        Cancel(_) | NoRecovery(_) | GroundInAir(_) | AirOnGround(_) | InfiniteAmmo(_) | FullCharge(_) | NoDecay(_)
        | InfiniteAir(_) | InfiniteDodge(_) | EmptyDodge(_) | Invulnerable(_) | Armor(_) | Frozen(_) | Hold(_)
        | LockDamage(_) | UnlimitedObjects(_) => true,
    }
}

fn point(value: Option<[Real; 2]>) -> bool {
    value.is_none_or(|v| v.into_iter().all(|n| (-100_000.0..=100_000.0).contains(&n)))
}

fn key(name: &str) -> bool {
    name.len() <= 256 && !name.contains(['\\', '/']) && !name.contains("..") && !name.chars().any(char::is_control)
}

fn target(t: Target) -> bool {
    match t {
        Target::One(i) => i < super::MAX_TARGETS,
        Target::Team(i) => super::valid_team(i),
        _ => true,
    }
}

/// Pure format and range checks. World-dependent checks such as a removed fighter are made at execution.
pub fn validate(cmd: &Command) -> Result<(), String> {
    use Command::*;
    let valid = match cmd {
        Build(layout) => return super::build::check(layout),
        Set(t, s) => target(*t) && valid_setting(*s),
        Damage(t, d) => target(*t) && (0.0..=9999.0).contains(d),
        Launch { target: t, position, velocity } => {
            target(*t) && (position.is_some() || velocity.is_some()) && point(*position) && point(*velocity)
        }
        Defense(d) => d.valid(),
        Wheel(o) => o.valid(),
        World(e) => (-10.0..=10.0).contains(&e.gravity) && (0.0..=10.0).contains(&e.shot_speed),
        Stream(_, period, quota) if *period > 3600 || *quota > 9999 => false,
        Spawn(s) | Stream(s, _, _) => {
            let name = match &s.kind {
                SpawnKind::Item(k) | SpawnKind::Projectile(k) | SpawnKind::Bot(k) => k,
            };
            key(name)
                && target(s.owner)
                && (1..=super::BATCH_LIMIT).contains(&s.count)
                && s.replacements <= 9999
                && !matches!(s.side, Side::Team(n) if !super::valid_team(n))
                && point(s.position)
                && (0.0..=1000.0).contains(&s.spacing)
                && (0.0..=9999.0).contains(&s.damage)
                && (0.1..=10.0).contains(&s.size)
        }
        Ability { target: t, slot, scale, seconds, .. } => {
            target(*t)
                && *slot < 256
                && (0.0..=10.0).contains(scale)
                && seconds.is_none_or(|v| (0.0..=3600.0).contains(&v))
        }
        Refill { target: t, slot, .. } => target(*t) && slot.is_none_or(|i| i < 256),
        Power(t, i, _) => target(*t) && *i < 256,
        Effect(t, e) => {
            target(*t)
                && e.ticks <= 216_000
                && ((e.remove && e.key == "all")
                    || super::effects::STATUSES
                        .iter()
                        .any(|&(name, max)| e.key == name && (e.remove || (1..=max).contains(&e.stacks))))
        }
        Perk(t, p) => {
            target(*t) && key(&p.key) && (p.remove || (1..=crate::combat::perks::PERK_COPIES).contains(&p.copies))
        }
        Mutator(k, _) | Spin(k) => key(k),
        UnderdogDraw(t, k) => matches!(t, Target::One(_)) && target(*t) && key(k),
        WheelDamage { target: t, loan, .. } => {
            matches!(t, Target::One(_))
                && target(*t)
                && loan
                    .is_none_or(|[borrowed, debt]| (0.0..=60.0).contains(&borrowed) && (0.0..=borrowed).contains(&debt))
        }
        Remove(t) | Restore(t) | Behavior(t, _) | Turn(t) | ToSpawn(t) => target(*t),
        Clear { .. } | Reset => true,
    };
    if valid { Ok(()) } else { Err("Invalid value".into()) }
}
