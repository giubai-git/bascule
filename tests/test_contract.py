"""The application only uses what the daemon publishes (data/fr.giubai.Reprise1.xml)."""

import os
import xml.etree.ElementTree as ET

from reprise.common import contract

XML = os.path.join(os.path.dirname(os.path.dirname(os.path.abspath(__file__))), "data", "fr.giubai.Reprise1.xml")


def _iface():
    root = ET.parse(XML).getroot()
    assert root.get("name") == contract.PATH
    (iface,) = [i for i in root.findall("interface") if i.get("name") == contract.IFACE]
    return iface


def test_properties():
    published = {p.get("name"): p.get("type") for p in _iface().findall("property")}
    for name, sig in contract.PROPERTIES.items():
        assert published.get(name) == sig, f"property {name}: application {sig}, daemon {published.get(name)}"


def test_methods():
    published = {}
    for m in _iface().findall("method"):
        args = m.findall("arg")
        published[m.get("name")] = (
            "".join(a.get("type") for a in args if a.get("direction", "in") == "in"),
            "".join(a.get("type") for a in args if a.get("direction") == "out"),
        )
    for name, sig in contract.METHODS.items():
        assert published.get(name) == sig, f"method {name}: application {sig}, daemon {published.get(name)}"
