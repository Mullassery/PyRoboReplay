"""Ecosystem roboreco-v1 ingestion for pyroboreplay (ECOSYSTEM Phase 4, Task 4.4).

Reads recordings written by ``pyrobosimulator``'s recorder
(``backend/src/services/recorder.py``) over the roboreco-v1 channel set:

- ``/roboreco/session``     provenance-v1 envelope (per recording)
- ``/roboreco/world/state`` worldstate frames (sim_time_s + entities)
- ``/roboreco/gt/<name>``   ground-truth blocks (one per entity per step)
- ``/roboreco/sensors/*``   sensor rows (cameras)
- ``/events``               xml events

into an :class:`EcosystemSession` (mission start/end, xml events,
ground-truth tracks, world state frames, scenario manifest hash) plus a
real pyroboreplay :class:`~pyroboreplay.Mission` via the
``mission_from_ecosystem`` Rust bridge (MissionRecord mapping).
"""

from __future__ import annotations

import hashlib
import json
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Dict, List, Optional

__all__ = [
    "EcosystemSession",
    "EcosystemInputError",
    "load_ecosystem_session",
]


class EcosystemInputError(ValueError):
    """Raised when an MCAP is not a roboreco-v1 ecosystem recording."""


@dataclass
class EcosystemSession:
    """Parsed roboreco-v1 recording, mapped onto pyroboreplay structures."""

    path: str
    provenance: Dict[str, Any]
    manifest_hash: str
    mission_start_s: float
    mission_end_s: float
    world_state_frames: List[Dict[str, Any]]
    xml_events: List[Dict[str, Any]]
    gt_tracks: Dict[str, List[Dict[str, Any]]] = field(default_factory=dict)
    cameras: List[str] = field(default_factory=list)
    # ns since epoch at sim_time_s = 0 (session ``clock`` block); 0 for
    # recordings that predate it, which keeps their 1970-anchored timeline
    epoch_anchor_ns: int = 0

    # ------------------------------------------------------------------
    # construction
    # ------------------------------------------------------------------

    @classmethod
    def from_mcap(cls, path: str | Path) -> "EcosystemSession":
        return _parse(str(path))

    # ------------------------------------------------------------------
    # MissionRecord mapping
    # ------------------------------------------------------------------

    def mission(self, name: Optional[str] = None):
        """Return the recording as a real ``pyroboreplay.Mission``.

        Events: ``RobotPose`` per primary-robot worldstate frame,
        ``MissionLifecycle`` start/end bookends, and
        ``CommunicationEvent`` for every xml event. Timestamps map
        sim-time onto UTC through the recording's clock anchor
        (``epoch_anchor_ns + sim_time_s``), i.e. the MCAP log-time clock.
        """
        from pyroboreplay._core import mission_from_ecosystem

        scenario = self.provenance.get("scenario_id") or Path(self.path).stem
        name = name or f"ecosystem:{scenario}"
        events: List[Dict[str, Any]] = []
        primary = self.primary_robot()
        for frame in self.world_state_frames:
            t = float(frame.get("sim_time_s", 0.0))
            block = self._block_for(frame, primary)
            if block is None:
                continue
            ts = self._utc(t)
            pose = (block.get("pose") or {}).get("position") or [0.0, 0.0, 0.0]
            quat = (block.get("pose") or {}).get("quaternion_xyzw") or [0.0, 0.0, 0.0, 1.0]
            events.append(
                {
                    "RobotPose": {
                        "robot_id": str(primary),
                        "timestamp": ts,
                        "pose": {
                            "x": float(pose[0]),
                            "y": float(pose[1]),
                            "z": float(pose[2]),
                            "qx": float(quat[0]),
                            "qy": float(quat[1]),
                            "qz": float(quat[2]),
                            "qw": float(quat[3]),
                        },
                        "confidence": None,
                    }
                }
            )
        if self.world_state_frames:
            events.append(
                {
                    "MissionLifecycle": {
                        "timestamp": self._utc(self.mission_start_s),
                        "event_type": "start",
                        "mission_id": str(scenario),
                    }
                }
            )
            events.append(
                {
                    "MissionLifecycle": {
                        "timestamp": self._utc(self.mission_end_s),
                        "event_type": "end",
                        "mission_id": str(scenario),
                    }
                }
            )
        for ev in self.xml_events:
            events.append(
                {
                    "CommunicationEvent": {
                        "timestamp": self._utc(float(ev.get("sim_time_s", 0.0))),
                        "from": str(ev.get("robot_id") or primary or "simulator"),
                        "to": "fleet",
                        "event_type": str(ev.get("event_type") or "event"),
                        "data": ev.get("data"),
                    }
                }
            )
        return mission_from_ecosystem(name, json.dumps(events))

    def _utc(self, sim_time_s: float) -> str:
        return _iso(self.epoch_anchor_ns / 1e9 + sim_time_s)

    def primary_robot(self) -> Optional[str]:
        """First ``entity_type == "robot"`` entity in the world state.

        Falls back to the first ground-truth channel only for recordings
        whose world-state blocks carry no names. Channel write order is not
        meaningful (an obstacle's GT may be written first).
        """
        for frame in self.world_state_frames:
            for block in frame.get("entities", []):
                if block.get("entity_type") == "robot" and block.get("name"):
                    return str(block["name"])
        return self.gt_robot

    def entity_names(self) -> List[str]:
        return sorted(self.gt_tracks.keys())

    def write_manifest(self, out_path: str | Path) -> None:
        """Persist the scenario manifest (Task 4.4: hash is recorded)."""
        manifest = {
            "schema_version": "ecosystem-manifest-v1",
            "scenario_id": self.provenance.get("scenario_id"),
            "seed": self.provenance.get("seed"),
            "producer": self.provenance.get("producer"),
            "data_origin": self.provenance.get("data_origin"),
            "manifest_hash": self.manifest_hash,
            "mission_start_s": self.mission_start_s,
            "mission_end_s": self.mission_end_s,
            "world_state_frames": len(self.world_state_frames),
            "xml_events": len(self.xml_events),
            "entity_names": self.entity_names(),
            "cameras": self.cameras,
            "epoch_anchor_ns": self.epoch_anchor_ns,
        }
        Path(out_path).write_text(json.dumps(manifest, indent=2, sort_keys=True))

    # populated by the parser
    gt_robot: Optional[str] = None

    # ------------------------------------------------------------------
    # helpers
    # ------------------------------------------------------------------

    def _block_for(self, frame: Dict[str, Any], robot_name: Optional[str]) -> Optional[Dict[str, Any]]:
        for block in frame.get("entities", []):
            if robot_name and block.get("name") == robot_name:
                return block
        for block in frame.get("entities", []):
            if block.get("entity_type") == "robot":
                return block
        return None


def mission_from_ecosystem(name: str, events_json: str):
    """Bridge to the Rust MissionRecord builder (registered in ``_core``)."""
    from pyroboreplay._core import mission_from_ecosystem as _rust_mfec

    return _rust_mfec(name, events_json)


def _iso(sim_time_s: float) -> str:
    return datetime.fromtimestamp(sim_time_s, tz=timezone.utc).isoformat().replace(
        "+00:00", "Z"
    )


def _parse(path: str) -> EcosystemSession:
    try:
        from mcap.reader import make_reader
    except ImportError as e:  # pragma: no cover
        raise EcosystemInputError("mcap python package required (pip install pyroboreplay[mcap])") from e

    provenance: Dict[str, Any] = {}
    worldstates: List[Dict[str, Any]] = []
    xml_events: List[Dict[str, Any]] = []
    gt_tracks: Dict[str, Dict[float, Dict[str, Any]]] = {}
    gt_robot: Optional[str] = None
    epoch_anchor_ns = 0
    cameras: List[str] = []
    sensor_cameras: List[str] = []

    with open(path, "rb") as fh:
        reader = make_reader(fh)
        for _schema, channel, message in reader.iter_messages():
            topic = channel.topic
            if not (topic.startswith("/robore") or topic == "/events"):
                continue
            try:
                env = json.loads(message.data)
            except (json.JSONDecodeError, UnicodeDecodeError) as e:
                raise EcosystemInputError(f"non-JSON payload on {topic}: {e}") from e

            if not _is_roboreco_v1(topic, env):
                continue

            if topic == "/roboreco/session":
                provenance = env.get("provenance") or {}
                clock = env.get("clock") or {}
                epoch_anchor_ns = int(clock.get("epoch_anchor_ns") or 0)
            elif topic == "/roboreco/world/state":
                frame = {"sim_time_s": float(env.get("sim_time_s", 0.0))}
                frame.update(env.get("data") or {})
                worldstates.append(frame)
            elif topic.startswith("/roboreco/gt/"):
                entity = topic.rsplit("/", 1)[-1]
                sim_t = float(env.get("sim_time_s", 0.0))
                gt_tracks.setdefault(entity, {})[sim_t] = env.get("data") or {}
                if gt_robot is None:
                    gt_robot = entity
            elif topic == "/events":
                xml_events.append(env)
            elif topic.startswith("/roboreco/sensors/"):
                cam = topic[len("/roboreco/sensors/") :]
                if cam not in sensor_cameras:
                    sensor_cameras.append(cam)

    if not worldstates:
        raise EcosystemInputError(f"no roboreco worldstate frames in {path}")

    sim_times = [float(ws.get("sim_time_s", 0.0)) for ws in worldstates]
    tracks = {
        name: [data[t] for t in sorted(data)] for name, data in gt_tracks.items()
    }
    # GT rows must align with worldstate steps; a gt row is recorded per step.
    manifest_hash = _manifest_hash(provenance)

    return EcosystemSession(
        path=path,
        provenance=provenance,
        manifest_hash=manifest_hash,
        mission_start_s=min(sim_times),
        mission_end_s=max(sim_times),
        world_state_frames=sorted(worldstates, key=lambda w: float(w.get("sim_time_s", 0.0))),
        xml_events=xml_events,
        gt_tracks=tracks,
        cameras=sensor_cameras,
        gt_robot=gt_robot,
        epoch_anchor_ns=epoch_anchor_ns,
    )


def _manifest_hash(provenance: Dict[str, Any]) -> str:
    """Scenario manifest hash, identical to the producer's when it has one.

    pyrobosimulator stamps its canonical manifest hash into
    ``sim_config.profile_sha256`` (provenance-v1); reuse it verbatim so a
    replay, its LeRobot dataset and its eval report all share one key.
    Recordings without it fall back to hashing the embedded manifest.
    """
    sim_config = provenance.get("sim_config") or {}
    if isinstance(sim_config, dict) and sim_config.get("profile_sha256"):
        return str(sim_config["profile_sha256"])
    manifest = provenance.get("manifest") or sim_config or provenance
    return hashlib.sha256(
        json.dumps(manifest, sort_keys=True, separators=(",", ":")).encode()
    ).hexdigest()


def _is_roboreco_v1(topic: str, env: Dict[str, Any]) -> bool:
    """True when the payload is roboreco-v1 shaped (ecosystem recorder)."""
    if topic == "/events":
        return True
    return "provenance" in env or "sim_time_s" in env or "data" in env


def load_ecosystem_session(path: str | Path) -> EcosystemSession:
    return EcosystemSession.from_mcap(path)
