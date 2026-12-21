"""The fallback connector config must not open the replay to the network."""

import importlib.util
import sys
from pathlib import Path

CONNECTOR = Path(__file__).resolve().parents[1] / "pyroboreplay" / "_mcp_connector.py"


def _fallback_module(monkeypatch):
    # Load the file itself (the installed package is built from src/), with
    # statguardian unavailable so its own BaseMCPConnector is the one used.
    monkeypatch.setitem(sys.modules, "statguardian", None)
    spec = importlib.util.spec_from_file_location("_replay_connector_under_test", CONNECTOR)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def test_fallback_config_is_loopback_only_and_read_only(monkeypatch):
    module = _fallback_module(monkeypatch)
    assert module.BaseMCPConnector.__module__ == "_replay_connector_under_test"

    class Connector(module.BaseMCPConnector):
        def get_mcp_tools(self):
            return {"episodes": {}, "anomalies": {}}

        def get_tool_handlers(self):
            return None

    config = Connector("PyRoboReplay", port=8777)._generate_dab_config(
        {"episodes": {}, "anomalies": {}}
    )
    assert config["runtime"]["host"] == "127.0.0.1"
    assert config["runtime"]["cors"]["origins"] == []
    for entity in config["entities"].values():
        for permission in entity["permissions"]:
            assert permission["actions"] == ["read"]
            assert "*" not in permission["roles"]
