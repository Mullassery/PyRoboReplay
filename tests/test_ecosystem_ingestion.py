"""Task 4.4: roboreco-v1 (ecosystem MCAP) + manifest ingestion.

`pyroboreplay.ecosystem` reads recordings written by pyrobosimulator's
recorder (channels /roboreco/session, /roboreco/world/state,
/roboreco/gt/*, /roboreco/sensors/*, /events) into:

- ``EcosystemSession``: provenance, manifest hash, mission start/end,
  world-state frames, xml events, ground-truth tracks, cameras
- ``session.mission()``: a real pyroboreplay ``Mission`` (MissionRecord)
  with RobotPose events from the primary robot's worldstate frames,
  MissionLifecycle start/end and CommunicationEvents from /events.
"""

import hashlib
import json
from pathlib import Path

import pytest

_NANO = 1_000_000_000


# ---------------------------------------------------------------------------
# Fixture: build a roboreco-v1 MCAP exactly like pyrobosimulator's recorder.
# ---------------------------------------------------------------------------


def _roboreco_fixture(tmp_path: Path, scenario_id="warehouse_v3", seed=7, steps=3):
    mcap_path = tmp_path / f"{scenario_id}.mcap"

    provenance = {
        "schema_version": "provenance-v1",
        "scenario_id": scenario_id,
        "seed": seed,
        "producer": {"name": "pyrobosimulator", "version": "1.0.0"},
        "data_origin": "simulation",
        "manifest": {"area": "warehouse", "steps": steps},
    }
    worldstates = [
        {
            "entities": [
                {
                    "entity_id": "robot-1",
                    "entity_type": "robot",
                    "name": "unit01",
                    "pose": {
                        "position": [float(t), 0.0, 0.0],
                        "quaternion_xyzw": [0.0, 0.0, 0.0, 1.0],
                    },
                    "dynamic": {"linear_velocity": [1.0, 0.0, 0.0]},
                },
                {
                    "entity_id": "pallet-9",
                    "entity_type": "object",
                    "name": "pallet9",
                    "pose": {"position": [4.0, 2.0, 0.0], "quaternion_xyzw": [0.0, 0.0, 0.0, 1.0]},
                },
            ],
            "sim_time_s": float(t),
        }
        for t in (0.0, 1.0, 2.0)
    ]
    gt = {
        0.0: {"pallet9": {"position3d": [4.0, 2.0, 0.0],
                          "bbox2d": {"unit01/main": [10.0, 10.0, 40.0, 40.0]}}},
        1.0: {"pallet9": {"position3d": [4.0, 2.0, 0.0], "bbox2d": None}},
        2.0: {"pallet9": {"position3d": [4.0, 2.0, 0.0],
                          "bbox2d": {"unit01/main": [12.0, 10.0, 42.0, 40.0]}}},
    }
    events = [
        {"ts_sim_s": 0.0, "kind": "collision", "entity_ids": ["robot-1"], "detail": "hic"},
        {"ts_sim_s": 2.0, "kind": "pickup", "entity_ids": ["robot-1"]},
    ]

    from mcap.writer import Writer

    with open(mcap_path, "wb") as fh:
        writer = Writer(fh)
        writer.start()

        def chan(topic: str) -> int:
            sid = writer.register_schema(
                name=topic.rsplit("/", 1)[-1],
                encoding="jsonschema",
                data=b'{"type":"object"}',
            )
            return writer.register_channel(topic, "json", sid)

        chans = {
            topic: chan(topic)
            for topic in [
                "/roboreco/session",
                "/roboreco/world/state",
                "/roboreco/gt/pallet9",
                "/events",
            ]
        }

        def send(topic, env, ts_ns):
            writer.add_message(chans[topic], int(ts_ns), json.dumps(env).encode(), ts_ns)

        writer.add_message(chans["/roboreco/session"], 0, json.dumps({"provenance": dict(provenance)}).encode(), 0)
        for ws_env in worldstates:
            ts = int(ws_env["sim_time_s"] * _NANO)
            env = {
                "provenance": {"scenario_id": scenario_id},
                "sim_time_s": ws_env["sim_time_s"],
                "data": ws_env,
            }
            writer.add_message(chans["/roboreco/world/state"], ts, json.dumps(env).encode(), ts)
            gt_env = {
                "provenance": {"scenario_id": scenario_id},
                "sim_time_s": ws_env["sim_time_s"],
                "data": gt[ws_env["sim_time_s"]]["pallet9"],
            }
            writer.add_message(chans["/roboreco/gt/pallet9"], ts, json.dumps(gt_env).encode(), ts)
        for e in events:
            ts = int(e["ts_sim_s"] * _NANO)
            env = {
                "provenance": {"scenario_id": scenario_id},
                "sim_time_s": e["ts_sim_s"],
                "event_type": e["kind"],
                "robot_id": "robot-1",
                "data": e,
            }
            writer.add_message(chans["/events"], ts, json.dumps(env).encode(), ts)
        writer.finish()
    return mcap_path, provenance


def test_import_ecosystem_module():
    from pyroboreplay import ecosystem

    assert hasattr(ecosystem, "EcosystemSession")


def test_session_reads_provenance_and_manifest_hash(tmp_path):
    from pyroboreplay.ecosystem import EcosystemSession

    mcap_path, provenance = _roboreco_fixture(tmp_path)
    session = EcosystemSession.from_mcap(str(mcap_path))

    assert session.provenance["scenario_id"] == "warehouse_v3"
    assert session.provenance["seed"] == 7
    canonical = json.dumps(provenance["manifest"], sort_keys=True, separators=(",", ":"))
    assert session.manifest_hash == hashlib.sha256(canonical.encode()).hexdigest()

    # same recording -> same hash; different manifest -> different hash
    again = EcosystemSession.from_mcap(str(mcap_path))
    assert again.manifest_hash == session.manifest_hash
    _roboreco_fixture(tmp_path, scenario_id="changed", seed=7, steps=9)
    other = EcosystemSession.from_mcap(str(tmp_path / "changed.mcap"))
    assert other.manifest_hash != session.manifest_hash


def test_mission_start_end_and_worldstate_count(tmp_path):
    from pyroboreplay.ecosystem import EcosystemSession

    mcap_path, _ = _roboreco_fixture(tmp_path)
    session = EcosystemSession.from_mcap(str(mcap_path))
    assert session.mission_start_s == 0.0
    assert session.mission_end_s == 2.0
    assert len(session.world_state_frames) == 3


def test_gt_tracks_and_xml_events(tmp_path):
    from pyroboreplay.ecosystem import EcosystemSession

    mcap_path, _ = _roboreco_fixture(tmp_path)
    session = EcosystemSession.from_mcap(str(mcap_path))
    tracks = session.gt_tracks["pallet9"]
    assert len(tracks) == 3
    assert tracks[0]["position3d"] == [4.0, 2.0, 0.0]
    assert tracks[0]["bbox2d"] == {"unit01/main": [10.0, 10.0, 40.0, 40.0]}
    assert tracks[1]["bbox2d"] is None  # not visible frame
    assert len(session.xml_events) == 2
    assert session.xml_events[0]["event_type"] == "collision"


def test_mission_is_real_mission_record(tmp_path):
    from pyroboreplay.ecosystem import EcosystemSession

    mcap_path, _ = _roboreco_fixture(tmp_path)
    session = EcosystemSession.from_mcap(str(mcap_path))
    mission = session.mission()

    assert mission.event_count() >= 3  # 3 poses + lifecycle x2 + xml events
    counts = dict(mission.get_event_counts())
    assert counts.get("robot_pose", 0) >= 1
    assert counts.get("mission_lifecycle", 0) == 2
    assert counts.get("communication_event", 0) == 2
    assert "ecosystem" in mission.name() or "warehouse" in mission.name()


def test_manifest_write_through(tmp_path):
    from pyroboreplay.ecosystem import EcosystemSession

    mcap_path, _ = _roboreco_fixture(tmp_path)
    session = EcosystemSession.from_mcap(str(mcap_path))

    out = tmp_path / "manifest.json"
    session.write_manifest(str(out))
    data = json.loads(out.read_text())
    assert data["scenario_id"] == "warehouse_v3"
    assert data["manifest_hash"] == session.manifest_hash
    assert data["mission_start_s"] == 0.0
    assert data["mission_end_s"] == 2.0
