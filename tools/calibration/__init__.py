"""Pinball physics calibration pipeline (video tracking, CMA-ES optimization, CLI)."""

from .tracker import (
    BALL_DIAMETER_M,
    BALL_MASS_KG,
    BALL_RADIUS_M,
    DEFAULT_FPS,
    DEFAULT_SLOPE_DEG,
    PLAYFIELD_LENGTH_M,
    PLAYFIELD_WIDTH_M,
    BallSample,
    compute_homography,
    detect_fiducial_corners,
    generate_synthetic_video,
    pixel_to_playfield,
    playfield_to_pixel,
    segment_trajectories,
    track_ball_video,
)
from .surrogate import (
    DEFAULT_PARAMS,
    SurrogateEvaluator,
    simulate_shots,
)
from .optimizer import (
    PARAM_BOUNDS,
    PARAM_NAMES,
    CliTrajectoryEvaluator,
    OptimizationResult,
    compute_trajectory_loss,
    optimize_parameters,
)

__all__ = [
    "BALL_DIAMETER_M",
    "BALL_MASS_KG",
    "BALL_RADIUS_M",
    "DEFAULT_FPS",
    "DEFAULT_PARAMS",
    "DEFAULT_SLOPE_DEG",
    "PARAM_BOUNDS",
    "PARAM_NAMES",
    "PLAYFIELD_LENGTH_M",
    "PLAYFIELD_WIDTH_M",
    "BallSample",
    "CliTrajectoryEvaluator",
    "OptimizationResult",
    "SurrogateEvaluator",
    "compute_homography",
    "compute_trajectory_loss",
    "detect_fiducial_corners",
    "generate_synthetic_video",
    "optimize_parameters",
    "pixel_to_playfield",
    "playfield_to_pixel",
    "segment_trajectories",
    "simulate_shots",
    "track_ball_video",
]
