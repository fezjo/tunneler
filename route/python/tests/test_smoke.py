import pytest
import tunneler_route


def test_bad_map_raises_value_error():
    with pytest.raises(ValueError):
        tunneler_route.RoutePlanner(b"not a map")
