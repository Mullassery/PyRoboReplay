"""Task 4.5: gap_compare.py — sim-vs-recorded comparison via roboreco-v1."""

import json

from pathlib import Path

import numpy as np
import pytest

from test_ecosystem_ingestion import _roboreco_fixture


def _setup(tmp_path):
    sim, _ = _roboreco_fixture(tmp_path, scenario_id="sim_run")
    recorded, _ = _roboreco_fixture(tmp_path, scenario_id="recorded_run")
    return str(sim), str(recorded)


class TestTimelineCoverage:
    def test_identical_recordings_cover_every_sim_frame(self, tmp_path):
        from pyroboreplay.gap_compare import compare_sim_recorded

        sim, recorded = _setup(tmp_path)
        result = compare_sim_recorded(sim, recorded)
        cov = result["timeline_coverage"]
        assert cov["sim_frames"] == 3
        assert cov["covered_frames"] == 3
        assert cov["coverage_ratio"] == pytest.approx(1.0)

    def test_missing_recorded_frame_lowers_coverage(self, tmp_path):
        from pyroboreplay.gap_compare import compare_sim_recorded

        sim, recorded = _setup(tmp_path)
        thin = tmp_path / "thin.mcap"
        _thin_mcap(thin)
        result = compare_sim_recorded(sim, str(thin))
        cov = result["timeline_coverage"]
        assert cov["sim_frames"] == 3
        assert cov["covered_frames"] == 2
        assert cov["coverage_ratio"] == pytest.approx(2 / 3)
        assert cov["missing_sim_times"] == [1.0]


def _thin_mcap(path: Path) -> None:
    """MCAP with only sim frames at 0.0 and 2.0."""
    import mcap.writer as mw

    provenance = {
        "schema_version": "provenance-v1",
        "scenario_id": "thin",
        "seed": 7,
        "manifest": {"area": "warehouse", "steps": 3},
    }
    with open(path, "wb") as fh:
        w = mw.Writer(fh)
        w.start()

        def chan(topic):
            sid = w.register_schema(
                name=topic.rsplit("/", 1)[-1], encoding="jsonschema", data=b'{"type":"object"}'
            )
            return w.register_channel(topic, "json", sid)

        chans = {t: chan(t) for t in ("/roboreco/session", "/roboreco/world/state")}
        w.add_message(chans["/roboreco/session"], 0, json.dumps({"provenance": dict(provenance)}).encode(), 0)
        for t in (0.0, 2.0):
            ws = {
                "entities": [
                    {
                        "entity_id": "robot-1",
                        "entity_type": "robot",
                        "name": "unit01",
                        "pose": {"position": [t, 0.0, 0.0], "quaternion_xyzw": [0.0, 0.0, 0.0, 1.0]},
                    }
                ],
                "sim_time_s": t,
            }
            env = {
                "provenance": {"scenario_id": "thin"},
                "sim_time_s": t,
                "data": ws,
            }
            w.add_message(chans["/roboreco/world/state"], int(t * 1_000_000_000), json.dumps(env).encode(), int(t * 1_000_000_000))
        w.finish()


class TestPoseDiff:
    def test_ade_zero_when_recorded_matches_sim(self, tmp_path):
        from pyroboreplay.gap_compare import compare_sim_recorded

        sim, recorded = _setup(tmp_path)
        result = compare_sim_recorded(sim, recorded)
        pd = result["pose_diff"]
        assert pd["min_ade"] < 1e-6
        assert pd["per_step_distance"] == pytest.approx([0.0, 0.0, 0.0], abs=1e-8)

    def test_pose_error_detected(self, tmp_path):
        from pyroboreplay.gap_compare import compare_sim_recorded

        sim, recorded = _setup(tmp_path)
        drifted = tmp_path / "drifted.mcap"
        _sim_with_offset_positions(drifted, 0.5)
        result = compare_sim_recorded(sim, str(drifted), entity="unit01")
        assert result["pose_diff"]["min_ade"] == pytest.approx(0.5, abs=1e-6)


def _sim_with_offset_positions(path: Path, dx: float) -> None:
    import mcap.writer as mw

    provenance = {
        "schema_version": "provenance-v1",
        "scenario_id": "drifted",
        "seed": 7,
        "manifest": {"area": "warehouse", "steps": 3},
    }
    with open(path, "wb") as fh:
        w = mw.Writer(fh)
        w.start()

        def chan(topic):
            sid = w.register_schema(
                name=topic.rsplit("/", 1)[-1], encoding="jsonschema", data=b'{"type":"object"}'
            )
            return w.register_channel(topic, "json", sid)

        chans = {t: chan(t) for t in ("/roboreco/session", "/roboreco/world/state")}
        w.add_message(chans["/roboreco/session"], 0, json.dumps({"provenance": dict(provenance)}).encode(), 0)
        for t in (0.0, 1.0, 2.0):
            ws = {
                "entities": [
                    {
                        "entity_id": "robot-1",
                        "entity_type": "robot",
                        "name": "unit01",
                        "pose": {
                            "position": [t + dx, 0.0, 0.0],
                            "quaternion_xyzw": [0.0, 0.0, 0.0, 1.0],
                        },
                    }
                ],
                "sim_time_s": t,
            }
            env = {"provenance": {"scenario_id": "drifted"}, "sim_time_s": t, "data": ws}
            w.add_message(
                chans["/roboreco/world/state"], int(t * 1_000_000_000), json.dumps(env).encode(), int(t * 1_000_000_000)
            )
        w.finish()


class TestEventAlignment:
    def test_matching_xml_events_align(self, tmp_path):
        from pyroboreplay.gap_compare import compare_sim_recorded

        sim, recorded = _setup(tmp_path)
        result = compare_sim_recorded(sim, recorded)
        ev = result["event_alignment"]
        assert ev["matched"] == 2
        assert ev["sim_only"] == []
        assert ev["recorded_only"] == []
        assert ev["max_drift_s"] == pytest.approx(0.0)


class TestGtVsPerception:
    def test_detector_output_reuses_forensics_contract(self, tmp_path):
        from pyroboreplay.gap_compare import compare_sim_recorded

        sim, recorded = _setup(tmp_path)
        detections = [
            {"sim_time_s": 0.0, "class_name": "Pallet", "bbox2d": [10.0, 10.0, 40.0, 40.0]},
            {"sim_time_s": 2.0, "class_name": "Pallet", "bbox2d": [12.0, 10.0, 42.0, 40.0]},
        ]
        result = compare_sim_recorded(sim, recorded, detections=detections)
        gvp = result["gt_vs_perception"]
        assert gvp["analysis"] is not None
        stats = gvp["analysis"]["stats"]
        assert stats["yolo_detections"] == 2
        assert stats["dino_detections"] == 2

    def test_missing_detector_frame_is_recorded_as_gap_signal(self, tmp_path):
        from pyroboreplay.gap_compare import compare_sim_recorded

        sim, recorded = _setup(tmp_path)
        detections = [{"sim_time_s": 0.0, "class_name": "Pallet", "bbox2d": [10.0, 10.0, 40.0, 40.0]}]
        result = compare_sim_recorded(sim, recorded, detections=detections)
        gvp = result["gt_vs_perception"]
        # 2 GT frames with boxes vs 1 detector frame -> coverage signal
        assert gvp["gt_frames_with_bbox"] == 2
        assert gvp["detector_frames"] == 1
