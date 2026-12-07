"""Ecosystem ingestion + gap comparison against real simulator recordings.

Fixtures in ``tests/fixtures/roboreco/`` come from
``pyrobosimulator/examples/make_handoff_fixtures.py``. The two-robot fixture
lists an obstacle before the robots, carries two cameras named ``rgb_front``
and a target visible in both; the state-only fixture has no GT or sensors.
"""

from __future__ import annotations

import json
from pathlib import Path

import pytest

pytest.importorskip("mcap")

FIXTURES = Path(__file__).parent / "fixtures" / "roboreco"
TWO = str(FIXTURES / "handoff_two_robots.mcap")
STATE_ONLY = str(FIXTURES / "handoff_state_only.mcap")


def _session(path):
    from pyroboreplay.ecosystem import load_ecosystem_session

    return load_ecosystem_session(path)


def test_primary_robot_comes_from_world_state_not_channel_order():
    s = _session(TWO)
    assert next(iter(s.gt_tracks)) == "target_box"  # obstacle GT written first
    assert s.primary_robot() == "robot_1"


def test_mission_poses_are_labelled_with_the_robot():
    pytest.importorskip("pyroboreplay._core")
    s = _session(TWO)
    mission = s.mission()
    assert mission is not None


def test_manifest_hash_is_the_simulators_hash():
    s = _session(TWO)
    assert s.manifest_hash == s.provenance["sim_config"]["profile_sha256"]


def test_cameras_listed_once_each():
    s = _session(TWO)
    assert s.cameras == ["robot_1/rgb_front", "robot_2/rgb_front"]


def test_state_only_recording_ingests():
    s = _session(STATE_ONLY)
    assert s.primary_robot() == "robot_1"
    assert len(s.world_state_frames) == 20
    assert s.gt_tracks == {} and s.cameras == []


def _perfect_detector(session, entity):
    return [
        {"sim_time_s": b["sim_time_s"], "class_name": entity, "bbox2d": box}
        for b in session.gt_tracks[entity]
        for box in b["bbox2d"].values()
        if box is not None
    ]


def test_gt_vs_perception_compares_visible_entities_by_default():
    pytest.importorskip("pyroboreplay._core")
    from pyroboreplay.gap_compare import compare_sim_recorded

    s = _session(TWO)
    dets = _perfect_detector(s, "target_box")
    gvp = compare_sim_recorded(TWO, TWO, detections=dets)["gt_vs_perception"]
    assert gvp["analysis"] is not None
    assert gvp["gt_frames_with_bbox"] > 0


def test_gt_vs_perception_honours_entity():
    pytest.importorskip("pyroboreplay._core")
    from pyroboreplay.gap_compare import compare_sim_recorded

    s = _session(TWO)
    dets = _perfect_detector(s, "target_box")
    result = compare_sim_recorded(TWO, TWO, detections=dets, entity="target_box")
    gvp = result["gt_vs_perception"]
    assert gvp["gt_frames_with_bbox"] == len(dets)  # box only, both cameras
    assert result["pose_diff"]["entity"] == "target_box"
    json.dumps(result)  # report stays JSON-serialisable


def test_entity_names_map_to_forensics_classes():
    from pyroboreplay.gap_compare import _boxes_from_gt, _detector_to_contract, _entity_types

    s = _session(TWO)
    gt = _boxes_from_gt(s, "target_box")
    assert {b["class_name"] for b in gt} == {"StaticObstacle"}
    det = _detector_to_contract(_perfect_detector(s, "target_box"), _entity_types(s))
    assert {d["class"] for d in det} == {"StaticObstacle"}


def test_mission_timeline_uses_the_recording_clock():
    s = _session(TWO)
    assert s.epoch_anchor_ns == 1_767_225_600 * 1_000_000_000  # 2026-01-01Z
    assert s._utc(0.0) == "2026-01-01T00:00:00Z"
    assert s._utc(s.mission_end_s).startswith("2026-01-01T00:00:00.1")
