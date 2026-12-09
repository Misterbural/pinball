"""Pure-NumPy CMA-ES optimizer for pinball playfield and mechanism parameters."""

from __future__ import annotations

import json
import math
import os
import subprocess
import tempfile
from concurrent.futures import ThreadPoolExecutor
from dataclasses import dataclass, field
from pathlib import Path
from typing import Any, Callable, Mapping, Sequence

import numpy as np
from scipy.optimize import least_squares

from .surrogate import DEFAULT_PARAMS, SurrogateEvaluator

PARAM_NAMES: tuple[str, ...] = (
    "playfield_mu",
    "rolling_resistance",
    "rubber_e0",
    "rubber_k",
    "flipper_force_scale",
)

ALL_PARAM_NAMES: tuple[str, ...] = PARAM_NAMES + ("slope_deg",)

PARAM_BOUNDS: dict[str, tuple[float, float]] = {
    "playfield_mu": (0.04, 0.40),
    "rolling_resistance": (0.0005, 0.015),
    "rubber_e0": (0.35, 0.96),
    "rubber_k": (0.01, 0.50),
    "flipper_force_scale": (0.50, 1.60),
    "slope_deg": (5.5, 7.8),
}


EvaluatorFn = Callable[[Mapping[str, float], Mapping[str, Any]], Mapping[str, Any]]


@dataclass
class OptimizationResult:
    """Result returned by `optimize_parameters`."""

    best_params: dict[str, float]
    best_loss: float
    generations: int
    evaluations: int
    converged: bool
    history: list[dict[str, float]] = field(default_factory=list)


class CliTrajectoryEvaluator:
    """Evaluator invoking external `pinball-cli eval-trajectory` via subprocess."""

    def __init__(
        self,
        cli_bin: str | Path,
        table_path: str | Path,
        timeout_s: float = 30.0,
    ) -> None:
        self.cli_bin = str(cli_bin)
        self.table_path = Path(table_path)
        self.timeout_s = timeout_s
        self._shots_cache: tuple[int, str] | None = None
        if not self.table_path.exists():
            raise FileNotFoundError(f"Table JSON not found: {self.table_path}")

    def __call__(
        self, params: Mapping[str, float], shots_payload: Mapping[str, Any]
    ) -> dict[str, Any]:
        cache = self._shots_cache
        payload_id = id(shots_payload)
        if cache is not None and cache[0] == payload_id:
            shots_json = cache[1]
        else:
            shots_json = json.dumps(shots_payload)
            self._shots_cache = (payload_id, shots_json)

        with tempfile.TemporaryDirectory(prefix="pinball_eval_") as tmpdir:
            tmp = Path(tmpdir)
            params_path = tmp / "params.json"
            shots_path = tmp / "shots.json"
            out_path = tmp / "out.json"

            full_params = dict(DEFAULT_PARAMS)
            full_params.update({k: float(v) for k, v in params.items()})
            params_path.write_text(json.dumps(full_params), encoding="utf-8")
            shots_path.write_text(shots_json, encoding="utf-8")

            cmd = [
                self.cli_bin,
                "eval-trajectory",
                "--table",
                str(self.table_path),
                "--params",
                str(params_path),
                "--shots",
                str(shots_path),
                "--out",
                str(out_path),
            ]
            proc = subprocess.run(
                cmd,
                check=True,
                capture_output=True,
                text=True,
                timeout=self.timeout_s,
            )
            if not out_path.exists():
                raise RuntimeError(
                    f"pinball-cli exited 0 without producing {out_path}; stderr={proc.stderr}"
                )
            return json.loads(out_path.read_text(encoding="utf-8"))


def _extract_samples_arrays(
    shot_entry: Mapping[str, Any]
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Extract (t, xy, vxy) arrays from a shot result or observed shot dict."""
    if "_t" in shot_entry:
        return shot_entry["_t"], shot_entry["_xy"], shot_entry["_vxy"]

    raw = shot_entry.get("observed_samples", shot_entry.get("samples", []))
    if not raw:
        return (
            np.zeros(0, dtype=np.float64),
            np.zeros((0, 2), dtype=np.float64),
            np.zeros((0, 2), dtype=np.float64),
        )

    first = raw[0]
    if isinstance(first, dict):
        n = len(raw)
        t_arr = np.fromiter((float(item["t"]) for item in raw), dtype=np.float64, count=n)
        xy_arr = np.array(
            [[float(item["pos"][0]), float(item["pos"][1])] for item in raw],
            dtype=np.float64,
        )
        if "vel" in first:
            vxy_arr = np.array(
                [
                    [float(item["vel"][0]), float(item["vel"][1])]
                    if "vel" in item
                    else [0.0, 0.0]
                    for item in raw
                ],
                dtype=np.float64,
            )
        else:
            vxy_arr = np.zeros((n, 2), dtype=np.float64)
        return t_arr, xy_arr, vxy_arr

    if isinstance(first, Mapping):
        t_list = [float(item["t"]) for item in raw]
        xy_list = [[float(item["pos"][0]), float(item["pos"][1])] for item in raw]
        vxy_list = [
            [float(item.get("vel", (0.0, 0.0))[0]), float(item.get("vel", (0.0, 0.0))[1])]
            for item in raw
        ]
    else:
        t_list = [float(item[0]) for item in raw]
        xy_list = [[float(item[1]), float(item[2])] for item in raw]
        if len(first) >= 5:
            vxy_list = [[float(item[3]), float(item[4])] for item in raw]
        else:
            vxy_list = [[0.0, 0.0] for _ in raw]

    return (
        np.asarray(t_list, dtype=np.float64),
        np.asarray(xy_list, dtype=np.float64),
        np.asarray(vxy_list, dtype=np.float64),
    )


def _prepare_observed_cache(
    observed_shots: Sequence[Mapping[str, Any]]
) -> list[tuple[str, np.ndarray, np.ndarray, np.ndarray, list[Any]]]:
    cache = []
    for idx, obs in enumerate(observed_shots):
        sid = str(obs.get("id", idx))
        t_obs, xy_obs, vxy_obs = _extract_samples_arrays(obs)
        obs_sw = list(obs.get("switches", []))
        cache.append((sid, t_obs, xy_obs, vxy_obs, obs_sw))
    return cache


def compute_trajectory_loss(
    sim_out: Mapping[str, Any],
    observed_shots: Sequence[Mapping[str, Any]],
    pos_scale_m: float = 0.015,
    vel_scale_mps: float = 0.30,
    vel_weight: float = 0.35,
    switch_weight: float = 0.25,
    _obs_cache: Sequence[tuple[str, np.ndarray, np.ndarray, np.ndarray, list[Any]]] | None = None,
) -> float:
    """Compute scalar trajectory discrepancy loss (position, velocity, switch timing)."""
    sim_shots = sim_out.get("shots", [])
    sim_by_id = {str(s.get("id", idx)): s for idx, s in enumerate(sim_shots)}
    obs_entries = (
        _obs_cache if _obs_cache is not None else _prepare_observed_cache(observed_shots)
    )

    inv_pos_sq = 1.0 / (pos_scale_m ** 2)
    vel_coeff = vel_weight / (vel_scale_mps ** 2)

    total_loss = 0.0
    count = 0
    for idx, (sid, t_obs, xy_obs, vxy_obs, obs_sw) in enumerate(obs_entries):
        sim = sim_by_id.get(sid)
        if sim is None and idx < len(sim_shots):
            sim = sim_shots[idx]
        if sim is None:
            total_loss += 1e6
            count += 1
            continue

        t_sim, xy_sim, vxy_sim = _extract_samples_arrays(sim)
        if len(t_obs) == 0 or len(t_sim) == 0:
            total_loss += 1e6
            count += 1
            continue

        if (
            len(t_obs) == len(t_sim)
            and abs(float(t_obs[-1]) - float(t_sim[-1])) < 1e-6
            and (len(t_obs) < 2 or abs(float(t_obs[1]) - float(t_sim[1])) < 1e-6)
            and np.allclose(t_obs, t_sim, atol=1e-6)
        ):
            sx, sy = xy_sim[:, 0], xy_sim[:, 1]
            svx, svy = vxy_sim[:, 0], vxy_sim[:, 1]
        else:
            sx = np.interp(t_obs, t_sim, xy_sim[:, 0])
            sy = np.interp(t_obs, t_sim, xy_sim[:, 1])
            svx = np.interp(t_obs, t_sim, vxy_sim[:, 0])
            svy = np.interp(t_obs, t_sim, vxy_sim[:, 1])

        dx = sx - xy_obs[:, 0]
        dy = sy - xy_obs[:, 1]
        pos_mse = float(np.mean(dx * dx + dy * dy))

        dvx = svx - vxy_obs[:, 0]
        dvy = svy - vxy_obs[:, 1]
        vel_mse = float(np.mean(dvx * dvx + dvy * dvy))

        shot_loss = pos_mse * inv_pos_sq + vel_mse * vel_coeff

        # Optional switch timing error term
        if switch_weight > 0.0:
            sim_sw = sim.get("switches", [])
            if obs_sw and sim_sw:
                sim_sw_map: dict[str, list[float]] = {}
                for sw in sim_sw:
                    sim_sw_map.setdefault(str(sw["switch_id"]), []).append(
                        float(sw["t_us"]) * 1e-6
                    )
                sw_errs: list[float] = []
                for sw in obs_sw:
                    sw_id = str(sw["switch_id"])
                    t_o = float(sw["t_us"]) * 1e-6
                    if sw_id in sim_sw_map and sim_sw_map[sw_id]:
                        best_dt = min(abs(t_s - t_o) for t_s in sim_sw_map[sw_id])
                        sw_errs.append((best_dt / 0.020) ** 2)
                    else:
                        sw_errs.append(4.0)
                if sw_errs:
                    shot_loss += switch_weight * float(np.mean(sw_errs))

        total_loss += shot_loss
        count += 1

    return total_loss / max(1, count)


def optimize_parameters(
    observed_shots: Sequence[Mapping[str, Any]],
    shots_payload: Mapping[str, Any],
    evaluator: EvaluatorFn | None = None,
    initial_params: Mapping[str, float] | None = None,
    bounds: Mapping[str, tuple[float, float]] | None = None,
    optimize_slope: bool = False,
    fixed_slope_deg: float = DEFAULT_PARAMS["slope_deg"],
    seed: int = 42,
    max_generations: int = 55,
    max_evals: int | None = None,
    popsize: int | None = None,
    sigma0: float = 0.18,
    tol_x: float = 1e-5,
    tol_fun: float = 1e-7,
    polish: bool = True,
) -> OptimizationResult:
    """Optimize pinball physics parameters using deterministic pure-NumPy CMA-ES.

    Supports both the built-in SurrogateEvaluator (default) and CliTrajectoryEvaluator
    invoking `pinball-cli eval-trajectory`.
    """
    if evaluator is None:
        evaluator = SurrogateEvaluator()

    eval_fn: EvaluatorFn = getattr(evaluator, "evaluate_fast", evaluator)
    use_thread_pool = isinstance(evaluator, CliTrajectoryEvaluator)

    obs_cache = _prepare_observed_cache(observed_shots)
    active_names = list(ALL_PARAM_NAMES if optimize_slope else PARAM_NAMES)
    n = len(active_names)
    eff_bounds = dict(PARAM_BOUNDS)
    if bounds:
        eff_bounds.update(bounds)

    lows = np.array([eff_bounds[name][0] for name in active_names], dtype=np.float64)
    highs = np.array([eff_bounds[name][1] for name in active_names], dtype=np.float64)
    spans = highs - lows

    base_params = dict(DEFAULT_PARAMS)
    base_params["slope_deg"] = float(fixed_slope_deg)
    if initial_params:
        base_params.update({k: float(v) for k, v in initial_params.items()})

    def _to_unit(p_dict: Mapping[str, float]) -> np.ndarray:
        vals = np.array([float(p_dict[name]) for name in active_names], dtype=np.float64)
        return np.clip((vals - lows) / spans, 0.0, 1.0)

    def _from_unit(u: np.ndarray) -> dict[str, float]:
        u_c = np.clip(u, 0.0, 1.0)
        vals = lows + u_c * spans
        out = dict(base_params)
        for name, val in zip(active_names, vals):
            out[name] = float(val)
        return out

    def _eval_unit_raw(u_raw: np.ndarray) -> tuple[float, dict[str, float], np.ndarray, Mapping[str, Any]]:
        u_clipped = np.clip(u_raw, 0.0, 1.0)
        violation = float(np.sum((u_raw - u_clipped) ** 2))
        p_dict = _from_unit(u_clipped)
        sim_out = eval_fn(p_dict, shots_payload)
        loss = compute_trajectory_loss(sim_out, observed_shots, _obs_cache=obs_cache)
        if violation > 0.0:
            loss += 50.0 * violation
        return loss, p_dict, u_clipped, sim_out

    def _eval_unit(u_raw: np.ndarray) -> tuple[float, dict[str, float], np.ndarray]:
        loss, p_dict, u_clipped, _ = _eval_unit_raw(u_raw)
        return loss, p_dict, u_clipped

    # CMA-ES hyperparameters (Hansen 2016)
    lam = int(popsize) if popsize is not None else max(10, 4 + int(3.0 * math.log(n)))
    mu = lam // 2
    raw_weights = np.log(0.5 * (lam + 1.0)) - np.log(np.arange(1, mu + 1, dtype=np.float64))
    weights = raw_weights / np.sum(raw_weights)
    mu_eff = 1.0 / float(np.sum(weights ** 2))

    c_sigma = (mu_eff + 2.0) / (n + mu_eff + 5.0)
    d_sigma = (
        1.0
        + 2.0 * max(0.0, math.sqrt((mu_eff - 1.0) / (n + 1.0)) - 1.0)
        + c_sigma
    )
    c_c = (4.0 + mu_eff / n) / (n + 4.0 + 2.0 * mu_eff / n)
    c_1 = 2.0 / ((n + 1.3) ** 2 + mu_eff)
    c_mu = min(
        1.0 - c_1,
        2.0 * (mu_eff - 2.0 + 1.0 / mu_eff) / ((n + 2.0) ** 2 + mu_eff),
    )
    chi_n = math.sqrt(n) * (1.0 - 1.0 / (4.0 * n) + 1.0 / (21.0 * n * n))

    m = _to_unit(base_params)
    sigma = float(sigma0)
    C = np.eye(n, dtype=np.float64)
    p_sigma = np.zeros(n, dtype=np.float64)
    p_c = np.zeros(n, dtype=np.float64)

    rng = np.random.Generator(np.random.PCG64(seed))

    best_loss, best_params, best_u = _eval_unit(m)
    evals = 1
    history: list[dict[str, float]] = []
    converged = False
    recent_bests: list[float] = [best_loss]
    gen = 0

    max_workers = min(4, max(2, os.cpu_count() or 2))
    pool = ThreadPoolExecutor(max_workers=max_workers) if use_thread_pool else None

    try:
        for gen in range(1, max_generations + 1):
            if max_evals is not None and evals >= max_evals:
                break

            C_sym = 0.5 * (C + C.T)
            eigvals, B = np.linalg.eigh(C_sym)
            eigvals = np.maximum(eigvals, 1e-18)
            D = np.sqrt(eigvals)
            C_inv_sqrt = B @ np.diag(1.0 / D) @ B.T

            n_cand = lam if max_evals is None else min(lam, max_evals - evals)
            if n_cand <= 0:
                break

            candidates_raw: list[np.ndarray] = []
            candidates_step: list[np.ndarray] = []
            for _ in range(n_cand):
                z = rng.standard_normal(n)
                y = B @ (D * z)
                x_raw = m + sigma * y
                candidates_raw.append(x_raw)
                candidates_step.append(y)

            if pool is not None:
                results = list(pool.map(_eval_unit, candidates_raw))
            else:
                results = [_eval_unit(xr) for xr in candidates_raw]

            evals += n_cand
            losses: list[float] = []
            for loss, p_dict, u_clipped in results:
                losses.append(loss)
                if loss < best_loss:
                    best_loss = loss
                    best_params = p_dict
                    best_u = u_clipped

            if len(losses) < mu:
                break

            order = np.argsort(losses)
            y_sel = np.stack([candidates_step[i] for i in order[:mu]], axis=0)
            y_w = np.sum(weights[:, None] * y_sel, axis=0)

            m_next = np.clip(m + sigma * y_w, 0.0, 1.0)

            p_sigma = (1.0 - c_sigma) * p_sigma + math.sqrt(
                c_sigma * (2.0 - c_sigma) * mu_eff
            ) * (C_inv_sqrt @ y_w)

            norm_ps = float(np.linalg.norm(p_sigma))
            denom = math.sqrt(max(1e-12, 1.0 - (1.0 - c_sigma) ** (2 * gen)))
            h_sigma = (
                1.0
                if (norm_ps / denom) < (1.4 + 2.0 / (n + 1.0)) * chi_n
                else 0.0
            )

            p_c = (1.0 - c_c) * p_c + h_sigma * math.sqrt(
                c_c * (2.0 - c_c) * mu_eff
            ) * y_w

            delta_h = (1.0 - h_sigma) * c_c * (2.0 - c_c)
            rank_mu = np.zeros((n, n), dtype=np.float64)
            for i in range(mu):
                yi = y_sel[i]
                rank_mu += weights[i] * np.outer(yi, yi)

            C = (
                (1.0 - c_1 - c_mu) * C
                + c_1 * (np.outer(p_c, p_c) + delta_h * C)
                + c_mu * rank_mu
            )
            C = 0.5 * (C + C.T)

            sigma = sigma * math.exp((c_sigma / d_sigma) * (norm_ps / chi_n - 1.0))
            sigma = max(1e-8, min(1.5, sigma))
            m = m_next

            gen_best = float(losses[int(order[0])])
            gen_mean = float(np.mean(losses))
            history.append(
                {
                    "generation": float(gen),
                    "best_loss": best_loss,
                    "gen_best_loss": gen_best,
                    "gen_mean_loss": gen_mean,
                    "sigma": sigma,
                }
            )
            recent_bests.append(best_loss)

            max_std = sigma * float(np.max(D))
            if max_std < tol_x:
                converged = True
                break
            if len(recent_bests) >= 8 and abs(recent_bests[-8] - recent_bests[-1]) < tol_fun and max_std < 0.01:
                converged = True
                break
            if (
                gen >= 22
                and best_loss < 0.5
                and len(recent_bests) >= 8
                and abs(recent_bests[-8] - recent_bests[-1]) <= 1e-3 * max(1.0, recent_bests[-1])
                and max_std < 0.12
            ):
                converged = True
                break

        # Final evaluation at distribution mean m
        if max_evals is None or evals < max_evals:
            m_loss, m_params, m_u = _eval_unit(m)
            evals += 1
            if m_loss < best_loss:
                best_loss = m_loss
                best_params = m_params
                best_u = m_u

        # Bounded Gauss-Newton local refinement along smooth trajectory residuals
        ls_budget = 32 if max_evals is None else min(32, max_evals - evals)
        if polish and best_loss > 1e-4 and ls_budget >= n + 3:
            class _BudgetExhausted(Exception):
                pass

            ls_evals = 0
            n_shots = max(1, len(obs_cache))
            w_vel = math.sqrt(0.35)
            last_u_cache: list[Any] = [None, None]

            def _sim_to_resid(sim_out: Mapping[str, Any]) -> np.ndarray:
                sim_shots = sim_out.get("shots", [])
                sim_by_id = {str(s.get("id", i)): s for i, s in enumerate(sim_shots)}
                res_parts: list[np.ndarray] = []
                for idx, (sid, t_obs, xy_obs, vxy_obs, _) in enumerate(obs_cache):
                    if len(t_obs) == 0:
                        continue
                    sim = sim_by_id.get(sid)
                    if sim is None and idx < len(sim_shots):
                        sim = sim_shots[idx]
                    if sim is None:
                        res_parts.append(np.full(len(t_obs), 100.0, dtype=np.float64))
                        continue
                    t_sim, xy_sim, vxy_sim = _extract_samples_arrays(sim)
                    if len(t_sim) == 0:
                        res_parts.append(np.full(len(t_obs), 100.0, dtype=np.float64))
                        continue
                    if (
                        len(t_obs) == len(t_sim)
                        and abs(float(t_obs[-1]) - float(t_sim[-1])) < 1e-6
                        and (len(t_obs) < 2 or abs(float(t_obs[1]) - float(t_sim[1])) < 1e-6)
                        and np.allclose(t_obs, t_sim, atol=1e-6)
                    ):
                        sx, sy = xy_sim[:, 0], xy_sim[:, 1]
                        svx, svy = vxy_sim[:, 0], vxy_sim[:, 1]
                    else:
                        sx = np.interp(t_obs, t_sim, xy_sim[:, 0])
                        sy = np.interp(t_obs, t_sim, xy_sim[:, 1])
                        svx = np.interp(t_obs, t_sim, vxy_sim[:, 0])
                        svy = np.interp(t_obs, t_sim, vxy_sim[:, 1])
                    scale_n = 1.0 / math.sqrt(float(len(t_obs) * n_shots))
                    res_parts.append((sx - xy_obs[:, 0]) * (scale_n / 0.015))
                    res_parts.append((sy - xy_obs[:, 1]) * (scale_n / 0.015))
                    res_parts.append((svx - vxy_obs[:, 0]) * (w_vel * scale_n / 0.30))
                    res_parts.append((svy - vxy_obs[:, 1]) * (w_vel * scale_n / 0.30))
                if not res_parts:
                    return np.zeros(1, dtype=np.float64)
                return np.concatenate(res_parts)

            def _record_eval(u_val: np.ndarray, res_tuple: tuple[float, dict[str, float], np.ndarray, Mapping[str, Any]]) -> np.ndarray:
                nonlocal best_loss, best_params, evals, ls_evals
                loss, p_dict, _, sim_out = res_tuple
                evals += 1
                ls_evals += 1
                if loss < best_loss:
                    best_loss = loss
                    best_params = p_dict
                r_vec = _sim_to_resid(sim_out)
                last_u_cache[0] = u_val.copy()
                last_u_cache[1] = r_vec
                return r_vec

            def _resid(u: np.ndarray) -> np.ndarray:
                if last_u_cache[0] is not None and np.array_equal(u, last_u_cache[0]):
                    return last_u_cache[1]
                if ls_evals >= ls_budget:
                    raise _BudgetExhausted()
                return _record_eval(u, _eval_unit_raw(u))

            def _jac(u: np.ndarray) -> np.ndarray:
                nonlocal best_loss, best_params, evals, ls_evals
                r0 = _resid(u)
                if ls_evals + n > ls_budget:
                    raise _BudgetExhausted()
                h = 2e-3
                pts: list[np.ndarray] = []
                hs = np.empty(n, dtype=np.float64)
                for j in range(n):
                    step_j = h if u[j] + h <= 1.0 else -h
                    hs[j] = step_j
                    uj = u.copy()
                    uj[j] += step_j
                    pts.append(uj)
                if pool is not None:
                    raw_results = list(pool.map(_eval_unit_raw, pts))
                else:
                    raw_results = [_eval_unit_raw(pt) for pt in pts]
                J = np.empty((len(r0), n), dtype=np.float64)
                for j, (pt, raw_res) in enumerate(zip(pts, raw_results)):
                    rj = _record_eval(pt, raw_res)
                    J[:, j] = (rj - r0) / hs[j]
                return J

            if any(len(entry[1]) > 0 for entry in obs_cache):
                try:
                    least_squares(
                        _resid,
                        best_u,
                        jac=_jac,
                        bounds=(0.0, 1.0),
                        max_nfev=max(8, ls_budget),
                        ftol=1e-6,
                        xtol=1e-5,
                    )
                except _BudgetExhausted:
                    pass
    finally:
        if pool is not None:
            pool.shutdown(wait=True)

    return OptimizationResult(
        best_params=best_params,
        best_loss=float(best_loss),
        generations=gen,
        evaluations=evals,
        converged=converged,
        history=history,
    )
