"""Python results must come from the recording, not from templates."""

import json
from pathlib import Path

import pytest

from pyroboreplay import Mission

BAG = Path(__file__).parent / "fixtures" / "ros2_cdr_fixture.db3"


@pytest.fixture(scope="module")
def mission():
    return Mission.from_ros_bag(str(BAG))


def test_exports_do_not_invent_coordinates(mission):
    for feature in json.loads(mission.export_geojson())["features"]:
        assert feature["geometry"] is None
    assert "<coordinates>" not in mission.export_kml()


def test_unimplemented_exports_say_so(mission):
    with pytest.raises(NotImplementedError):
        mission.export_geotiff_metadata()
    with pytest.raises(NotImplementedError):
        mission.export_geopackage_metadata()


def test_explanations_print_the_measured_values(mission):
    for failure in mission.detect_failures():
        if failure.get_failure_type() == "near_collision":
            text = mission.explain_failure(failure.get_timestamp())
            assert f"{failure.get_evidence()['threshold_m']} m" in text
