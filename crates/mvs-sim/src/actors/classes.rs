//! The Blueprint classes of the spawned actors the sim registers, by family: a projectile (`ACTORS` entry with
//! `projectile`), an item (`item`), a world actor (the rest), a stage actor (`STAGE_ACTORS`).
//!
//! Generated from the registry's tables (every module registered) and grouped by
//! the module that registers each; a class's behaviour is a `match` arm in its module, its bind-time entry a row
//! of the [`crate::registry::Registry`] table. Kept by hand from here on: a class the port adds is added here.

/// A role mask crosses the shared property tree as f64. The low 53 bits
/// survive exactly even when every one of them is set.
#[cfg(feature = "custom-fighters")]
pub(crate) const ROLE_COUNT: u8 = 53;

/// One spelling for each local scripted actor slot, including zero.
#[cfg(feature = "custom-fighters")]
pub fn scripted_role(role: &str) -> Option<(&str, u8)> {
    let (kind, digits) = role.split_once(':')?;
    if !matches!(kind, "@shot" | "@body") || !matches!(digits.as_bytes(), [b'0'..=b'9'] | [b'1'..=b'9', b'0'..=b'9']) {
        return None;
    }
    let index = digits.parse::<u8>().ok()?;
    (index < ROLE_COUNT).then_some((kind, index))
}

/// Registry role, local slot and source package of a live scripted actor.
#[cfg(feature = "custom-fighters")]
pub fn scripted_class(class: &str) -> Option<(&str, u8, &str)> {
    let (role, package) = class.split_once('#')?;
    let (kind, index) = scripted_role(role)?;
    mvs_data::is_package_key(package).then_some((kind, index, package))
}

/// Only registry lookups use the short role. Live actors keep their creator's
/// qualified class through reflection, including when a peer defines the same role.
pub fn registered_role(class: &str) -> &str {
    #[cfg(feature = "custom-fighters")]
    if let Some((role, package)) = class.split_once('#')
        && mvs_data::is_package_key(package)
    {
        if matches!(role, "@throw" | "@heavy" | "@burst" | "@pickup" | "@wave" | "@satchel") {
            return role;
        }
        if let Some((kind, _)) = scripted_role(role) {
            return kind;
        }
    }
    class
}

/// A projectile class (an `ACTORS` entry with `projectile`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u16)]
pub enum ProjectileClass {
    // actors
    FireWallHazard,
    // items
    SelfActivateMeeseeksRun,
    ProjectileNeptrPie,
    ParentCarSpawnedActor,
    BatMobileSpawnedActorChild,
    BugsBunnyNeutralSafe,
    MysteryMachineSpawnedCar,
    // chars/shaggy
    ShaggySandwichProjectile,
    ShaggyRageSandwichProjectile,
    ShaggyAllyTeleportBurst,
    // chars/morty
    C019CookGrenade,
    C019CookGrenadeNoGrav,
    C019CookGrenadeSplit,
    C019BlasterChargeProjectile,
    C019SplitterProjectile,
    C019SplitterProjectileOnCooldown,
    C019HorizontalSplitterProjectile,
    C019SplitterFollowup,
    C019SplitterFollowupChild,
    C019WhipProjectile,
    // chars/iron-giant
    C017Bomb,
    WeaponModeMissile,
    C017SpitBolt,
    C017ThrownScrap,
    C017TenticalFastShot,
    C017PlasmaShot,
    /// No ACTORS entry: made by Iron Giant's own code (fireCannon, fireDisc).
    C017CannonShot,
    C017DiscShot,
    // chars/wonder-woman
    LassoProjectileFastV3,
    WonderWomanMeterBracerClash,
    // chars/harley
    HarleyDownAirProjectile,
    HarleySideAirProjectile2,
    // chars/superman
    SupermanIceBreathEducated,
    // chars/lebron
    BasketBallProjectile,
    BasketBallProjectileShot,
    BasketBallProjectilePass,
    BasketBallProjectileAllyPass,
    C016SassBubble,
    // chars/arya
    MarkTeleportProjectile,
    // chars/batman
    GrappleHookProjectileV2,
    GrappleHookProjectilePerk,
    // chars/creature
    CreatureSpit,
    Firebolt,
    FireboltChild,
    SeismicReactor,
    FireStormHazard,
    CreatureWreckingBall,
    TetherProjectile,
    SuperSaveTetherProjectile,
    // chars/black-adam
    C021ElectricChain,
    C021ElectricChainStarter,
    C021HomingProjectile,
    C021DoubleStrikeProjectile,
    // chars/bugs
    SupermanIceBreath,
    LingeringLoveProjectile,
    TunnelShockwave,
    BugsBunnySafe,
    BugsBunnySafeDrop,
    BugsBunnyRocketFProjectile,
    BugsBunnyRocketUpProjectile,
    PieProjectile,
    // chars/rick
    MeeseeksSpawnedActor,
    C020BlasterProjectileWeak,
    C020BlasterProjectileCharged,
    C020WeaponModeMissile,
    FartBombSpawnedActor,
    // chars/taz
    C015StewSpit,
    C015StewSpitAir,
    C015Trash,
    C015HealPickup,
    // chars/steven
    StevenTetherStunProjectile,
    StevenShieldProjectile,
    HealGrenade,
    StevenBubbleCharge,
    // chars/garnet
    GarnetMarker2,
    GarnetGauntletsProjectile,
    GarnetGauntletsProjectileAir,
    GarnetLightningBolt,
    // chars/finn
    FinnTreasure,
    FinnGemBoostUseProjectile,
    // chars/tom-and-jerry
    JerryCork,
    JerryRocket,
    TomAndJerryTennisBall,
    TomAndJerryTennisBallReflected,
    JerryKickedRocket,
    TomAimRocket1,
    FishingLure,
    DynamiteSpawnedActor,
    CantSplitDynamiteSpawnedActor,
    // chars/velma
    VelmaMarkProjectile,
    VelmaAimProjectile,
    VelmamSassFollowUpProjectile,
    VelmaBookProjectile,
    VelmaSPAIRCameraFlash,
    VelmaAirSideSpBookBlast,
    VelmaSassBubblev2,
    // chars/marvin
    C018CannonBlast,
    C018BubbleProj,
    C018BubblePop,
    C018UpBlasterProj,
    C018UpBlasterProjAir,
    C018ComboBlasterProjVersion2,
    C018Flag,
    C018AirFlag,
    C018SwapProjectile,
    C018PerkCannonBlast,
    // chars/stripe
    C023BSpawnedGunShot,
    C023BSawBladeEdgeTrace,
    C023BSawBladeEdgeTraceStartOnGround,
    C023BSawBladeFromAllyEdgeTrace,
    BoomBoxSpawnedActor,
    // chars/gizmo
    C023ACarSpawnedActor,
    C023AArrowProjectile,
    C023AMusicPickup,
    C023AMusicProjectile,
    C023APianoNote,
    C023APopCorn,
    /// Dynamic classes have package-local names and no native registry row.
    #[cfg(feature = "custom-fighters")]
    Authored,
    #[cfg(feature = "custom-fighters")]
    HealingThrow,
    #[cfg(feature = "custom-fighters")]
    HeavyHealingThrow,
    #[cfg(feature = "custom-fighters")]
    ChargeBurst,
    #[cfg(feature = "custom-fighters")]
    ScriptedShot,
}

impl ProjectileClass {
    /// Every registered class, in the order of the variants.
    pub const ALL: [ProjectileClass; 117 + 4 * cfg!(feature = "custom-fighters") as usize] = [
        ProjectileClass::FireWallHazard,
        ProjectileClass::SelfActivateMeeseeksRun,
        ProjectileClass::ProjectileNeptrPie,
        ProjectileClass::ParentCarSpawnedActor,
        ProjectileClass::BatMobileSpawnedActorChild,
        ProjectileClass::BugsBunnyNeutralSafe,
        ProjectileClass::MysteryMachineSpawnedCar,
        ProjectileClass::ShaggySandwichProjectile,
        ProjectileClass::ShaggyRageSandwichProjectile,
        ProjectileClass::ShaggyAllyTeleportBurst,
        ProjectileClass::C019CookGrenade,
        ProjectileClass::C019CookGrenadeNoGrav,
        ProjectileClass::C019CookGrenadeSplit,
        ProjectileClass::C019BlasterChargeProjectile,
        ProjectileClass::C019SplitterProjectile,
        ProjectileClass::C019SplitterProjectileOnCooldown,
        ProjectileClass::C019HorizontalSplitterProjectile,
        ProjectileClass::C019SplitterFollowup,
        ProjectileClass::C019SplitterFollowupChild,
        ProjectileClass::C019WhipProjectile,
        ProjectileClass::C017Bomb,
        ProjectileClass::WeaponModeMissile,
        ProjectileClass::C017SpitBolt,
        ProjectileClass::C017ThrownScrap,
        ProjectileClass::C017TenticalFastShot,
        ProjectileClass::C017PlasmaShot,
        ProjectileClass::C017CannonShot,
        ProjectileClass::C017DiscShot,
        ProjectileClass::LassoProjectileFastV3,
        ProjectileClass::WonderWomanMeterBracerClash,
        ProjectileClass::HarleyDownAirProjectile,
        ProjectileClass::HarleySideAirProjectile2,
        ProjectileClass::SupermanIceBreathEducated,
        ProjectileClass::BasketBallProjectile,
        ProjectileClass::BasketBallProjectileShot,
        ProjectileClass::BasketBallProjectilePass,
        ProjectileClass::BasketBallProjectileAllyPass,
        ProjectileClass::C016SassBubble,
        ProjectileClass::MarkTeleportProjectile,
        ProjectileClass::GrappleHookProjectileV2,
        ProjectileClass::GrappleHookProjectilePerk,
        ProjectileClass::CreatureSpit,
        ProjectileClass::Firebolt,
        ProjectileClass::FireboltChild,
        ProjectileClass::SeismicReactor,
        ProjectileClass::FireStormHazard,
        ProjectileClass::CreatureWreckingBall,
        ProjectileClass::TetherProjectile,
        ProjectileClass::SuperSaveTetherProjectile,
        ProjectileClass::C021ElectricChain,
        ProjectileClass::C021ElectricChainStarter,
        ProjectileClass::C021HomingProjectile,
        ProjectileClass::C021DoubleStrikeProjectile,
        ProjectileClass::SupermanIceBreath,
        ProjectileClass::LingeringLoveProjectile,
        ProjectileClass::TunnelShockwave,
        ProjectileClass::BugsBunnySafe,
        ProjectileClass::BugsBunnySafeDrop,
        ProjectileClass::BugsBunnyRocketFProjectile,
        ProjectileClass::BugsBunnyRocketUpProjectile,
        ProjectileClass::PieProjectile,
        ProjectileClass::MeeseeksSpawnedActor,
        ProjectileClass::C020BlasterProjectileWeak,
        ProjectileClass::C020BlasterProjectileCharged,
        ProjectileClass::C020WeaponModeMissile,
        ProjectileClass::FartBombSpawnedActor,
        ProjectileClass::C015StewSpit,
        ProjectileClass::C015StewSpitAir,
        ProjectileClass::C015Trash,
        ProjectileClass::C015HealPickup,
        ProjectileClass::StevenTetherStunProjectile,
        ProjectileClass::StevenShieldProjectile,
        ProjectileClass::HealGrenade,
        ProjectileClass::StevenBubbleCharge,
        ProjectileClass::GarnetMarker2,
        ProjectileClass::GarnetGauntletsProjectile,
        ProjectileClass::GarnetGauntletsProjectileAir,
        ProjectileClass::GarnetLightningBolt,
        ProjectileClass::FinnTreasure,
        ProjectileClass::FinnGemBoostUseProjectile,
        ProjectileClass::JerryCork,
        ProjectileClass::JerryRocket,
        ProjectileClass::TomAndJerryTennisBall,
        ProjectileClass::TomAndJerryTennisBallReflected,
        ProjectileClass::JerryKickedRocket,
        ProjectileClass::TomAimRocket1,
        ProjectileClass::FishingLure,
        ProjectileClass::DynamiteSpawnedActor,
        ProjectileClass::CantSplitDynamiteSpawnedActor,
        ProjectileClass::VelmaMarkProjectile,
        ProjectileClass::VelmaAimProjectile,
        ProjectileClass::VelmamSassFollowUpProjectile,
        ProjectileClass::VelmaBookProjectile,
        ProjectileClass::VelmaSPAIRCameraFlash,
        ProjectileClass::VelmaAirSideSpBookBlast,
        ProjectileClass::VelmaSassBubblev2,
        ProjectileClass::C018CannonBlast,
        ProjectileClass::C018BubbleProj,
        ProjectileClass::C018BubblePop,
        ProjectileClass::C018UpBlasterProj,
        ProjectileClass::C018UpBlasterProjAir,
        ProjectileClass::C018ComboBlasterProjVersion2,
        ProjectileClass::C018Flag,
        ProjectileClass::C018AirFlag,
        ProjectileClass::C018SwapProjectile,
        ProjectileClass::C018PerkCannonBlast,
        ProjectileClass::C023BSpawnedGunShot,
        ProjectileClass::C023BSawBladeEdgeTrace,
        ProjectileClass::C023BSawBladeEdgeTraceStartOnGround,
        ProjectileClass::C023BSawBladeFromAllyEdgeTrace,
        ProjectileClass::BoomBoxSpawnedActor,
        ProjectileClass::C023ACarSpawnedActor,
        ProjectileClass::C023AArrowProjectile,
        ProjectileClass::C023AMusicPickup,
        ProjectileClass::C023AMusicProjectile,
        ProjectileClass::C023APianoNote,
        ProjectileClass::C023APopCorn,
        #[cfg(feature = "custom-fighters")]
        ProjectileClass::HealingThrow,
        #[cfg(feature = "custom-fighters")]
        ProjectileClass::HeavyHealingThrow,
        #[cfg(feature = "custom-fighters")]
        ProjectileClass::ChargeBurst,
        #[cfg(feature = "custom-fighters")]
        ProjectileClass::ScriptedShot,
    ];

    /// The Blueprint class name.
    pub const fn name(self) -> &'static str {
        match self {
            #[cfg(feature = "custom-fighters")]
            ProjectileClass::Authored => "@actor",
            ProjectileClass::FireWallHazard => "FireWallHazard_C",
            ProjectileClass::SelfActivateMeeseeksRun => "SelfActivate_Meeseeks_Run_C",
            ProjectileClass::ProjectileNeptrPie => "Projectile_Neptr_Pie_C",
            ProjectileClass::ParentCarSpawnedActor => "Parent_Car_SpawnedActor_C",
            ProjectileClass::BatMobileSpawnedActorChild => "BatMobile_SpawnedActor_Child_C",
            ProjectileClass::BugsBunnyNeutralSafe => "BugsBunnyNeutralSafe_C",
            ProjectileClass::MysteryMachineSpawnedCar => "MysteryMachine_SpawnedCar_C",
            ProjectileClass::ShaggySandwichProjectile => "ShaggySandwichProjectile_C",
            ProjectileClass::ShaggyRageSandwichProjectile => "ShaggyRageSandwichProjectile_C",
            ProjectileClass::ShaggyAllyTeleportBurst => "Shaggy_AllyTeleportBurst_C",
            ProjectileClass::C019CookGrenade => "C019_CookGrenade_C",
            ProjectileClass::C019CookGrenadeNoGrav => "C019_CookGrenade_NoGrav_C",
            ProjectileClass::C019CookGrenadeSplit => "c019_CookGrenade_Split_C",
            ProjectileClass::C019BlasterChargeProjectile => "C019BlasterChargeProjectile_C",
            ProjectileClass::C019SplitterProjectile => "C019_SplitterProjectile_C",
            ProjectileClass::C019SplitterProjectileOnCooldown => "C019_SplitterProjectile_OnCooldown_C",
            ProjectileClass::C019HorizontalSplitterProjectile => "c019_HorizontalSplitterProjectile_C",
            ProjectileClass::C019SplitterFollowup => "C019_SplitterFollowup_C",
            ProjectileClass::C019SplitterFollowupChild => "c019_SplitterFollowup_Child_C",
            ProjectileClass::C019WhipProjectile => "C019_WhipProjectile_C",
            ProjectileClass::C017Bomb => "C017_Bomb_C",
            ProjectileClass::WeaponModeMissile => "WeaponModeMissile_C",
            ProjectileClass::C017SpitBolt => "C017_Spit_Bolt_C",
            ProjectileClass::C017ThrownScrap => "C017_ThrownScrap_C",
            ProjectileClass::C017TenticalFastShot => "C017_TenticalFastShot_C",
            ProjectileClass::C017PlasmaShot => "C017_Plasma_Shot_C",
            ProjectileClass::C017CannonShot => "C017_CannonShot_C",
            ProjectileClass::C017DiscShot => "C017_DiscShot_C",
            ProjectileClass::LassoProjectileFastV3 => "LassoProjectileFastV3_C",
            ProjectileClass::WonderWomanMeterBracerClash => "WonderWoman_MeterBracerClash_C",
            ProjectileClass::HarleyDownAirProjectile => "HarleyDownAirProjectile_C",
            ProjectileClass::HarleySideAirProjectile2 => "HarleySideAirProjectile2_C",
            ProjectileClass::SupermanIceBreathEducated => "Superman_IceBreathEducated_C",
            ProjectileClass::BasketBallProjectile => "BasketBallProjectile_C",
            ProjectileClass::BasketBallProjectileShot => "BasketBallProjectile_Shot_C",
            ProjectileClass::BasketBallProjectilePass => "BasketBallProjectile_Pass_C",
            ProjectileClass::BasketBallProjectileAllyPass => "BasketBallProjectile_AllyPass_C",
            ProjectileClass::C016SassBubble => "C016_SassBubble_C",
            ProjectileClass::MarkTeleportProjectile => "MarkTeleportProjectile_C",
            ProjectileClass::GrappleHookProjectileV2 => "GrappleHookProjectileV2_C",
            ProjectileClass::GrappleHookProjectilePerk => "GrappleHookProjectile_Perk_C",
            ProjectileClass::CreatureSpit => "CreatureSpit_C",
            ProjectileClass::Firebolt => "Firebolt_C",
            ProjectileClass::FireboltChild => "Firebolt_Child_C",
            ProjectileClass::SeismicReactor => "SeismicReactor_C",
            ProjectileClass::FireStormHazard => "FireStormHazard_C",
            ProjectileClass::CreatureWreckingBall => "Creature_WreckingBall_C",
            ProjectileClass::TetherProjectile => "TetherProjectile_C",
            ProjectileClass::SuperSaveTetherProjectile => "SuperSaveTetherProjectile_C",
            ProjectileClass::C021ElectricChain => "C021_ElectricChain_C",
            ProjectileClass::C021ElectricChainStarter => "C021_ElectricChain_Starter_C",
            ProjectileClass::C021HomingProjectile => "C021_Homing_Projectile_C",
            ProjectileClass::C021DoubleStrikeProjectile => "C021_DoubleStrikeProjectile_C",
            ProjectileClass::SupermanIceBreath => "Superman_IceBreath_C",
            ProjectileClass::LingeringLoveProjectile => "LingeringLoveProjectile_C",
            ProjectileClass::TunnelShockwave => "TunnelShockwave_C",
            ProjectileClass::BugsBunnySafe => "BugsBunnySafe_C",
            ProjectileClass::BugsBunnySafeDrop => "BugsBunny_SafeDrop_C",
            ProjectileClass::BugsBunnyRocketFProjectile => "BugsBunnyRocketFProjectile_C",
            ProjectileClass::BugsBunnyRocketUpProjectile => "BugsBunnyRocketUpProjectile_C",
            ProjectileClass::PieProjectile => "PieProjectile_C",
            ProjectileClass::MeeseeksSpawnedActor => "Meeseeks_SpawnedActor_C",
            ProjectileClass::C020BlasterProjectileWeak => "C020_BlasterProjectileWeak_C",
            ProjectileClass::C020BlasterProjectileCharged => "C020_BlasterProjectileCharged_C",
            ProjectileClass::C020WeaponModeMissile => "c020_WeaponModeMissile_C",
            ProjectileClass::FartBombSpawnedActor => "FartBomb_SpawnedActor_C",
            ProjectileClass::C015StewSpit => "C015StewSpit_C",
            ProjectileClass::C015StewSpitAir => "C015StewSpitAir_C",
            ProjectileClass::C015Trash => "C015Trash_C",
            ProjectileClass::C015HealPickup => "C015_HealPickup_C",
            ProjectileClass::StevenTetherStunProjectile => "StevenTetherStunProjectile_C",
            ProjectileClass::StevenShieldProjectile => "StevenShieldProjectile_C",
            ProjectileClass::HealGrenade => "HealGrenade_C",
            ProjectileClass::StevenBubbleCharge => "Steven_BubbleCharge_C",
            ProjectileClass::GarnetMarker2 => "GarnetMarker2_C",
            ProjectileClass::GarnetGauntletsProjectile => "GarnetGauntletsProjectile_C",
            ProjectileClass::GarnetGauntletsProjectileAir => "GarnetGauntletsProjectileAir_C",
            ProjectileClass::GarnetLightningBolt => "GarnetLightningBolt_C",
            ProjectileClass::FinnTreasure => "FinnTreasure_C",
            ProjectileClass::FinnGemBoostUseProjectile => "FinnGemBoostUseProjectile_C",
            ProjectileClass::JerryCork => "JerryCork_C",
            ProjectileClass::JerryRocket => "JerryRocket_C",
            ProjectileClass::TomAndJerryTennisBall => "Tom_and_Jerry_TennisBall_C",
            ProjectileClass::TomAndJerryTennisBallReflected => "Tom_and_Jerry_TennisBall_Reflected_C",
            ProjectileClass::JerryKickedRocket => "JerryKickedRocket_C",
            ProjectileClass::TomAimRocket1 => "TomAimRocket1_C",
            ProjectileClass::FishingLure => "FishingLure_C",
            ProjectileClass::DynamiteSpawnedActor => "Dynamite_SpawnedActor_C",
            ProjectileClass::CantSplitDynamiteSpawnedActor => "CantSplitDynamite_SpawnedActor_C",
            ProjectileClass::VelmaMarkProjectile => "VelmaMarkProjectile_C",
            ProjectileClass::VelmaAimProjectile => "VelmaAimProjectile_C",
            ProjectileClass::VelmamSassFollowUpProjectile => "VelmamSassFollowUpProjectile_C",
            ProjectileClass::VelmaBookProjectile => "VelmaBookProjectile_C",
            ProjectileClass::VelmaSPAIRCameraFlash => "Velma_SPAIR_CameraFlash_C",
            ProjectileClass::VelmaAirSideSpBookBlast => "Velma_AirSideSp_BookBlast_C",
            ProjectileClass::VelmaSassBubblev2 => "Velma_SassBubblev2_C",
            ProjectileClass::C018CannonBlast => "C018CannonBlast_C",
            ProjectileClass::C018BubbleProj => "C018BubbleProj_C",
            ProjectileClass::C018BubblePop => "C018BubblePop_C",
            ProjectileClass::C018UpBlasterProj => "C018UpBlasterProj_C",
            ProjectileClass::C018UpBlasterProjAir => "C018UpBlasterProjAir_C",
            ProjectileClass::C018ComboBlasterProjVersion2 => "C018ComboBlasterProjVersion2_C",
            ProjectileClass::C018Flag => "C018Flag_C",
            ProjectileClass::C018AirFlag => "C018AirFlag_C",
            ProjectileClass::C018SwapProjectile => "C018SwapProjectile_C",
            ProjectileClass::C018PerkCannonBlast => "C018PerkCannonBlast_C",
            ProjectileClass::C023BSpawnedGunShot => "C023B_SpawnedGunShot_C",
            ProjectileClass::C023BSawBladeEdgeTrace => "C023B_SawBlade_EdgeTrace_C",
            ProjectileClass::C023BSawBladeEdgeTraceStartOnGround => "C023B_SawBlade_EdgeTrace_StartOnGround_C",
            ProjectileClass::C023BSawBladeFromAllyEdgeTrace => "C023B_SawBlade_FromAlly_EdgeTrace_C",
            ProjectileClass::BoomBoxSpawnedActor => "BoomBox_SpawnedActor_C",
            ProjectileClass::C023ACarSpawnedActor => "C023A_Car_SpawnedActor_C",
            ProjectileClass::C023AArrowProjectile => "C023A_Arrow_Projectile_C",
            ProjectileClass::C023AMusicPickup => "C023A_MusicPickup_C",
            ProjectileClass::C023AMusicProjectile => "C023A_Music_Projectile_C",
            ProjectileClass::C023APianoNote => "C023A_PianoNote_C",
            #[cfg(feature = "custom-fighters")]
            ProjectileClass::HealingThrow => "@throw",
            #[cfg(feature = "custom-fighters")]
            ProjectileClass::HeavyHealingThrow => "@heavy",
            #[cfg(feature = "custom-fighters")]
            ProjectileClass::ChargeBurst => "@burst",
            #[cfg(feature = "custom-fighters")]
            ProjectileClass::ScriptedShot => "@shot",
            ProjectileClass::C023APopCorn => "C023A_PopCorn_C",
        }
    }
}

impl crate::state::StateHash for ProjectileClass {
    fn hash_state(&self, h: &mut crate::state::StateHasher) {
        h.write_u32(*self as u32);
    }
}

/// An item class (an `ACTORS` entry with `item`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u16)]
pub enum ItemClass {
    // combat
    IceBlockItem,
    // core/world
    ItemSandwich,
    // items
    ItemDynamite,
    ItemHelper,
    ItemMeeseek,
    ItemBouncePad,
    ItemProximityMine,
    ItemSnowball,
    ItemSuperSnowball,
    ItemCarWheel,
    ItemRock,
    ItemPie,
    ItemDrumStick,
    ItemSmallHeal,
    ItemArmorToken,
    ItemMystery,
    ItemSafe,
    ItemMedHeal,
    ItemLargeHeal,
    NeutralAnvil,
    // stages/the-court
    ItemBasketball,
    // chars/iron-giant
    ItemC017Scrap,
    ItemC017Art,
    // chars/batman
    ItemBatarangV2,
    // chars/creature
    Fastball,
    // chars/taz
    C015Anvil,
    // chars/finn
    FinnDashThrownTarget,
    // chars/stripe
    C023BDroppedBomb,
    #[cfg(feature = "custom-fighters")]
    Authored,
}

impl ItemClass {
    /// Every class, in the order of the variants.
    pub const ALL: [ItemClass; 28 + cfg!(feature = "custom-fighters") as usize] = [
        ItemClass::IceBlockItem,
        ItemClass::ItemSandwich,
        ItemClass::ItemDynamite,
        ItemClass::ItemHelper,
        ItemClass::ItemMeeseek,
        ItemClass::ItemBouncePad,
        ItemClass::ItemProximityMine,
        ItemClass::ItemSnowball,
        ItemClass::ItemSuperSnowball,
        ItemClass::ItemCarWheel,
        ItemClass::ItemRock,
        ItemClass::ItemPie,
        ItemClass::ItemDrumStick,
        ItemClass::ItemSmallHeal,
        ItemClass::ItemArmorToken,
        ItemClass::ItemMystery,
        ItemClass::ItemSafe,
        ItemClass::ItemMedHeal,
        ItemClass::ItemLargeHeal,
        ItemClass::NeutralAnvil,
        ItemClass::ItemBasketball,
        ItemClass::ItemC017Scrap,
        ItemClass::ItemC017Art,
        ItemClass::ItemBatarangV2,
        ItemClass::Fastball,
        ItemClass::C015Anvil,
        ItemClass::FinnDashThrownTarget,
        ItemClass::C023BDroppedBomb,
        #[cfg(feature = "custom-fighters")]
        ItemClass::Authored,
    ];

    /// The Blueprint class name.
    pub const fn name(self) -> &'static str {
        match self {
            ItemClass::IceBlockItem => "IceBlockItem_C",
            ItemClass::ItemSandwich => "Item_Sandwich_C",
            ItemClass::ItemDynamite => "Item_Dynamite_C",
            ItemClass::ItemHelper => "Item_Helper_C",
            ItemClass::ItemMeeseek => "Item_Meeseek_C",
            ItemClass::ItemBouncePad => "Item_BouncePad_C",
            ItemClass::ItemProximityMine => "Item_ProximityMine_C",
            ItemClass::ItemSnowball => "Item_Snowball_C",
            ItemClass::ItemSuperSnowball => "Item_SuperSnowball_C",
            ItemClass::ItemCarWheel => "Item_CarWheel_C",
            ItemClass::ItemRock => "Item_Rock_C",
            ItemClass::ItemPie => "Item_Pie_C",
            ItemClass::ItemDrumStick => "Item_DrumStick_C",
            ItemClass::ItemSmallHeal => "Item_SmallHeal_C",
            ItemClass::ItemArmorToken => "Item_ArmorToken_C",
            ItemClass::ItemMystery => "Item_Mystery_C",
            ItemClass::ItemSafe => "Item_Safe_C",
            ItemClass::ItemMedHeal => "Item_MedHeal_C",
            ItemClass::ItemLargeHeal => "Item_LargeHeal_C",
            ItemClass::NeutralAnvil => "NeutralAnvil_C",
            ItemClass::ItemBasketball => "Item_Basketball_C",
            ItemClass::ItemC017Scrap => "Item_C017_Scrap_C",
            ItemClass::ItemC017Art => "Item_C017_Art_C",
            ItemClass::ItemBatarangV2 => "Item_BatarangV2_C",
            ItemClass::Fastball => "Fastball_C",
            ItemClass::C015Anvil => "C015Anvil_C",
            ItemClass::FinnDashThrownTarget => "FinnDashThrownTarget_C",
            #[cfg(feature = "custom-fighters")]
            ItemClass::Authored => "@package.item",
            ItemClass::C023BDroppedBomb => "C023B_DroppedBomb_C",
        }
    }
}

impl crate::state::StateHash for ItemClass {
    fn hash_state(&self, h: &mut crate::state::StateHasher) {
        h.write_u32(*self as u32);
    }
}

/// A world actor class (an `ACTORS` entry with neither).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u16)]
pub enum WorldActorClass {
    // actors
    SmokeGrenade,
    SmokeGrenadeOcclusionBP,
    // items
    ItemHelperBananaGuard,
    ItemHelperNepter,
    BouncePadSpawnedActor,
    // chars/shaggy
    ShaggyShockwaveActor,
    ScoobySnackBox,
    // chars/morty
    C019ScrubShield,
    // chars/iron-giant
    C017AntenaBolts,
    C017CannonBall,
    C017CannonAim,
    C017ShockwaveActor,
    C017DownThrusterAttack,
    C017PilotReticle,
    C017AllyTurretBomb,
    C017CannonShotAim,
    C017EnergyDiscAimer,
    C017PlasmaAimer,
    C017CannonExplotion,
    SpawnedPlatformC017Wall,
    // chars/wonder-woman
    WWEvadeProjectileBlock,
    WWShieldActor,
    WWShieldActorUSpecial,
    WWBracerShield,
    // chars/harley
    HarleyBomb,
    HarleyJackInTheBox,
    // chars/superman
    SupermanFlightHit,
    SupermanGrabListener,
    SupermanGroundLazer,
    SupermanGroundLazerAir,
    SupermanGroundLazerDamage,
    SupermanIceBreathStream,
    SupermanAimPunch,
    // chars/lebron
    C016ProjectileBarrier,
    DashToBasketball,
    C016AimPunchSlam,
    C016DunkShockwave,
    // chars/arya
    AryaDisguiseShock,
    AryaKillPie,
    // chars/black-adam
    C021ForceField,
    C021ForceFieldPerk,
    C021GrabHit,
    C021Bolt,
    C021EarthSmashIn,
    // chars/bugs
    BugsBunnyTunnelParent,
    BuffTunnelingOnJumpPressed,
    ItemDispenserBugs,
    // chars/rick
    MeeSeeksAirFlap,
    PolymorphGrenade,
    AutoTeleportPortal,
    VisualOnlyPortal,
    ExitPortalParent,
    C020PortalAimer,
    // chars/taz
    C015Dogpile,
    // chars/steven
    StevenCollisionBlock,
    StevenShieldActor,
    StevenShieldActorUp,
    StevenShieldActorUSpecialPlatform,
    HealOverTimeZoneBP,
    // chars/garnet
    GarnetShockwaveHitBox,
    GarnetShockwaveHitBoxLeft,
    GarnetShockwaveHitBoxRight,
    GarnetElectricZone,
    // chars/finn
    FinnDashAimerExperiment,
    FinnGemBoostBlast,
    FinnShop,
    BMOFallowActor,
    FinnKickListener,
    FinnHighFiveListener,
    FinnHighFiveShockwave,
    FinnShockwaveActor,
    // chars/jake
    JakeStretch,
    JakeHouseActor,
    JakeHorseActor3,
    JakeHorsePlatform,
    JakeEatAllyAim,
    JakeSpitAllyHitBox,
    ProjectileAimerSpitJake,
    JakeSpitCharacterHitBox,
    JakeAimer,
    JakeAimPunchEatListener,
    // chars/tom-and-jerry
    TomAndJerryNoJerrySlingShotAim,
    JerrySpawnedActor,
    JerrySpawnedActorTempInvincibility,
    TomAndJerrySlingShotAim02,
    MouseTrapSpawnedActor,
    // chars/velma
    SpawnedPlatformParent,
    VelmaProjectileShieldActor,
    VelmaEvidence,
    VelmaEvidenceNoGrav,
    VelmaJenkinsPin,
    VelmaHealBeam,
    VelmaChildBeam,
    VelmaCarryRunActor,
    VelmaVialAttack,
    SlowtoStunGrenade,
    // chars/marvin
    C018Platform,
    C018RocketExplosion,
    C018DisintegrationRay,
    C018DisintegrationRayDown,
    C018PerkPlatform,
    C018PerkRocketExplosion,
    // chars/stripe
    C023BAllySaw,
    C023BDashListener,
    // chars/gizmo
    ProjectileBarrier,
    C023AProjectileBarrier,
    #[cfg(feature = "custom-fighters")]
    GroundWave,
    #[cfg(feature = "custom-fighters")]
    HealingPickup,
    #[cfg(feature = "custom-fighters")]
    ScriptedBody,
    #[cfg(feature = "custom-fighters")]
    Satchel,
}

impl WorldActorClass {
    /// Every class, in the order of the variants.
    pub const ALL: [WorldActorClass; 106 + 4 * cfg!(feature = "custom-fighters") as usize] = [
        WorldActorClass::SmokeGrenade,
        WorldActorClass::SmokeGrenadeOcclusionBP,
        WorldActorClass::ItemHelperBananaGuard,
        WorldActorClass::ItemHelperNepter,
        WorldActorClass::BouncePadSpawnedActor,
        WorldActorClass::ShaggyShockwaveActor,
        WorldActorClass::ScoobySnackBox,
        WorldActorClass::C019ScrubShield,
        WorldActorClass::C017AntenaBolts,
        WorldActorClass::C017CannonBall,
        WorldActorClass::C017CannonAim,
        WorldActorClass::C017ShockwaveActor,
        WorldActorClass::C017DownThrusterAttack,
        WorldActorClass::C017PilotReticle,
        WorldActorClass::C017AllyTurretBomb,
        WorldActorClass::C017CannonShotAim,
        WorldActorClass::C017EnergyDiscAimer,
        WorldActorClass::C017PlasmaAimer,
        WorldActorClass::C017CannonExplotion,
        WorldActorClass::SpawnedPlatformC017Wall,
        WorldActorClass::WWEvadeProjectileBlock,
        WorldActorClass::WWShieldActor,
        WorldActorClass::WWShieldActorUSpecial,
        WorldActorClass::WWBracerShield,
        WorldActorClass::HarleyBomb,
        WorldActorClass::HarleyJackInTheBox,
        WorldActorClass::SupermanFlightHit,
        WorldActorClass::SupermanGrabListener,
        WorldActorClass::SupermanGroundLazer,
        WorldActorClass::SupermanGroundLazerAir,
        WorldActorClass::SupermanGroundLazerDamage,
        WorldActorClass::SupermanIceBreathStream,
        WorldActorClass::SupermanAimPunch,
        WorldActorClass::C016ProjectileBarrier,
        WorldActorClass::DashToBasketball,
        WorldActorClass::C016AimPunchSlam,
        WorldActorClass::C016DunkShockwave,
        WorldActorClass::AryaDisguiseShock,
        WorldActorClass::AryaKillPie,
        WorldActorClass::C021ForceField,
        WorldActorClass::C021ForceFieldPerk,
        WorldActorClass::C021GrabHit,
        WorldActorClass::C021Bolt,
        WorldActorClass::C021EarthSmashIn,
        WorldActorClass::BugsBunnyTunnelParent,
        WorldActorClass::BuffTunnelingOnJumpPressed,
        WorldActorClass::ItemDispenserBugs,
        WorldActorClass::MeeSeeksAirFlap,
        WorldActorClass::PolymorphGrenade,
        WorldActorClass::AutoTeleportPortal,
        WorldActorClass::VisualOnlyPortal,
        WorldActorClass::ExitPortalParent,
        WorldActorClass::C020PortalAimer,
        WorldActorClass::C015Dogpile,
        WorldActorClass::StevenCollisionBlock,
        WorldActorClass::StevenShieldActor,
        WorldActorClass::StevenShieldActorUp,
        WorldActorClass::StevenShieldActorUSpecialPlatform,
        WorldActorClass::HealOverTimeZoneBP,
        WorldActorClass::GarnetShockwaveHitBox,
        WorldActorClass::GarnetShockwaveHitBoxLeft,
        WorldActorClass::GarnetShockwaveHitBoxRight,
        WorldActorClass::GarnetElectricZone,
        WorldActorClass::FinnDashAimerExperiment,
        WorldActorClass::FinnGemBoostBlast,
        WorldActorClass::FinnShop,
        WorldActorClass::BMOFallowActor,
        WorldActorClass::FinnKickListener,
        WorldActorClass::FinnHighFiveListener,
        WorldActorClass::FinnHighFiveShockwave,
        WorldActorClass::FinnShockwaveActor,
        WorldActorClass::JakeStretch,
        WorldActorClass::JakeHouseActor,
        WorldActorClass::JakeHorseActor3,
        WorldActorClass::JakeHorsePlatform,
        WorldActorClass::JakeEatAllyAim,
        WorldActorClass::JakeSpitAllyHitBox,
        WorldActorClass::ProjectileAimerSpitJake,
        WorldActorClass::JakeSpitCharacterHitBox,
        WorldActorClass::JakeAimer,
        WorldActorClass::JakeAimPunchEatListener,
        WorldActorClass::TomAndJerryNoJerrySlingShotAim,
        WorldActorClass::JerrySpawnedActor,
        WorldActorClass::JerrySpawnedActorTempInvincibility,
        WorldActorClass::TomAndJerrySlingShotAim02,
        WorldActorClass::MouseTrapSpawnedActor,
        WorldActorClass::SpawnedPlatformParent,
        WorldActorClass::VelmaProjectileShieldActor,
        WorldActorClass::VelmaEvidence,
        WorldActorClass::VelmaEvidenceNoGrav,
        WorldActorClass::VelmaJenkinsPin,
        WorldActorClass::VelmaHealBeam,
        WorldActorClass::VelmaChildBeam,
        WorldActorClass::VelmaCarryRunActor,
        WorldActorClass::VelmaVialAttack,
        WorldActorClass::SlowtoStunGrenade,
        WorldActorClass::C018Platform,
        WorldActorClass::C018RocketExplosion,
        WorldActorClass::C018DisintegrationRay,
        WorldActorClass::C018DisintegrationRayDown,
        WorldActorClass::C018PerkPlatform,
        WorldActorClass::C018PerkRocketExplosion,
        WorldActorClass::C023BAllySaw,
        WorldActorClass::C023BDashListener,
        WorldActorClass::ProjectileBarrier,
        WorldActorClass::C023AProjectileBarrier,
        #[cfg(feature = "custom-fighters")]
        WorldActorClass::GroundWave,
        #[cfg(feature = "custom-fighters")]
        WorldActorClass::HealingPickup,
        #[cfg(feature = "custom-fighters")]
        WorldActorClass::ScriptedBody,
        #[cfg(feature = "custom-fighters")]
        WorldActorClass::Satchel,
    ];

    /// The Blueprint class name.
    pub const fn name(self) -> &'static str {
        match self {
            WorldActorClass::SmokeGrenade => "SmokeGrenade_C",
            WorldActorClass::SmokeGrenadeOcclusionBP => "SmokeGrenadeOcclusionBP_C",
            WorldActorClass::ItemHelperBananaGuard => "ItemHelper_BananaGuard_C",
            WorldActorClass::ItemHelperNepter => "ItemHelper_Nepter_C",
            WorldActorClass::BouncePadSpawnedActor => "BouncePad_SpawnedActor_C",
            WorldActorClass::ShaggyShockwaveActor => "ShaggyShockwaveActor_C",
            WorldActorClass::ScoobySnackBox => "ScoobySnackBox_C",
            WorldActorClass::C019ScrubShield => "C019ScrubShield_C",
            WorldActorClass::C017AntenaBolts => "C017_AntenaBolts_C",
            WorldActorClass::C017CannonBall => "C017_CannonBall_C",
            WorldActorClass::C017CannonAim => "C017_CannonAim_C",
            WorldActorClass::C017ShockwaveActor => "C017_ShockwaveActor_C",
            WorldActorClass::C017DownThrusterAttack => "C017_DownThrusterAttack_C",
            WorldActorClass::C017PilotReticle => "C017_Pilot_Reticle_C",
            WorldActorClass::C017AllyTurretBomb => "C017_Ally_Turret_Bomb_C",
            WorldActorClass::C017CannonShotAim => "C017_CannonShotAim_C",
            WorldActorClass::C017EnergyDiscAimer => "C017_EnergyDiscAimer_C",
            WorldActorClass::C017PlasmaAimer => "C017_PlasmaAimer_C",
            WorldActorClass::C017CannonExplotion => "C017_CannonExplotion_C",
            WorldActorClass::SpawnedPlatformC017Wall => "SpawnedPlatform_C017_Wall_C",
            WorldActorClass::WWEvadeProjectileBlock => "WW_EvadeProjectileBlock_C",
            WorldActorClass::WWShieldActor => "WW_ShieldActor_C",
            WorldActorClass::WWShieldActorUSpecial => "WW_ShieldActor_U_Special_C",
            WorldActorClass::WWBracerShield => "WW_BracerShield_C",
            WorldActorClass::HarleyBomb => "HarleyBomb_C",
            WorldActorClass::HarleyJackInTheBox => "HarleyJackInTheBox_C",
            WorldActorClass::SupermanFlightHit => "SupermanFlightHit_C",
            WorldActorClass::SupermanGrabListener => "SupermanGrabListener_C",
            WorldActorClass::SupermanGroundLazer => "SupermanGroundLazer_C",
            WorldActorClass::SupermanGroundLazerAir => "SupermanGroundLazerAir_C",
            WorldActorClass::SupermanGroundLazerDamage => "SupermanGroundLazerDamage_C",
            WorldActorClass::SupermanIceBreathStream => "Superman_IceBreath_Stream_C",
            WorldActorClass::SupermanAimPunch => "SupermanAimPunch_C",
            WorldActorClass::C016ProjectileBarrier => "C016ProjectileBarrier_C",
            WorldActorClass::DashToBasketball => "DashToBasketball_C",
            WorldActorClass::C016AimPunchSlam => "C016AimPunchSlam_C",
            WorldActorClass::C016DunkShockwave => "C016_DunkShockwave_C",
            WorldActorClass::AryaDisguiseShock => "AryaDisguiseShock_C",
            WorldActorClass::AryaKillPie => "AryaKillPie_C",
            WorldActorClass::C021ForceField => "C021_ForceField_C",
            WorldActorClass::C021ForceFieldPerk => "C021_ForceField_Perk_C",
            WorldActorClass::C021GrabHit => "C021GrabHit_C",
            WorldActorClass::C021Bolt => "C021_Bolt_C",
            WorldActorClass::C021EarthSmashIn => "C021_EarthSmashIn_C",
            WorldActorClass::BugsBunnyTunnelParent => "BugsBunnyTunnelParent_C",
            WorldActorClass::BuffTunnelingOnJumpPressed => "Buff_Tunneling_C.OnJumpPressed",
            WorldActorClass::ItemDispenserBugs => "ItemDispenser_Bugs_C",
            WorldActorClass::MeeSeeksAirFlap => "MeeSeeks_AirFlap_C",
            WorldActorClass::PolymorphGrenade => "PolymorphGrenade_C",
            WorldActorClass::AutoTeleportPortal => "AutoTeleportPortal_C",
            WorldActorClass::VisualOnlyPortal => "VisualOnlyPortal_C",
            WorldActorClass::ExitPortalParent => "ExitPortalParent_C",
            WorldActorClass::C020PortalAimer => "C020PortalAimer_C",
            WorldActorClass::C015Dogpile => "C015Dogpile_C",
            WorldActorClass::StevenCollisionBlock => "StevenCollisionBlock_C",
            WorldActorClass::StevenShieldActor => "Steven_ShieldActor_C",
            WorldActorClass::StevenShieldActorUp => "Steven_ShieldActor_Up_C",
            WorldActorClass::StevenShieldActorUSpecialPlatform => "Steven_ShieldActor_U_SpecialPlatform_C",
            WorldActorClass::HealOverTimeZoneBP => "HealOverTimeZoneBP_C",
            WorldActorClass::GarnetShockwaveHitBox => "GarnetShockwaveHitBox_C",
            WorldActorClass::GarnetShockwaveHitBoxLeft => "GarnetShockwaveHitBoxLeft_C",
            WorldActorClass::GarnetShockwaveHitBoxRight => "GarnetShockwaveHitBoxRight_C",
            WorldActorClass::GarnetElectricZone => "GarnetElectricZone_C",
            WorldActorClass::FinnDashAimerExperiment => "Finn_Dash_AimerExperiment_C",
            WorldActorClass::FinnGemBoostBlast => "FinnGemBoostBlast_C",
            WorldActorClass::FinnShop => "Finn_Shop_C",
            WorldActorClass::BMOFallowActor => "BMO_FallowActor_C",
            WorldActorClass::FinnKickListener => "FinnKickListener_C",
            WorldActorClass::FinnHighFiveListener => "FinnHighFiveListener_C",
            WorldActorClass::FinnHighFiveShockwave => "Finn_HighFive_Shockwave_C",
            WorldActorClass::FinnShockwaveActor => "FinnShockwaveActor_C",
            WorldActorClass::JakeStretch => "JakeStretch_C",
            WorldActorClass::JakeHouseActor => "JakeHouse_Actor_C",
            WorldActorClass::JakeHorseActor3 => "JakeHorse_Actor3_C",
            WorldActorClass::JakeHorsePlatform => "JakeHorsePlatform_C",
            WorldActorClass::JakeEatAllyAim => "JakeEatAlly_Aim_C",
            WorldActorClass::JakeSpitAllyHitBox => "JakeSpitAllyHitBox_C",
            WorldActorClass::ProjectileAimerSpitJake => "ProjectileAimer_SpitJake_C",
            WorldActorClass::JakeSpitCharacterHitBox => "JakeSpitCharacterHitBox_C",
            WorldActorClass::JakeAimer => "JakeAimer_C",
            WorldActorClass::JakeAimPunchEatListener => "JakeAimPunchEatListener_C",
            WorldActorClass::TomAndJerryNoJerrySlingShotAim => "TomAndJerry_NoJerry_SlingShot_Aim_C",
            WorldActorClass::JerrySpawnedActor => "Jerry_SpawnedActor_C",
            WorldActorClass::JerrySpawnedActorTempInvincibility => "Jerry_SpawnedActor_TempInvincibility_C",
            WorldActorClass::TomAndJerrySlingShotAim02 => "TomAndJerry_SlingShot_Aim_02_C",
            WorldActorClass::MouseTrapSpawnedActor => "MouseTrap_SpawnedActor_C",
            WorldActorClass::SpawnedPlatformParent => "SpawnedPlatformParent_C",
            WorldActorClass::VelmaProjectileShieldActor => "Velma_ProjectileShieldActor_C",
            WorldActorClass::VelmaEvidence => "VelmaEvidence_C",
            WorldActorClass::VelmaEvidenceNoGrav => "VelmaEvidenceNoGrav_C",
            WorldActorClass::VelmaJenkinsPin => "VelmaJenkinsPin_C",
            WorldActorClass::VelmaHealBeam => "VelmaHealBeam_C",
            WorldActorClass::VelmaChildBeam => "VelmaChildBeam_C",
            WorldActorClass::VelmaCarryRunActor => "VelmaCarryRun_Actor_C",
            WorldActorClass::VelmaVialAttack => "VelmaVialAttack_C",
            WorldActorClass::SlowtoStunGrenade => "SlowtoStunGrenade_C",
            WorldActorClass::C018Platform => "C018_Platform_C",
            WorldActorClass::C018RocketExplosion => "C018RocketExplosion_C",
            WorldActorClass::C018DisintegrationRay => "C018DisintegrationRay_C",
            WorldActorClass::C018DisintegrationRayDown => "C018DisintegrationRay_Down_C",
            WorldActorClass::C018PerkPlatform => "C018_PerkPlatform_C",
            WorldActorClass::C018PerkRocketExplosion => "C018PerkRocketExplosion_C",
            WorldActorClass::C023BAllySaw => "C023B_AllySaw_C",
            WorldActorClass::C023BDashListener => "C023B_DashListener_C",
            WorldActorClass::ProjectileBarrier => "ProjectileBarrier_C",
            #[cfg(feature = "custom-fighters")]
            WorldActorClass::GroundWave => "@wave",
            #[cfg(feature = "custom-fighters")]
            WorldActorClass::HealingPickup => "@pickup",
            #[cfg(feature = "custom-fighters")]
            WorldActorClass::ScriptedBody => "@body",
            #[cfg(feature = "custom-fighters")]
            WorldActorClass::Satchel => "@satchel",
            WorldActorClass::C023AProjectileBarrier => "C023A_ProjectileBarrier_C",
        }
    }
}

impl crate::state::StateHash for WorldActorClass {
    fn hash_state(&self, h: &mut crate::state::StateHasher) {
        h.write_u32(*self as u32);
    }
}

/// A stage actor class (`STAGE_ACTORS`).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(u16)]
pub enum StageActorClass {
    // ai
    ScoobyElevator,
    // modes/tutorial/advanced/meeseeks
    TutorialMeeseeks,
    // stages/batcave
    FogOcclusionBP,
    BatcaveWallDestructible,
    BatcaveBatsBP,
    // stages/cromulons
    M009DestructiblePlatformBP,
    M009DestructiblePlatformBPChild,
    // stages/scoobys-haunted-mansion
    ScoobyWall,
    ScoobyElevatorSwitch,
    // stages/the-court
    M010Wall,
    M010HoopA01BP,
    // stages/throne-room
    M008ElevatorBP,
    // stages/tree-fort
    TreehouseSidePillar,
    TreehouseSidePillarChild,
}

impl StageActorClass {
    /// Every class, in the order of the variants.
    pub const ALL: [StageActorClass; 14] = [
        StageActorClass::ScoobyElevator,
        StageActorClass::TutorialMeeseeks,
        StageActorClass::FogOcclusionBP,
        StageActorClass::BatcaveWallDestructible,
        StageActorClass::BatcaveBatsBP,
        StageActorClass::M009DestructiblePlatformBP,
        StageActorClass::M009DestructiblePlatformBPChild,
        StageActorClass::ScoobyWall,
        StageActorClass::ScoobyElevatorSwitch,
        StageActorClass::M010Wall,
        StageActorClass::M010HoopA01BP,
        StageActorClass::M008ElevatorBP,
        StageActorClass::TreehouseSidePillar,
        StageActorClass::TreehouseSidePillarChild,
    ];

    /// The Blueprint class name.
    pub const fn name(self) -> &'static str {
        match self {
            StageActorClass::ScoobyElevator => "ScoobyElevator_C",
            StageActorClass::TutorialMeeseeks => "Tutorial_Meeseeks_C",
            StageActorClass::FogOcclusionBP => "FogOcclusionBP_C",
            StageActorClass::BatcaveWallDestructible => "BatcaveWallDestructible_C",
            StageActorClass::BatcaveBatsBP => "BatcaveBatsBP_C",
            StageActorClass::M009DestructiblePlatformBP => "M009_DestructiblePlatformBP_C",
            StageActorClass::M009DestructiblePlatformBPChild => "M009_DestructiblePlatformBP_Child_C",
            StageActorClass::ScoobyWall => "ScoobyWall_C",
            StageActorClass::ScoobyElevatorSwitch => "ScoobyElevatorSwitch_C",
            StageActorClass::M010Wall => "m010_wall_C",
            StageActorClass::M010HoopA01BP => "M010_Hoop_A_01_BP_C",
            StageActorClass::M008ElevatorBP => "M008_Elevator_BP_C",
            StageActorClass::TreehouseSidePillar => "TreehouseSidePillar_C",
            StageActorClass::TreehouseSidePillarChild => "TreehouseSidePillar_Child_C",
        }
    }
}

impl crate::state::StateHash for StageActorClass {
    fn hash_state(&self, h: &mut crate::state::StateHasher) {
        h.write_u32(*self as u32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn scripted_actor_dispatch_keeps_the_slot_and_source_distinct() {
        assert!(ProjectileClass::ALL.contains(&ProjectileClass::ScriptedShot));
        assert!(WorldActorClass::ALL.contains(&WorldActorClass::ScriptedBody));
        for kind in [ProjectileClass::ScriptedShot.name(), WorldActorClass::ScriptedBody.name()] {
            for index in 0..ROLE_COUNT {
                let local = format!("{kind}:{index}");
                assert_eq!(scripted_role(&local), Some((kind, index)));
                assert_eq!(registered_role(&local), local);
                for package in ["mod.test.first", "mod.test.second"] {
                    let class = format!("{local}#{package}");
                    assert_eq!(scripted_class(&class), Some((kind, index, package)));
                    assert_eq!(registered_role(&class), kind);
                }
            }
        }
        assert_eq!(registered_role("@heavy#mod.test.first"), "@heavy");
    }

    #[cfg(feature = "custom-fighters")]
    #[test]
    fn scripted_actor_slots_require_canonical_numbers_and_valid_package_ids() {
        for bad in ["", "+1", "-0", "00", "01", " 1", "1 ", "1.0", "53", "99", "256", "1:2", "\u{660}"] {
            for kind in ["@shot", "@body"] {
                let role = format!("{kind}:{bad}");
                let class = format!("{role}#mod.test.actor");
                assert_eq!(scripted_role(&role), None);
                assert_eq!(scripted_class(&class), None);
                assert_eq!(registered_role(&class), class);
            }
        }
        for class in [
            "@shot#mod.test.actor",
            "@shot:1",
            "@shot:1#",
            "@body:0#native",
            "@body:31#mod.short",
            "@body:1#mod.test.Actor",
            "@shot:0#mod.a.b#mod.c.d",
            "@heavy:0#mod.test.actor",
            "JerryRocket_C#mod.test.actor",
            "JerryRocket_C:1#mod.test.actor",
        ] {
            assert_eq!(scripted_class(class), None);
            assert_eq!(registered_role(class), class);
        }
    }

    #[cfg(not(feature = "custom-fighters"))]
    #[test]
    fn no_scripted_actor_dispatch_without_packages() {
        for class in ["@shot:0#mod.test.actor", "@body:31#mod.test.actor"] {
            assert_eq!(registered_role(class), class);
        }
    }
}
