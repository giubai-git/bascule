"""Part of the fr.giubai.Reprise1 interface used by the application.

Checked against data/fr.giubai.Reprise1.xml (tests/test_contract.py), itself checked against
the daemon (the daemon's "introspection" test): a rename on either side fails the tests.
"""

NAME = "fr.giubai.Reprise1"
PATH = "/fr/giubai/Reprise1"
IFACE = "fr.giubai.Reprise1"
ERROR_PREFIX = IFACE + ".Error."

# Property -> D-Bus type
PROPERTIES = {
    "Pending": "b",
    "Phase": "s",
    "GraceGranted": "b",
    "PendingSince": "t",
    "RebootAt": "t",
    "Deadline": "t",
    "Scheduled": "t",
    "ActiveHours": "(yy)",
    "ScheduleWindow": "(tt)",
    "Release": "a{sv}",
    "Enforced": "b",
    "BootCheck": "s",
    "UiSettings": "a{sv}",
}

# Method -> (input types, output types)
METHODS = {"Schedule": ("t", ""), "CancelSchedule": ("", ""), "GetHistory": ("", "aa{sv}")}
