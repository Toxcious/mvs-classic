# Decode ahead

Stock engine paths the port relies on from memory of UE 4.26 (rows above with no exe address, status `4.26 source, FLAG`). Each is a candidate for the next decode batch in the exe; the MV id is the open issue that tracks it.

- Base_AnimBP `fml_un_COM` nodes: CalculateDirection, AnimNode_ModifyBone replace in component space and the dilated DeltaTimeX behind the hit rotation; the sibling nodes FallLean (Fall, Jump1, Jump2, FastFall), BouncePitchAngleDegrees (Bounce) and the carried override..
- The native PlayerDataManager (team numbers, local PlayerData)..
- The 60 fps frame limiter that produces DeltaSeconds 0.0166668..
- Sequencer evaluation of widget animations (StopAllAnimations state, the legacy template evaluator's swept-range rule for colour / byte / material tracks; the property instantiator's contributor grouping)..
- Slate Border nine-slice and the material-brush first frame; pickup label viewport ordering..
- Fighter tick-function registration order with more than two fighters (what a Reset reshuffles; Local Play spawn order not captured)..
- Crouch (CMC capsule shrink to CrouchedHalfHeight, bCrouchMaintainsBaseLocation, MaxWalkSpeedCrouched, bIsCrouched timing)..
- Flying step of ControlSpeed commands (stage-block-only slide, no step-up)..
- Interrupted montage instances: the queued BranchWindow leftovers (several presses between a late stop and the end, hitpause), the release unbind by a late charge end, and lingering boxes against the blended pose..
- The rage-shirt additive pose (FTransform AccumulateWithAdditiveScale with CUE4Parse ConvertAdditive output)..
- AnimBP engine semantics: linear 0.1 s crossfade of a switch with no decoded transition, MaxTransitions loop.. (Blend list / TwoWayBlend child updates and slot relevance: done, section 4, `extract/pseudo/WonderWomanV2/specs/11-native-blend-children.md`.)
- Mirror node (facing-left pose reflection)..
- Translucent mesh sort ties: the command array the sort 141ab0950 gets (which commands share the pass with the particle meshes, and the scene's primitive order among particle proxies after adds and removes)..
- Lit translucency lighting policy (TBasePassPSFPrecomputedVolumetricLightmapLightingPolicy, translucent self-shadow, skylight variant, lighting volume inputs)..
- Particle material engine inputs: volumetric fog, PreExposure, TwoSided on sprites..
- Line trace initial-overlap result (PhysX normal -dir)..
- Behavior tree runtime from memory (BTCompositeNode search, request ordering, observer rules, SimpleParallel background loop, whole-tick timers, root service re-add)..
- Stage-block-only bot traces and the stock MoveComponent gap between capsule and wall (a sweep that touches a face of the stage block)..
- Item_Sandwich rigid body contact model (PhysX contact, restitution, friction, push-out)..
- Rage shockwave and burst overlaps (GetOverlappingActors with the Pawn capsule, platforms as ProjectileGroundTrace blockers, DoLOSCheck)..
- Wwise behaviour not decoded: AkDelayFX (unreached by the port's events).
- Audio output mode preference (Headphones panning rule; Surround modes)..
- Post process and stage rendering leftovers (exposure, bloom, vignette aspect, dither seed, AA; sky lower hemisphere, sky SH, VLM Key shadowing, character lighting probe; background past the walls)..
