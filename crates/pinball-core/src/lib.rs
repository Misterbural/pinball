//! Deterministic 10 kHz rigid-body pinball physics and virtual hardware simulation core.
//!
//! Strictly decoupled from game-specific rules and third-party table IP (PI-1),
//! and fully compatible with `wasm32-unknown-unknown` (no OS RNG, threads, filesystem,
//! or wall-clock time).

pub mod bvh;
pub mod cabinet;
pub mod collision;
pub mod contact;
pub mod hardware;
pub mod mechanisms;
pub mod replay;
pub mod rng;
pub mod world;

pub use bvh::{Aabb, Bvh};
pub use cabinet::CabinetState;
pub use collision::{CompiledCollider, CompiledMesh, CompiledWireform, SweptHit};
pub use contact::{
    aerodynamic_drag_accel, compute_restitution, solve_contacts, ActiveContact, BallState,
    ContactSource, ContactTarget, RuntimeMaterial, LOW_VELOCITY_REST_THRESHOLD_MPS,
    SOLVER_ITERATIONS,
};
pub use hardware::{CoilDriverState, LampState, MotorDriverState, SwitchState, VirtualHardware};
pub use mechanisms::{FlipperRuntime, MechanismKind, MechanismRuntime};
pub use replay::{ReplayPlayer, ReplayRecorder};
pub use rng::Xoshiro256PlusPlus;
pub use world::PhysicsWorld;
