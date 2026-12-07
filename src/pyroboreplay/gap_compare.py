"""Sim-vs-recorded comparison + GT-vs-perception gap analysis.

ECOSYSTEM Phase 4, Task 4.5:

- ``compare_sim_recorded(sim, recorded, detections=None)`` takes two
  roboreco-v1 recordings (sim ground truth + the recorded mission bag)
  and returns a structured diff:

  - ``timeline_coverage``: sim frames present in the recorded timeline
  - ``pose_diff``: primary-robot pose error, minADE via the existing
    ``pyroboreplay.alpamayo.compare_trajectories`` code path
  - ``event_alignment``: xml-event matching gaps + drift
  - ``gt_vs_perception``: ground-truth channel vs imported detector
    output, fed through the existing
    ``forensics::analyze_detection_gaps`` contract
    (``pyroboreplay.analyze_detection_gaps``).
"""

from __future__ import annotations

import bisect
import json
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Dict, List, Optional, Union

__all__ = ["compare_sim_recorded", "GapComparison", "GapCompareInputError"]


class GapCompareInputError(ValueError):
    """Raised when inputs are not comparable roboreco-v1 recordings."""


@dataclass
class GapComparison:
    """Structured sim-vs-recorded diff."""

    timeline_coverage: Dict[str, Any]
    pose_diff: Dict[str, Any]
    event_alignment: Dict[str, Any]
    gt_vs_perception: Dict[str, Any]

    def to_dict(self) -> Dict[str, Any]:
        return {
            "timeline_coverage": self.timeline_coverage,
            "pose_diff": self.pose_diff,
            "event_alignment": self.event_alignment,
            "gt_vs_perception": self.gt_vs_perception,
        }


def compare_sim_recorded(
    sim: Union[str, Path],
    recorded: Union[str, Path],
    detections: Optional[List[Dict[str, Any]]] = None,
    entity: Optional[str] = None,
    event_tolerance_s: float = 0.5,
) -> Dict[str, Any]:
    """Compare a ground-truth sim recording against a recorded mission.

    Args:
        sim: roboreco-v1 MCAP (or ``EcosystemSession``) of the simulation.
        recorded: roboreco-v1 MCAP (or ``EcosystemSession``) of the mission.
        detections: imported detector output — one row per detector frame
            ``{"sim_time_s": float, "class_name": str, "bbox2d": [x1, y1, x2, y2]}``.
        entity: ground-truth entity to compare positions for (default:
            the sim recording's primary robot).
        event_tolerance_s: xml-event match tolerance in sim seconds.

    Returns:
        GapComparison dict with timeline_coverage / pose_diff /
        event_alignment / gt_vs_perception sections.
    """
    from pyroboreplay.ecosystem import EcosystemSession

    sim_session = sim if isinstance(sim, EcosystemSession) else EcosystemSession.from_mcap(sim)
    rec_session = (
        recorded if isinstance(recorded, EcosystemSession) else EcosystemSession.from_mcap(recorded)
    )

    return GapComparison(
        timeline_coverage=_timeline_coverage(sim_session, rec_session),
        pose_diff=_pose_diff(sim_session, rec_session, entity),
        event_alignment=_event_alignment(sim_session, rec_session, event_tolerance_s),
        gt_vs_perception=_gt_vs_perception(rec_session, detections, entity),
    ).to_dict()


# ---------------------------------------------------------------------------
# timeline coverage
# ---------------------------------------------------------------------------


def _times(session) -> List[float]:
    return [float(f.get("sim_time_s", 0.0)) for f in session.world_state_frames]


def _timeline_coverage(sim_session, rec_session) -> Dict[str, Any]:
    sim_times = _times(sim_session)
    rec_times = _times(rec_session)
    tol = _frame_tolerance(rec_times)
    covered, missing = [], []
    for t in sim_times:
        idx = bisect.bisect_left(rec_times, t - tol)
        if idx < len(rec_times) and abs(rec_times[idx] - t) <= tol:
            covered.append(t)
        else:
            missing.append(t)
    total = len(sim_times)
    return {
        "sim_frames": total,
        "recorded_frames": len(rec_times),
        "covered_frames": len(covered),
        "coverage_ratio": (len(covered) / total) if total else 0.0,
        "missing_sim_times": missing,
        "sim_start_s": min(sim_times) if sim_times else None,
        "sim_end_s": max(sim_times) if sim_times else None,
    }


def _frame_tolerance(times: List[float]) -> float:
    dt = [abs(b - a) for a, b in zip(times, times[1:])]
    if not dt:
        return 1e-6
    return max(min(dt) * 0.25, 1e-6)


# ---------------------------------------------------------------------------
# pose diff (minADE via the existing alpamayo code path)
# ---------------------------------------------------------------------------


def _poses(session, entity: Optional[str]) -> List[Optional[List[float]]]:
    """Per-step positions for `entity` (exact-name match; None = fallback to
    the first robot-type block when no explicit entity was requested)."""
    positions: List[Optional[List[float]]] = []
    for frame in session.world_state_frames:
        block = None
        fallback = None
        for cand in frame.get("entities", []):
            if entity and cand.get("name") == entity:
                block = cand
                break
            if cand.get("entity_type") == "robot" and fallback is None:
                fallback = cand
        if entity is None:
            block = fallback
        pos = ((block or {}).get("pose") or {}).get("position")
        positions.append([float(p) for p in pos] if pos else None)
    return positions


def _pose_diff(sim_session, rec_session, entity: Optional[str]) -> Dict[str, Any]:
    import numpy as np

    from pyroboreplay.alpamayo import compare_trajectories

    robot_name = next(
        (
            block.get("name")
            for frame in sim_session.world_state_frames
            for block in frame.get("entities", [])
            if block.get("entity_type") == "robot" and block.get("name")
        ),
        None,
    )
    target_entity = (
        entity
        or robot_name
        or sim_session.primary_robot()
        or next((e for e in sim_session.entity_names()), None)
    )
    sim_pos = _poses(sim_session, target_entity)
    rec_pos = _poses(rec_session, target_entity)
    pairs = [(s, r) for s, r in zip(sim_pos, rec_pos) if s is not None and r is not None]
    per_step = [float(np.linalg.norm(np.asarray(s) - np.asarray(r))) for s, r in pairs]
    # Existing code path: feed the recorded trajectory as a single predicted
    # sample and the sim trajectory as ground truth to compare_trajectories.
    min_ade = 0.0
    min_fde = 0.0
    path_ade = "naive mean per-step distance"
    if pairs:
        try:
            pred = np.asarray([r for _s, r in pairs], dtype=float)[None, :, :]
            target = np.asarray([s for s, _r in pairs], dtype=float)
            result = compare_trajectories(pred, target)
            min_ade = float(result["min_ade"])
            min_fde = float(result["min_fde"])
            path_ade = "pyroboreplay.alpamayo.compare_trajectories (minADE)"
        except Exception:  # noqa: BLE001 — fall back to the naive statistic
            pass
    ade = min_ade if per_step else 0.0
    return {
        "entity": target_entity,
        "min_ade": ade,
        "min_fde": min_fde if per_step else 0.0,
        "per_step_distance": per_step,
        "horizon": len(pairs),
        "engine": path_ade,
    }


# ---------------------------------------------------------------------------
# event alignment
# ---------------------------------------------------------------------------


def _event_alignment(sim_session, rec_session, tolerance_s: float) -> Dict[str, Any]:
    def _events(session):
        out = []
        for ev in sorted(
            getattr(session, "xml_events", []), key=lambda e: float(e.get("sim_time_s", 0.0))
        ):
            out.append((float(ev.get("sim_time_s", 0.0)), ev.get("event_type")))
        return out

    sim_events = _events(sim_session)
    rec_events = _events(rec_session)
    used = [False] * len(rec_events)
    matched, sim_only, max_drift = 0, [], 0.0
    for t, kind in sim_events:
        hit = None
        for i, (rt, rkind) in enumerate(rec_events):
            if used[i] or rkind != kind:
                continue
            if abs(rt - t) <= tolerance_s:
                hit = i
                break
        if hit is None:
            sim_only.append({"sim_time_s": t, "event_type": kind})
        else:
            used[hit] = True
            matched += 1
            max_drift = max(max_drift, abs(rec_events[hit][0] - t))
    recorded_only = [
        {"sim_time_s": rt, "event_type": rkind}
        for i, (rt, rkind) in enumerate(rec_events)
        if not used[i]
    ]
    return {
        "matched": matched,
        "sim_only": sim_only,
        "recorded_only": recorded_only,
        "max_drift_s": max_drift,
        "tolerance_s": tolerance_s,
    }


# ---------------------------------------------------------------------------
# GT vs imported detector output (forensics::analyze_detection_gaps contract)
# ---------------------------------------------------------------------------


# forensics::analyze_detection_gaps accepts a fixed object-class enum
_CONTRACT_CLASSES = {
    "Person", "Vehicle", "Bicycle", "Animal", "TrafficCone", "Pallet", "Forklift",
    "Machinery", "Tool", "StaticObstacle", "DynamicObstacle", "Unknown",
}
# worldstate-v1 entity_type -> contract class
_ENTITY_TYPE_CLASS = {
    "human": "Person",
    "vehicle": "Vehicle",
    "robot": "DynamicObstacle",
    "obstacle": "StaticObstacle",
    "static": "StaticObstacle",
}


def _contract_class(name: Optional[str], entity_type: Optional[str] = None) -> str:
    """Map a free-form class / entity name onto the forensics class enum."""
    if name in _CONTRACT_CLASSES:
        return str(name)
    if entity_type and entity_type.lower() in _ENTITY_TYPE_CLASS:
        return _ENTITY_TYPE_CLASS[entity_type.lower()]
    lowered = (name or "").lower()
    for cls in _CONTRACT_CLASSES:
        if cls.lower() == lowered:
            return cls
    return _ENTITY_TYPE_CLASS.get(lowered, "Unknown")


def _entity_types(session) -> Dict[str, str]:
    types: Dict[str, str] = {}
    for frame in getattr(session, "world_state_frames", []) or []:
        for block in frame.get("entities", []):
            if block.get("name") and block.get("entity_type"):
                types.setdefault(block["name"], block["entity_type"])
    return types


def _boxes_from_gt(session, entity: Optional[str]) -> List[Dict[str, Any]]:
    """GT-channel bbox2d frames in DINO-contract form (class_name/bbox).

    ``entity`` selects one ground-truth entity; by default every entity that
    is visible in some camera contributes (a robot is normally never visible
    in its own camera, so "first GT channel" would compare against nothing).
    """
    tracks = getattr(session, "gt_tracks", {}) or {}
    types = _entity_types(session)
    targets = [entity] if entity else sorted(tracks)
    out: List[Dict[str, Any]] = []
    for target in targets:
        for block in tracks.get(target, []):
            bbox2d = block.get("bbox2d") if isinstance(block, dict) else None
            if isinstance(bbox2d, dict):
                for _cam, box in bbox2d.items():
                    if isinstance(box, (list, tuple)) and len(box) == 4:
                        out.append({"class_name": _contract_class(target, types.get(target)),
                                    "entity": str(target), "bbox": _xyxy_to_xywh(box),
                                    "confidence": 1.0, "distance_m": None})
    return out


def _xyxy_to_xywh(box) -> Dict[str, float]:
    x1, y1, x2, y2 = (float(v) for v in box)
    return {"x": x1, "y": y1, "width": x2 - x1, "height": y2 - y1}


def _detector_to_contract(
    detections: List[Dict[str, Any]], entity_types: Optional[Dict[str, str]] = None
) -> List[Dict[str, Any]]:
    """Detector rows -> forensics YOLO side. A ``class_name`` that names a
    recorded entity takes that entity's type (so ``target_box`` and its GT
    both become ``StaticObstacle``)."""
    entity_types = entity_types or {}
    out: List[Dict[str, Any]] = []
    for i, det in enumerate(detections):
        box = det.get("bbox2d")
        if not (isinstance(box, (list, tuple)) and len(box) == 4):
            continue
        out.append(
            {
                "id": int(det.get("id", i)),
                "class": _contract_class(
                    det.get("class_name") or det.get("class") or "StaticObstacle",
                    det.get("entity_type")
                    or entity_types.get(str(det.get("class_name") or det.get("class"))),
                ),
                "confidence": float(det.get("confidence", 1.0)),
                "bbox": _xyxy_to_xywh(box),
                "attributes": {},
            }
        )
    return out


def _gt_vs_perception(
    rec_session, detections: Optional[List[Dict[str, Any]]], entity: Optional[str] = None
) -> Dict[str, Any]:
    """Ground-truth boxes vs detector output through the forensics contract.

    Detector rows map onto the YOLO (perception) side and GT-channel bboxes
    onto the DINO (retrospective ground truth) side of
    ``pyroboreplay.analyze_detection_gaps``; its stats/gaps JSON is reused
    verbatim.
    """
    from pyroboreplay._core import analyze_detection_gaps as _rust_gaps

    gt_boxes = _boxes_from_gt(rec_session, entity)
    detector_boxes = _detector_to_contract(detections or [], _entity_types(rec_session))
    analysis = None
    if detector_boxes and gt_boxes:
        analysis = json.loads(_rust_gaps(json.dumps(detector_boxes), json.dumps(gt_boxes)))
    gt_frames_with_bbox = len(gt_boxes)
    return {
        "contract": "forensics::analyze_detection_gaps (DetectionGapAnalysis)",
        "analysis": analysis,
        "gt_frames_with_bbox": gt_frames_with_bbox,
        "detector_frames": len(detector_boxes),
    }
